//! REST + WebSocket + MCP routes.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use marquee_fseq::{Compression, Version};
use marquee_model::{Device, Layout, Playlist, Rgb, Schedule, Sequence};
use marquee_render::{render_show, DegradeOptions, StrobePolicy};
use marquee_sched::OutputCommand;

use crate::engine::{Cmd, Engine};
use crate::ma;
use crate::project::{Project, Settings};

#[derive(Clone)]
pub struct AppState {
    pub project: Project,
    pub engine: Engine,
    pub token: Option<String>,
    pub now_playing: ma::Shared,
}

pub struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}

impl<E: std::fmt::Display> From<E> for ApiError {
    fn from(e: E) -> Self {
        ApiError(StatusCode::BAD_REQUEST, e.to_string())
    }
}

type R<T> = Result<T, ApiError>;

pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/api/status", get(status))
        .route("/api/devices", get(get_devices).put(put_devices))
        .route("/api/devices/discover", post(discover))
        .route("/api/devices/:id/test", post(test_device))
        .route("/api/layout", get(get_layout).put(put_layout))
        .route("/api/settings", get(get_settings).put(put_settings))
        .route("/api/effects", get(effects))
        .route("/api/sequences", get(list_sequences))
        .route("/api/sequences/:name", get(get_sequence).put(put_sequence))
        .route("/api/sequences/:name/preview", get(preview))
        .route("/api/sequences/:name/export/fseq", get(export_fseq))
        .route("/api/sequences/:name/export/xsq", get(export_xsq))
        .route("/api/import/xsq/:name", post(import_xsq))
        .route("/api/import/rgbeffects", post(import_rgbeffects))
        .route("/api/playlists", get(get_playlists).put(put_playlists))
        .route("/api/schedules", get(get_schedules).put(put_schedules))
        .route("/api/play", post(play))
        .route("/api/stop", post(stop))
        .route("/api/seek", post(seek))
        .route("/api/blackout", post(blackout))
        .route("/api/calibrate/step", post(calibrate_step))
        .route("/api/calibrate/result", post(calibrate_result))
        .route("/api/music/now", get(music_now))
        .route("/api/analyze", post(analyze))
        .route("/api/analyze/:job", get(analyze_status))
        .route("/api/hue/pair", post(hue_pair))
        .route("/api/hue/areas", post(hue_areas))
        .route("/mcp", post(mcp))
        .route("/ws", get(ws))
        .layer(middleware::from_fn_with_state(state.clone(), auth));
    Router::new()
        .route(
            "/api/health",
            get(|| async { Json(json!({"ok": true, "version": env!("CARGO_PKG_VERSION")})) }),
        )
        .merge(api)
        .with_state(state)
}

async fn auth(
    State(s): State<AppState>,
    Query(q): Query<BTreeMap<String, String>>,
    headers: HeaderMap,
    req: Request,
    next: Next,
) -> Response {
    if let Some(tok) = &s.token {
        let bearer = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "));
        let ok = bearer == Some(tok.as_str()) || q.get("token") == Some(tok);
        if !ok {
            return ApiError(StatusCode::UNAUTHORIZED, "missing or invalid token".into())
                .into_response();
        }
    }
    next.run(req).await
}

async fn status(State(s): State<AppState>) -> Json<Value> {
    let st = s.engine.snapshot();
    Json(json!({"engine": st, "server_ms": s.engine.now_ms()}))
}

async fn get_devices(State(s): State<AppState>) -> R<Json<Vec<Device>>> {
    Ok(Json(s.project.devices()?))
}
async fn put_devices(State(s): State<AppState>, Json(d): Json<Vec<Device>>) -> R<Json<Value>> {
    s.project.save_devices(&d)?;
    Ok(Json(json!({"saved": d.len()})))
}

#[derive(Deserialize)]
struct DiscoverReq {
    #[serde(default = "default_timeout")]
    timeout_ms: u64,
    #[serde(default)]
    add: bool,
}
fn default_timeout() -> u64 {
    2500
}

async fn discover(State(s): State<AppState>, Json(r): Json<DiscoverReq>) -> R<Json<Value>> {
    let t = Duration::from_millis(r.timeout_ms.min(10_000));
    let found = tokio::task::spawn_blocking(move || {
        let mut f =
            marquee_drivers::discovery::govee(t, None, marquee_drivers::proto::govee::REPLY_PORT)
                .unwrap_or_default();
        f.extend(marquee_drivers::discovery::lifx(t, None).unwrap_or_default());
        f
    })
    .await?;
    if r.add {
        let mut devices = s.project.devices()?;
        for f in &found {
            if !devices.iter().any(|d| d.id == f.id) {
                devices.push(f.clone().into_device());
            }
        }
        s.project.save_devices(&devices)?;
    }
    Ok(Json(json!({"found": found})))
}

#[derive(Deserialize)]
struct TestReq {
    color: Option<String>,
}

async fn test_device(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(r): Json<TestReq>,
) -> R<Json<Value>> {
    let devices = s.project.devices()?;
    let d = devices
        .iter()
        .find(|d| d.id == id)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "no such device".into()))?;
    let c = r
        .color
        .as_deref()
        .and_then(Rgb::from_hex)
        .unwrap_or(Rgb::WHITE);
    let t = direct(
        &s,
        devices.clone(),
        &d.id,
        OutputCommand::Frame {
            cells: vec![c; d.cells() as usize],
        },
    )
    .await?;
    Ok(Json(json!({"sent_at_ms": t})))
}

async fn direct(s: &AppState, devices: Vec<Device>, id: &str, cmd: OutputCommand) -> R<f64> {
    let (tx, rx) = std::sync::mpsc::channel();
    s.engine.send(Cmd::Direct {
        devices,
        device: id.into(),
        cmd,
        reply: tx,
    });
    let r = tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(5))).await?;
    r.map_err(|e| ApiError(StatusCode::GATEWAY_TIMEOUT, e.to_string()))?
        .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e))
}

async fn get_layout(State(s): State<AppState>) -> R<Json<Layout>> {
    Ok(Json(s.project.layout()?))
}
async fn put_layout(State(s): State<AppState>, Json(l): Json<Layout>) -> R<Json<Value>> {
    s.project.save_layout(&l)?;
    Ok(Json(json!({"saved": true})))
}
async fn get_settings(State(s): State<AppState>) -> R<Json<Settings>> {
    let mut st = s.project.settings()?;
    if let Some(m) = st.music_assistant.as_mut() {
        m.token = if m.token.is_empty() {
            String::new()
        } else {
            "********".into()
        };
    }
    Ok(Json(st))
}
async fn put_settings(State(s): State<AppState>, Json(mut new): Json<Settings>) -> R<Json<Value>> {
    let old = s.project.settings()?;
    if let (Some(n), Some(o)) = (new.music_assistant.as_mut(), old.music_assistant.as_ref()) {
        if n.token == "********" {
            n.token = o.token.clone();
        }
    }
    s.project.save_settings(&new)?;
    Ok(Json(json!({"saved": true})))
}
async fn effects() -> Json<Value> {
    Json(
        json!({"effects": marquee_render::effects::EFFECTS, "flashing": marquee_render::effects::FLASHING}),
    )
}
async fn list_sequences(State(s): State<AppState>) -> R<Json<Vec<String>>> {
    Ok(Json(s.project.sequence_names()?))
}
async fn get_sequence(State(s): State<AppState>, Path(n): Path<String>) -> R<Json<Sequence>> {
    s.project
        .sequence(&n)
        .map(Json)
        .map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))
}

/// Saving from the editor: any effect whose content changed vs. the stored
/// copy is flipped to `locked` (human edits are sacred).
async fn put_sequence(
    State(s): State<AppState>,
    Path(n): Path<String>,
    Json(mut seq): Json<Sequence>,
) -> R<Json<Value>> {
    if let Ok(old) = s.project.sequence(&n) {
        let before: BTreeMap<&str, &marquee_model::EffectInstance> =
            old.effects().map(|e| (e.id.as_str(), e)).collect();
        for l in seq.layers.iter_mut() {
            for e in l.effects.iter_mut() {
                match before.get(e.id.as_str()) {
                    Some(prev) if e.generated_by.is_some() && !e.locked => {
                        let mut a = (*prev).clone();
                        a.locked = false;
                        if a != *e {
                            e.locked = true;
                        }
                    }
                    None if e.generated_by.is_none() => e.locked = true,
                    _ => {}
                }
            }
        }
    }
    s.project.save_sequence(&n, &seq)?;
    Ok(Json(json!({"saved": true})))
}

fn degrade_opts(st: &Settings) -> DegradeOptions {
    DegradeOptions {
        strobe: StrobePolicy::with_cap(st.strobe_cap_hz),
        ..Default::default()
    }
}

/// The per-device "what this light will actually do" lanes.
async fn preview(State(s): State<AppState>, Path(n): Path<String>) -> R<Json<Value>> {
    let p = s.project.clone();
    let v = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let seq = p.sequence(&n)?;
        let devices = p.devices()?;
        let show = render_show(&p.layout()?, &devices, &seq, &degrade_opts(&p.settings()?));
        let lanes: Vec<Value> = devices
            .iter()
            .map(|d| {
                let prog = &show.programs[&d.id];
                let ev: Vec<Value> = prog.events().iter().take(5000).map(|(t, c)| json!([t, c.iter().map(|x| x.to_hex()).collect::<Vec<_>>()])).collect();
                json!({"device": d.id, "name": d.name, "tier": d.tier, "kind": match prog { marquee_render::DeviceProgram::Frames{..} => "frames", marquee_render::DeviceProgram::Keyframes{..} => "keyframes", marquee_render::DeviceProgram::Cues{..} => "cues" }, "events": ev})
            })
            .collect();
        Ok(json!({"frame_ms": show.frame_ms, "frames": show.frame_count, "lanes": lanes}))
    })
    .await??;
    Ok(Json(v))
}

#[derive(Deserialize)]
struct FseqQuery {
    #[serde(default)]
    compression: Option<String>,
    #[serde(default)]
    version: Option<u8>,
}

async fn export_fseq(
    State(s): State<AppState>,
    Path(n): Path<String>,
    Query(q): Query<FseqQuery>,
) -> R<Response> {
    let p = s.project.clone();
    let bytes = tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<u8>> {
        let seq = p.sequence(&n)?;
        let devices = p.devices()?;
        let show = render_show(&p.layout()?, &devices, &seq, &degrade_opts(&p.settings()?));
        let (f, _) = marquee_render::export::to_fseq(&show, &devices, seq.audio.as_deref());
        let c = match q.compression.as_deref() {
            Some("none") => Compression::None,
            Some("zlib") => Compression::Zlib,
            _ => Compression::Zstd,
        };
        let v = if q.version == Some(1) {
            Version::V1
        } else {
            Version::V2
        };
        let c = if v == Version::V1 {
            Compression::None
        } else {
            c
        };
        let b = f.to_bytes(v, c)?;
        crate::project::atomic_write(&p.render_dir(&n)?.join("all.fseq"), &b)?;
        Ok(b)
    })
    .await??;
    Ok(([(header::CONTENT_TYPE, "application/octet-stream")], bytes).into_response())
}

async fn export_xsq(State(s): State<AppState>, Path(n): Path<String>) -> R<Response> {
    let seq = s.project.sequence(&n)?;
    let names = s
        .project
        .layout()?
        .fixtures
        .iter()
        .map(|f| (f.id.clone(), f.name.clone()))
        .collect();
    let (xml, report) = marquee_interop::xsq::export(&seq, &names);
    let notes = serde_json::to_string(&report.notes)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/xml".to_string()),
            (
                header::HeaderName::from_static("x-marquee-lossiness"),
                notes,
            ),
        ],
        xml,
    )
        .into_response())
}

async fn import_xsq(
    State(s): State<AppState>,
    Path(n): Path<String>,
    body: String,
) -> R<Json<Value>> {
    let (seq, report) = marquee_interop::xsq::import(&body)?;
    s.project.save_sequence(&n, &seq)?;
    Ok(Json(json!({"saved": n, "lossiness": report.notes})))
}

async fn import_rgbeffects(State(s): State<AppState>, body: String) -> R<Json<Value>> {
    let i = marquee_interop::rgbeffects::parse(&body)?;
    let mut devices = s.project.devices()?;
    for d in i.devices {
        if !devices.iter().any(|x| x.id == d.id) {
            devices.push(d);
        }
    }
    s.project.save_layout(&i.layout)?;
    s.project.save_devices(&devices)?;
    Ok(Json(
        json!({"fixtures": i.layout.fixtures.len(), "lossiness": i.report.notes}),
    ))
}

async fn get_playlists(State(s): State<AppState>) -> R<Json<Vec<Playlist>>> {
    Ok(Json(s.project.playlists()?))
}
async fn put_playlists(State(s): State<AppState>, Json(p): Json<Vec<Playlist>>) -> R<Json<Value>> {
    s.project.save_playlists(&p)?;
    Ok(Json(json!({"saved": p.len()})))
}
async fn get_schedules(State(s): State<AppState>) -> R<Json<Vec<Schedule>>> {
    Ok(Json(s.project.schedules()?))
}
async fn put_schedules(State(s): State<AppState>, Json(p): Json<Vec<Schedule>>) -> R<Json<Value>> {
    s.project.save_schedules(&p)?;
    Ok(Json(json!({"saved": p.len()})))
}

#[derive(Deserialize)]
pub struct PlayReq {
    pub sequence: String,
    #[serde(default)]
    pub from_ms: f64,
    /// Audio player whose calibrated latency anchors the timeline.
    #[serde(default)]
    pub player: Option<String>,
}

pub fn start_sequence(project: &Project, engine: &Engine, r: &PlayReq) -> anyhow::Result<()> {
    let mut seq = project.sequence(&r.sequence)?;
    apply_master(&mut seq, project.settings()?.master_brightness);
    let devices: Vec<Device> = project
        .devices()?
        .into_iter()
        .filter(|d| d.enabled)
        .collect();
    let st = project.settings()?;
    let show = render_show(&project.layout()?, &devices, &seq, &degrade_opts(&st));
    let latency = r
        .player
        .as_ref()
        .and_then(|p| st.audio_latency_ms.get(p))
        .copied()
        .unwrap_or(0.0);
    engine.send(Cmd::Play {
        name: r.sequence.clone(),
        show,
        devices,
        from_ms: r.from_ms,
        audio_latency_ms: latency,
        bridge_rates: st.bridge_rates,
    });
    Ok(())
}

/// Scale the sequence's master curve by the global dimmer.
pub fn apply_master(seq: &mut Sequence, k: f32) {
    let k = k.clamp(0.0, 1.0);
    if (k - 1.0).abs() < f32::EPSILON {
        return;
    }
    let mut curve = seq
        .master
        .clone()
        .unwrap_or_else(|| marquee_model::ValueCurve::constant(1.0));
    for p in curve.points.iter_mut() {
        p.y *= k;
    }
    seq.master = Some(curve);
}

async fn play(State(s): State<AppState>, Json(r): Json<PlayReq>) -> R<Json<Value>> {
    let (p, e) = (s.project.clone(), s.engine.clone());
    tokio::task::spawn_blocking(move || start_sequence(&p, &e, &r)).await??;
    Ok(Json(json!({"playing": true})))
}
async fn stop(State(s): State<AppState>) -> Json<Value> {
    s.engine.send(Cmd::Stop);
    Json(json!({"stopped": true}))
}
#[derive(Deserialize)]
struct SeekReq {
    position_ms: f64,
}
async fn seek(State(s): State<AppState>, Json(r): Json<SeekReq>) -> Json<Value> {
    s.engine.send(Cmd::Seek(r.position_ms));
    Json(json!({"ok": true}))
}
async fn blackout(State(s): State<AppState>) -> Json<Value> {
    s.engine.send(Cmd::Blackout);
    Json(json!({"blackout": true}))
}

#[derive(Deserialize)]
struct StepReq {
    device: String,
    /// `on` (white step) or `off`.
    #[serde(default = "on")]
    state: String,
}
fn on() -> String {
    "on".into()
}

/// Calibration step: fire black→white now and return the server send time.
/// The phone (clock-synced over /ws) reports `t_seen − t_sent`.
async fn calibrate_step(State(s): State<AppState>, Json(r): Json<StepReq>) -> R<Json<Value>> {
    let devices = s.project.devices()?;
    let d = devices
        .iter()
        .find(|d| d.id == r.device)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "no such device".into()))?;
    let c = if r.state == "on" {
        Rgb::WHITE
    } else {
        Rgb::BLACK
    };
    let t = direct(
        &s,
        devices.clone(),
        &d.id,
        OutputCommand::Frame {
            cells: vec![c; d.cells() as usize],
        },
    )
    .await?;
    Ok(Json(json!({"sent_at_ms": t})))
}

#[derive(Deserialize)]
struct ResultReq {
    device: String,
    samples_ms: Vec<f64>,
}

/// Store a calibration result: median → latency, p95 spread → jitter.
async fn calibrate_result(State(s): State<AppState>, Json(r): Json<ResultReq>) -> R<Json<Value>> {
    let mut v: Vec<f64> = r
        .samples_ms
        .into_iter()
        .filter(|x| x.is_finite() && *x >= 0.0 && *x < 10_000.0)
        .collect();
    if v.len() < 3 {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "need at least 3 valid samples".into(),
        ));
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = v[v.len() / 2];
    let p95 = v[((v.len() as f64 * 0.95).ceil() as usize).min(v.len()) - 1];
    let mut devices = s.project.devices()?;
    let d = devices
        .iter_mut()
        .find(|d| d.id == r.device)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "no such device".into()))?;
    d.timing.transport_latency_ms = median as f32;
    d.timing.device_response_ms = 0.0;
    d.timing.jitter_ms_p95 = (p95 - median) as f32;
    d.timing.measured_at = Some(chrono::Utc::now().timestamp() as u64);
    let out = json!({"device": d.id, "latency_ms": median, "jitter_ms_p95": p95 - median, "samples": v.len()});
    s.project.save_devices(&devices)?;
    Ok(Json(out))
}

async fn music_now(State(s): State<AppState>) -> Json<Value> {
    let np = s.now_playing.lock().unwrap().clone();
    let pos = np.position_ms(chrono::Utc::now().timestamp_millis() as f64 / 1000.0);
    Json(json!({"now_playing": np, "position_ms": pos}))
}

async fn mcp(State(s): State<AppState>, Json(req): Json<Value>) -> Response {
    let p = s.project.clone();
    let out = tokio::task::spawn_blocking(move || {
        if let Some(batch) = req.as_array() {
            let v: Vec<Value> = batch
                .iter()
                .filter_map(|r| crate::mcp::handle(&p, r))
                .collect();
            if v.is_empty() {
                None
            } else {
                Some(Value::Array(v))
            }
        } else {
            crate::mcp::handle(&p, &req)
        }
    })
    .await
    .ok()
    .flatten();
    match out {
        Some(v) => Json(v).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

/// WebSocket: status/live-preview push at ~20 Hz plus NTP-style clock sync
/// (`{"type":"ping","client_t":…}` → `{"type":"pong","client_t":…,"server_t":…}`).
async fn ws(State(s): State<AppState>, up: WebSocketUpgrade) -> Response {
    up.on_upgrade(move |sock| ws_session(sock, s))
}

async fn ws_session(mut sock: WebSocket, s: AppState) {
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    let last = Arc::new(Mutex::new(String::new()));
    loop {
        tokio::select! {
            _ = tick.tick() => {
                let st = s.engine.snapshot();
                let msg = json!({"type": "status", "server_t": s.engine.now_ms(), "state": st.state, "sequence": st.sequence, "position_ms": st.position_ms, "duration_ms": st.duration_ms, "live": st.live.iter().map(|(k, v)| (k.clone(), v.iter().map(|c| c.to_hex()).collect::<Vec<_>>())).collect::<BTreeMap<_, _>>()}).to_string();
                let mut l = last.lock().unwrap().clone();
                // Only push when something changed besides the clock.
                let key = msg.split("\"server_t\"").next().unwrap_or("").to_string() + &st.position_ms.to_string() + &format!("{:?}", st.live);
                if key != l {
                    l = key;
                    *last.lock().unwrap() = l;
                    if sock.send(Message::Text(msg)).await.is_err() { return; }
                }
            }
            m = sock.recv() => {
                let Some(Ok(Message::Text(t))) = m else { return };
                let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
                if v["type"] == "ping" {
                    let pong = json!({"type": "pong", "client_t": v["client_t"], "server_t": s.engine.now_ms()});
                    if sock.send(Message::Text(pong.to_string())).await.is_err() { return; }
                }
            }
        }
    }
}

#[derive(Deserialize)]
#[cfg_attr(not(feature = "hue"), allow(dead_code))]
struct HueReq {
    bridge: String,
    #[serde(default)]
    application_id: Option<String>,
}

fn http_body(raw: &str) -> &str {
    raw.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or(raw)
}

/// Hue pairing: press the bridge link button, then call this. Returns the
/// application key (`username`) and `clientkey` for Entertainment streaming.
async fn hue_pair(Json(r): Json<HueReq>) -> R<Json<Value>> {
    #[cfg(feature = "hue")]
    {
        let raw = tokio::task::spawn_blocking(move || {
            marquee_drivers::hue::dtls::https(
                &r.bridge,
                "POST",
                "/api",
                "",
                r#"{"devicetype":"marquee#server","generateclientkey":true}"#,
            )
        })
        .await??;
        let v: Value = serde_json::from_str(http_body(&raw).trim())
            .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e.to_string()))?;
        Ok(Json(v))
    }
    #[cfg(not(feature = "hue"))]
    {
        let _ = (r, http_body(""));
        Err(ApiError(
            StatusCode::NOT_IMPLEMENTED,
            "built without hue support".into(),
        ))
    }
}

/// List entertainment configurations (areas) and their channels.
async fn hue_areas(Json(r): Json<HueReq>) -> R<Json<Value>> {
    #[cfg(feature = "hue")]
    {
        let key = r.application_id.clone().unwrap_or_default();
        let raw = tokio::task::spawn_blocking(move || {
            marquee_drivers::hue::dtls::https(
                &r.bridge,
                "GET",
                "/clip/v2/resource/entertainment_configuration",
                &key,
                "",
            )
        })
        .await??;
        let v: Value = serde_json::from_str(http_body(&raw).trim())
            .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e.to_string()))?;
        Ok(Json(v))
    }
    #[cfg(not(feature = "hue"))]
    {
        let _ = r;
        Err(ApiError(
            StatusCode::NOT_IMPLEMENTED,
            "built without hue support".into(),
        ))
    }
}

#[derive(Deserialize, serde::Serialize)]
struct AnalyzeReq {
    /// File name under `<project>/audio/`.
    audio: String,
    sequence: String,
    #[serde(default)]
    strobe_allowed: bool,
    #[serde(default)]
    palette: Option<Vec<String>>,
}

/// Queue an analysis + auto-sequence job for the Python worker.
async fn analyze(State(s): State<AppState>, Json(r): Json<AnalyzeReq>) -> R<Json<Value>> {
    if !crate::project::valid_name(&r.sequence) || !crate::project::valid_name(&r.audio) {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid name".into()));
    }
    if !s.project.root.join("audio").join(&r.audio).exists() {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            format!("audio/{} not found", r.audio),
        ));
    }
    let q = s.project.root.join("analysis").join("queue");
    std::fs::create_dir_all(&q)?;
    let job = format!(
        "{}-{}",
        chrono::Utc::now().timestamp_millis(),
        r.sequence.replace(' ', "_")
    );
    crate::project::atomic_write(
        &q.join(format!("{job}.json")),
        serde_json::to_string(&r)?.as_bytes(),
    )?;
    Ok(Json(json!({"job": job})))
}

async fn analyze_status(State(s): State<AppState>, Path(job): Path<String>) -> R<Json<Value>> {
    if !crate::project::valid_name(&job) {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid job".into()));
    }
    let q = s.project.root.join("analysis").join("queue");
    if q.join(format!("{job}.json")).exists() && !q.join(format!("{job}.status")).exists() {
        return Ok(Json(json!({"state": "queued"})));
    }
    match std::fs::read_to_string(q.join(format!("{job}.status"))) {
        Ok(t) => Ok(Json(serde_json::from_str(&t)?)),
        Err(_) => Err(ApiError(StatusCode::NOT_FOUND, "unknown job".into())),
    }
}
