//! REST + WebSocket + MCP routes.

use std::collections::{BTreeMap, BTreeSet};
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
use crate::project::{Project, Settings};

#[derive(Clone)]
pub struct AppState {
    pub project: Project,
    pub engine: Engine,
    pub token: Option<String>,
    pub plugins: crate::plugins::PluginManager,
    /// Show mode + the Music Assistant client (if configured).
    pub show: crate::showmode::ShowMode,
    /// Scheduled shows (state shared with the runner).
    pub scheduler: crate::showrunner::Scheduler,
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
        .route("/api/sequences", get(list_sequences).post(create_sequence))
        .route(
            "/api/sequences/:name",
            get(get_sequence).put(put_sequence).delete(delete_sequence),
        )
        .route("/api/sequences/:name/rename", post(rename_sequence))
        .route("/api/sequences/:name/duplicate", post(duplicate_sequence))
        .route("/api/sequences/:name/preview", get(preview))
        .route("/api/preview", post(preview_unsaved))
        .route("/api/sequences/:name/export/fseq", get(export_fseq))
        .route("/api/sequences/:name/export/xsq", get(export_xsq))
        .route("/api/import/xsq/:name", post(import_xsq))
        .route("/api/import/rgbeffects", post(import_rgbeffects))
        .route("/api/playlists", get(get_playlists).put(put_playlists))
        .route("/api/schedules", get(get_schedules).put(put_schedules))
        .route("/api/play", post(play))
        .route("/api/stop", post(stop))
        .route("/api/schedule/status", get(schedule_status))
        .route("/api/schedule/resume", post(schedule_resume))
        .route("/api/play-playlist", post(play_playlist))
        .route("/api/playlist/skip", post(playlist_skip))
        .route("/api/seek", post(seek))
        .route("/api/blackout", post(blackout))
        .route("/api/calibrate/step", post(calibrate_step))
        .route("/api/calibrate/result", post(calibrate_result))
        .route("/api/music/now", get(music_now))
        .route("/api/music/players", get(music_players))
        .route(
            "/api/calibrate/devices/:id",
            axum::routing::delete(reset_device_calibration),
        )
        .route(
            "/api/calibrate/speakers/:player",
            axum::routing::delete(reset_speaker_calibration),
        )
        .route("/api/calibrate/audio/start", post(calibrate_audio_start))
        .route("/api/calibrate/audio/result", post(calibrate_audio_result))
        .route("/api/audio", get(audio_search))
        .route("/api/analyze", post(analyze).get(list_jobs))
        .route("/api/analyze/:job", get(analyze_status).delete(remove_job))
        .route("/api/catalog", get(catalog))
        .route("/api/themes", get(list_themes))
        .route("/api/themes/recommend", get(recommend_scene))
        .route("/api/themes/apply", post(apply_scene))
        .route("/api/themes/:id", get(get_theme).delete(delete_theme))
        .route("/api/themes/:id/scenes", post(create_scene))
        .route(
            "/api/themes/:id/scenes/:scene",
            axum::routing::put(update_scene).delete(delete_scene),
        )
        .route("/api/themes/:id/scenes/:scene/usage", get(scene_usage))
        .route("/api/catalog/models", post(add_custom_model))
        .route("/api/ecosystems/:id/connect", post(eco_connect))
        .route("/api/ecosystems/:id", axum::routing::delete(eco_disconnect))
        .route("/api/ecosystems/:id/discover", get(eco_discover))
        .route("/api/ecosystems/:id/resolve", post(eco_resolve))
        .route("/api/setup/apply", post(setup_apply))
        .route("/api/devices/add", post(add_device))
        .route(
            "/api/devices/:id",
            axum::routing::patch(update_device).delete(remove_device),
        )
        .route("/api/devices/:id/probe", post(probe_device))
        .route("/api/about", get(about))
        .route("/api/about/check", get(check_updates))
        .route("/api/about/update", get(update_status).post(start_update))
        .route("/mcp", post(mcp))
        .route("/ws", get(ws))
        .layer(middleware::from_fn_with_state(state.clone(), auth));
    Router::new()
        .route(
            "/api/health",
            get(|| async {
                Json(json!({"ok": true, "version": crate::updates::VERSION, "commit": crate::updates::COMMIT}))
            }),
        )
        // The guest page is public on purpose: what's playing and when, nothing else.
        .route("/api/guest", get(guest))
        // Speakers can't send the API token; media links carry their own key.
        .route("/media/:key/:file", get(media))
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
    let problems = l.check_roles();
    if !problems.is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, problems.join("; ")));
    }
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
    new.time_zone = new
        .time_zone
        .map(|z| z.trim().to_string())
        .filter(|z| !z.is_empty());
    if let Some(z) = &new.time_zone {
        if z.parse::<chrono_tz::Tz>().is_err() {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                format!("unknown time zone {z:?}; use a name like America/New_York"),
            ));
        }
    }
    if let (Some(n), Some(o)) = (new.music_assistant.as_mut(), old.music_assistant.as_ref()) {
        if n.token == "********" {
            n.token = o.token.clone();
        }
    }
    s.project.save_settings(&new)?;
    s.show.configure(new.music_assistant.as_ref());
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
#[derive(Deserialize)]
struct NewSequence {
    name: String,
    /// Length in ms; taken from the song's analysis when a song is given and
    /// this is omitted.
    #[serde(default)]
    duration_ms: Option<u32>,
    #[serde(default)]
    audio: Option<String>,
}

/// Create an empty sequence (one layer, no effects) to build by hand.
async fn create_sequence(State(s): State<AppState>, Json(r): Json<NewSequence>) -> R<Json<Value>> {
    let name = r.name.trim().to_string();
    if !crate::project::valid_name(&name) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "sequence names may use letters, numbers, spaces, - and _".into(),
        ));
    }
    if s.project.sequence_names()?.contains(&name) {
        return Err(ApiError(
            StatusCode::CONFLICT,
            format!("a sequence called {name} already exists"),
        ));
    }
    if let Some(a) = &r.audio {
        crate::library::resolve(&s.project.root, a)
            .map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;
    }
    let duration = r.duration_ms.unwrap_or(60_000);
    if !(1_000..=3_600_000).contains(&duration) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "length must be between 1 second and 1 hour".into(),
        ));
    }
    let mut seq = Sequence::new(&name, duration, 25);
    seq.audio = r.audio.clone();
    seq.layers.push(marquee_model::sequence::Layer {
        name: "Layer 1".into(),
        blend: Default::default(),
        opacity: 1.0,
        effects: vec![],
        generated: false,
    });
    s.project.save_sequence(&name, &seq)?;
    Ok(Json(json!({"created": name})))
}

/// The running version and whether this install can update itself.
async fn about(State(s): State<AppState>) -> Json<Value> {
    Json(crate::updates::about(&s.project.root))
}

/// Fetch from the git remote and list what's new since this build.
async fn check_updates() -> R<Json<Value>> {
    let src = crate::updates::source_dir().ok_or_else(|| {
        ApiError(
            StatusCode::NOT_FOUND,
            "Marquee isn't running from a git checkout, so there's nothing to compare with.".into(),
        )
    })?;
    crate::updates::check(&src, crate::updates::COMMIT, true)
        .await
        .map(Json)
        .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e))
}

async fn update_status(State(s): State<AppState>) -> Json<Value> {
    Json(crate::updates::status(&s.project.root))
}

/// Ask the host's update service to pull, rebuild and restart.
#[derive(Deserialize, Default)]
struct UpdateRequest {
    #[serde(default)]
    force: bool,
}

async fn start_update(
    State(s): State<AppState>,
    body: Option<Json<UpdateRequest>>,
) -> R<(StatusCode, Json<Value>)> {
    let force = body.map(|b| b.0.force).unwrap_or_default();
    let (ok, reason) = crate::updates::self_update(crate::updates::source_dir().as_deref());
    if !ok {
        return Err(ApiError(StatusCode::CONFLICT, reason.unwrap_or_default()));
    }
    if s.engine.snapshot().state == "playing" {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "A show is playing. Stop it first: updating restarts Marquee.".into(),
        ));
    }
    let root = &s.project.root;
    if crate::updates::busy(&crate::updates::status(root)) {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "An update is already running.".into(),
        ));
    }
    crate::updates::request(root, force)?;
    Ok((StatusCode::ACCEPTED, Json(crate::updates::status(root))))
}

fn not_playing(s: &AppState, name: &str) -> R<()> {
    let st = s.engine.snapshot();
    if st.state == "playing" && st.sequence.as_deref() == Some(name) {
        return Err(ApiError(
            StatusCode::CONFLICT,
            format!("{name} is playing; stop the show first"),
        ));
    }
    Ok(())
}

fn seq_error(e: anyhow::Error) -> ApiError {
    let m = e.to_string();
    let code = if m.contains("already exists") {
        StatusCode::CONFLICT
    } else if m.contains("not found") {
        StatusCode::NOT_FOUND
    } else {
        StatusCode::BAD_REQUEST
    };
    ApiError(code, m)
}

async fn delete_sequence(State(s): State<AppState>, Path(n): Path<String>) -> R<Json<Value>> {
    not_playing(&s, &n)?;
    let playlists = s.project.delete_sequence(&n).map_err(seq_error)?;
    Ok(Json(
        json!({"deleted": n, "removed_from_playlists": playlists}),
    ))
}

#[derive(Deserialize)]
struct ToName {
    to: String,
}

async fn rename_sequence(
    State(s): State<AppState>,
    Path(n): Path<String>,
    Json(r): Json<ToName>,
) -> R<Json<Value>> {
    not_playing(&s, &n)?;
    let to = r.to.trim();
    let playlists = s.project.rename_sequence(&n, to).map_err(seq_error)?;
    Ok(Json(
        json!({"renamed": n, "to": to, "playlists_updated": playlists}),
    ))
}

async fn duplicate_sequence(
    State(s): State<AppState>,
    Path(n): Path<String>,
    Json(r): Json<ToName>,
) -> R<Json<Value>> {
    let to = r.to.trim();
    s.project.duplicate_sequence(&n, to).map_err(seq_error)?;
    Ok(Json(json!({"created": to})))
}

fn scene_error(e: crate::user_themes::EditError) -> ApiError {
    use crate::user_themes::Refusal::*;
    let code = match e.0 {
        NotFound => StatusCode::NOT_FOUND,
        ReadOnly => StatusCode::FORBIDDEN,
        Conflict => StatusCode::CONFLICT,
        Invalid => StatusCode::BAD_REQUEST,
    };
    ApiError(code, e.1)
}

async fn create_scene(
    State(s): State<AppState>,
    Path(theme): Path<String>,
    Json(r): Json<crate::user_themes::SceneInput>,
) -> R<Json<Value>> {
    let key = crate::user_themes::create(&s.project, &theme, &r).map_err(scene_error)?;
    Ok(Json(json!({"key": key})))
}

async fn update_scene(
    State(s): State<AppState>,
    Path((theme, scene)): Path<(String, String)>,
    Json(r): Json<crate::user_themes::SceneInput>,
) -> R<Json<Value>> {
    let key = crate::user_themes::update(&s.project, &theme, &scene, &r).map_err(scene_error)?;
    Ok(Json(json!({"key": key})))
}

async fn delete_scene(
    State(s): State<AppState>,
    Path((theme, scene)): Path<(String, String)>,
) -> R<Json<Value>> {
    let gone = crate::user_themes::delete(&s.project, &theme, &scene).map_err(scene_error)?;
    Ok(Json(
        json!({"deleted": format!("{theme}:{scene}"), "collection_removed": gone}),
    ))
}

async fn delete_theme(State(s): State<AppState>, Path(theme): Path<String>) -> R<Json<Value>> {
    crate::user_themes::delete_collection(&s.project, &theme).map_err(scene_error)?;
    Ok(Json(json!({"deleted": theme})))
}

/// Saved sequences with effects from a scene (they keep working if the
/// scene is changed or deleted).
async fn scene_usage(
    State(s): State<AppState>,
    Path((theme, scene)): Path<(String, String)>,
) -> R<Json<Value>> {
    let p = s.project.clone();
    let used = tokio::task::spawn_blocking(move || crate::user_themes::usage(&p, &theme, &scene))
        .await??;
    Ok(Json(json!({"sequences": used})))
}

async fn preview(State(s): State<AppState>, Path(n): Path<String>) -> R<Json<Value>> {
    let p = s.project.clone();
    let v = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        lanes_json(&p, &p.sequence(&n)?)
    })
    .await??;
    Ok(Json(v))
}

/// Preview an unsaved sequence (the editor's working copy). Nothing is
/// saved and nothing is sent to lights.
async fn preview_unsaved(State(s): State<AppState>, Json(seq): Json<Sequence>) -> R<Json<Value>> {
    let p = s.project.clone();
    let v = tokio::task::spawn_blocking(move || lanes_json(&p, &seq)).await??;
    Ok(Json(v))
}

/// What each device will do, after the degradation compiler.
fn lanes_json(p: &crate::project::Project, seq: &Sequence) -> anyhow::Result<Value> {
    let devices = p.devices()?;
    let show = render_show(&p.layout()?, &devices, seq, &degrade_opts(&p.settings()?));
    let lanes: Vec<Value> = devices
        .iter()
        .map(|d| {
            let prog = &show.programs[&d.id];
            let ev: Vec<Value> = prog.events().iter().take(5000).map(|(t, c)| json!([t, c.iter().map(|x| x.to_hex()).collect::<Vec<_>>()])).collect();
            json!({"device": d.id, "name": d.name, "tier": d.tier, "kind": match prog { marquee_render::DeviceProgram::Frames{..} => "frames", marquee_render::DeviceProgram::Keyframes{..} => "keyframes", marquee_render::DeviceProgram::Cues{..} => "cues" }, "events": ev})
        })
        .collect();
    Ok(json!({"frame_ms": show.frame_ms, "frames": show.frame_count, "lanes": lanes}))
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

/// A sequence rendered and compiled for every enabled device.
pub struct Prepared {
    pub show: marquee_render::RenderedShow,
    pub devices: Vec<Device>,
    pub bridge_rates: std::collections::HashMap<String, f64>,
    pub audio: Option<String>,
}

pub fn prepare(project: &Project, name: &str) -> anyhow::Result<Prepared> {
    let mut seq = project.sequence(name)?;
    let st = project.settings()?;
    apply_master(&mut seq, st.master_brightness);
    let devices: Vec<Device> = project
        .devices()?
        .into_iter()
        .filter(|d| d.enabled)
        .collect();
    let show = render_show(&project.layout()?, &devices, &seq, &degrade_opts(&st));
    Ok(Prepared {
        show,
        devices,
        bridge_rates: st.bridge_rates,
        audio: seq.audio,
    })
}

/// Lights-only playback (no audio sync).
pub fn start_sequence(project: &Project, engine: &Engine, r: &PlayReq) -> anyhow::Result<()> {
    let p = prepare(project, &r.sequence)?;
    engine.send(Cmd::Play {
        name: r.sequence.clone(),
        show: p.show,
        devices: p.devices,
        from_ms: r.from_ms,
        audio_latency_ms: 0.0,
        bridge_rates: p.bridge_rates,
    });
    engine.send(Cmd::Mode {
        mode: "lights".into(),
        player: None,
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

/// With `player`, show mode: Music Assistant plays the song and the lights
/// follow it. Without, the lights run on their own timeline.
async fn play(State(s): State<AppState>, Json(r): Json<PlayReq>) -> R<Json<Value>> {
    s.scheduler.cancel_manual(); // a single sequence replaces a playlist started by hand
    if let Some(player) = r.player.clone().filter(|p| !p.is_empty()) {
        s.show.start(&r.sequence, &player, r.from_ms).await?;
        return Ok(Json(
            json!({"playing": true, "mode": "show", "player": player}),
        ));
    }
    s.show.stop().await;
    let (p, e) = (s.project.clone(), s.engine.clone());
    tokio::task::spawn_blocking(move || start_sequence(&p, &e, &r)).await??;
    Ok(Json(json!({"playing": true, "mode": "lights"})))
}

async fn stop(State(s): State<AppState>) -> Json<Value> {
    s.scheduler.stopped_by_hand();
    s.show.stop().await;
    Json(json!({"stopped": true}))
}

/// Server clock, what the schedule is doing and when the next show starts.
async fn schedule_status(State(s): State<AppState>) -> R<Json<Value>> {
    use crate::calendar::{active_until, current, next_start};
    let st = s.project.settings()?;
    let scheds = s.project.schedules()?;
    let playlists = s.project.playlists()?;
    let (now, site) = crate::showrunner::local_now(&st);
    let now_ms = chrono::Utc::now().timestamp_millis();
    // Schedule times are whole minutes; round away the gap between the two clock reads.
    let to_ms = |t: chrono::NaiveDateTime| {
        ((now_ms + (t - now).num_milliseconds()) as f64 / 1000.0).round() as i64 * 1000
    };
    let pl_name = |id: &str| {
        playlists
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| id.to_string())
    };
    let ma = s.show.ma();
    let player_name = |id: &Option<String>| -> Option<String> {
        let id = id.as_ref()?;
        Some(
            ma.as_ref()
                .and_then(|m| m.player(id))
                .and_then(|p| p.name)
                .unwrap_or_else(|| id.clone()),
        )
    };
    let slot_json = |sc: &marquee_model::Schedule| {
        let player = crate::showrunner::slot_player(sc, &st);
        json!({"schedule": sc.id, "playlist": sc.playlist, "playlist_name": pl_name(&sc.playlist),
               "player": player, "player_name": player_name(&player)})
    };
    let active = current(&scheds, now, site).map(|sc| {
        let mut v = slot_json(sc);
        v["until_ms"] = json!(active_until(&scheds, now, site).map(to_ms));
        v
    });
    let next = next_start(&scheds, now, site).map(|(at, sc)| {
        let mut v = slot_json(sc);
        v["at_ms"] = json!(to_ms(at));
        v
    });
    let snap = s.scheduler.snapshot();
    let default_player = st
        .music_assistant
        .as_ref()
        .and_then(|m| m.player_id.clone())
        .filter(|p| !p.is_empty());
    Ok(Json(json!({
        "server_ms": now_ms,
        "utc_offset_min": site.utc_offset_min,
        "time_zone": crate::showrunner::time_zone_name(&st),
        // Server on UTC with no zone chosen: shows run at UTC clock times.
        "time_zone_unset": st.time_zone.as_deref().unwrap_or("").trim().is_empty()
            && crate::showrunner::host_is_utc(),
        "host_time_zone": crate::showrunner::host_time_zone(),
        "active": active,
        "next": next,
        "running": snap.running.as_ref().map(|r| {
            let mut v = json!(r);
            v["playlist_name"] = json!(pl_name(&r.playlist));
            v["by_hand"] = json!(r.schedule == crate::showrunner::NOW_ID);
            v
        }),
        "paused": snap.paused.is_some(),
        "problem": snap.problem,
        "default_player": default_player,
        "default_player_name": player_name(&default_player),
    })))
}

/// Everything the view-only guest page shows, and nothing else: no device,
/// speaker or network details, no controls.
async fn guest(State(s): State<AppState>) -> R<Json<Value>> {
    use crate::calendar::{active_until, current, next_start, windows_on};
    let st = s.project.settings()?;
    let scheds = s.project.schedules()?;
    let playlists = s.project.playlists()?;
    let (now, site) = crate::showrunner::local_now(&st);
    let now_ms = chrono::Utc::now().timestamp_millis();
    let to_ms = |t: chrono::NaiveDateTime| {
        ((now_ms + (t - now).num_milliseconds()) as f64 / 1000.0).round() as i64 * 1000
    };
    let pl_name = |id: &str| {
        playlists
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| id.to_string())
    };

    let e = s.engine.snapshot();
    let snap = s.scheduler.snapshot();
    let playing = e.state == "playing";
    let from_playlist = snap
        .running
        .as_ref()
        .filter(|r| playing && e.sequence.as_deref() == Some(r.sequence.as_str()));
    // A few colours from the lights right now, for a glow on the page.
    let colors: Vec<String> = if playing {
        e.live
            .values()
            .filter_map(|v| v.first())
            .filter(|c| (c.r as u16 + c.g as u16 + c.b as u16) > 30)
            .take(24)
            .map(|c| format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b))
            .collect()
    } else {
        vec![]
    };
    let now_playing = playing.then(|| {
        json!({
            "title": e.sequence,
            "position_ms": e.position_ms,
            "duration_ms": e.duration_ms,
            "paused": e.paused,
            "with_music": e.mode.as_deref() == Some("show"),
            "playlist": from_playlist.map(|r| pl_name(&r.playlist)),
            "song": from_playlist.map(|r| r.position),
            "songs": from_playlist.map(|r| r.total),
            "next": from_playlist.and_then(|_| s.scheduler.peek_next(&playlists)),
        })
    });

    let show_on = current(&scheds, now, site).map(|sc| {
        json!({"playlist": pl_name(&sc.playlist),
               "until_ms": active_until(&scheds, now, site).map(to_ms)})
    });
    let next_show = next_start(&scheds, now, site)
        .map(|(at, sc)| json!({"playlist": pl_name(&sc.playlist), "at_ms": to_ms(at)}));

    // Seven days of show windows, starting today.
    let midnight = now.date().and_time(chrono::NaiveTime::MIN);
    let week: Vec<Value> = (0..7)
        .map(|d| {
            let date = now.date() + chrono::Duration::days(d);
            let day0 = midnight + chrono::Duration::days(d);
            let shows: Vec<Value> = windows_on(&scheds, date, site)
                .into_iter()
                .map(|(sc, a, b)| {
                    let at = |m: f64| to_ms(day0 + chrono::Duration::seconds((m * 60.0) as i64));
                    json!({"playlist": pl_name(&sc.playlist), "start_ms": at(a), "end_ms": at(b)})
                })
                .collect();
            json!({"date": date.to_string(), "day_ms": to_ms(day0), "shows": shows})
        })
        .collect();

    Ok(Json(json!({
        "server_ms": now_ms,
        "utc_offset_min": site.utc_offset_min,
        "time_zone": crate::showrunner::time_zone_name(&st),
        "playing": now_playing,
        "colors": colors,
        "show_on": show_on,
        "next_show": next_show,
        "week": week,
    })))
}

#[derive(Deserialize)]
struct PlayPlaylistReq {
    playlist: String,
    /// Music Assistant speaker; empty or absent plays the lights only.
    #[serde(default)]
    player: Option<String>,
}

/// Play a playlist now, from its first song, on the chosen speaker. It
/// outranks the schedule until it has played through or Stop is pressed.
async fn play_playlist(
    State(s): State<AppState>,
    Json(req): Json<PlayPlaylistReq>,
) -> R<Json<Value>> {
    let pl = s
        .project
        .playlists()?
        .into_iter()
        .find(|p| p.id == req.playlist)
        .ok_or_else(|| {
            ApiError(
                StatusCode::BAD_REQUEST,
                format!("no playlist “{}”", req.playlist),
            )
        })?;
    let n = pl
        .items
        .iter()
        .filter(|i| matches!(i, marquee_model::schedule::PlaylistItem::Sequence { .. }))
        .count();
    if n == 0 {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            format!("“{}” has no sequences in it", pl.name),
        ));
    }
    let player = req.player.unwrap_or_default();
    if !player.is_empty() && s.show.ma().is_none() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Music Assistant isn't set up; add its address in Settings".into(),
        ));
    }
    s.scheduler.play_playlist(&pl.id, &player);
    crate::showrunner::stop_then_step(&s.project, &s.engine, &s.show, &s.scheduler).await;
    Ok(Json(json!({"playing": pl.id, "songs": n})))
}

/// Next song of the playlist that's playing (by hand or on schedule).
async fn playlist_skip(State(s): State<AppState>) -> R<Json<Value>> {
    if !s.scheduler.skip() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "no playlist is playing".into(),
        ));
    }
    crate::showrunner::stop_then_step(&s.project, &s.engine, &s.show, &s.scheduler).await;
    Ok(Json(json!({"skipped": true})))
}

async fn schedule_resume(State(s): State<AppState>) -> Json<Value> {
    s.scheduler.resume();
    Json(json!({"resumed": true}))
}

#[derive(Deserialize)]
struct SeekReq {
    position_ms: f64,
}

async fn seek(State(s): State<AppState>, Json(r): Json<SeekReq>) -> R<Json<Value>> {
    s.show.seek(r.position_ms).await?;
    Ok(Json(json!({"ok": true})))
}

/// Stop everything (the red Stop button): black out and hold the schedule,
/// so a scheduled show doesn't start the next song straight away.
/// `POST /api/schedule/resume` turns it back on.
async fn blackout(State(s): State<AppState>) -> Json<Value> {
    s.scheduler.stopped_all();
    s.show.stop().await;
    s.engine.send(Cmd::Blackout);
    Json(json!({"blackout": true, "schedule_held": s.scheduler.holding()}))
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
    let Some(ma) = s.show.ma() else {
        return Json(json!({"configured": false}));
    };
    let np = ma.now_playing();
    let pos = np
        .as_ref()
        .and_then(|p| p.position_ms(crate::ma::unix_now()));
    Json(json!({"configured": true, "status": ma.status(), "now_playing": np, "position_ms": pos}))
}

/// Music Assistant players, with their calibrated audio latency.
async fn music_players(State(s): State<AppState>) -> R<Json<Value>> {
    let Some(ma) = s.show.ma() else {
        return Ok(Json(json!({"configured": false, "players": []})));
    };
    let lat = s.project.settings()?.audio_latency_ms;
    let players: Vec<Value> = ma.players().into_iter().map(|p| json!({"player_id": p.player_id, "name": p.name, "state": p.state, "latency_ms": lat.get(&p.player_id)})).collect();
    Ok(Json(
        json!({"configured": true, "status": ma.status(), "default": ma.default_player(), "players": players}),
    ))
}

/// Song (or click track) for a speaker, behind an expiring key. Range
/// requests are supported because players seek.
async fn media(
    State(s): State<AppState>,
    Path((key, file)): Path<(String, String)>,
    req: Request,
) -> Response {
    let file = crate::media::url_decode(&file);
    let Some(path) = s.show.media.lookup(&key, &file) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    use tower::ServiceExt;
    // ServeFile's error type is Infallible: I/O problems come back as responses.
    let Ok(r) = tower_http::services::ServeFile::new(path)
        .oneshot(req)
        .await;
    r.into_response()
}

#[derive(Deserialize)]
struct AudioCalReq {
    player: String,
}

/// A/V calibration, step 1: play a click track on the player and report
/// when (in server time) its position 0 happened according to MA. Clicks
/// are at `click_start_ms + k × interval_ms`; the phone's microphone hears
/// them later by the player's real latency.
async fn calibrate_audio_start(
    State(s): State<AppState>,
    Json(r): Json<AudioCalReq>,
) -> R<Json<Value>> {
    let ma = s.show.ma().ok_or_else(|| {
        ApiError(
            StatusCode::BAD_REQUEST,
            "Music Assistant isn't set up".into(),
        )
    })?;
    let path = s.project.render_dir("calibration")?.join("clicks.wav");
    crate::project::atomic_write(&path, &crate::media::click_track(6))?;
    s.show.stop().await;
    let url = s.show.link_for(path)?;
    let key = url
        .split("/media/")
        .nth(1)
        .and_then(|x| x.split('/').next())
        .unwrap_or_default()
        .to_string();
    let mut rx = ma.subscribe();
    ma.call(
        "player_queues/play_media",
        json!({"queue_id": r.player, "media": [url], "option": "replace"}),
    )
    .await?;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let ev = match tokio::time::timeout_at(deadline, rx.recv()).await {
            Err(_) => {
                return Err(ApiError(
                    StatusCode::GATEWAY_TIMEOUT,
                    format!("{} didn't start playing", r.player),
                ))
            }
            Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
            Ok(Err(e)) => return Err(e.into()),
            Ok(Ok(ev)) => ev,
        };
        if ev.player_id == r.player && ev.playing() && crate::showmode::is_ours(&ev, &key) {
            if let Some(pos) = ev.position_ms(crate::ma::unix_now()) {
                return Ok(Json(
                    json!({"anchor_server_ms": s.engine.now_ms() - pos, "click_start_ms": crate::media::CLICK_START_MS, "interval_ms": crate::media::CLICK_INTERVAL_MS, "clicks": 6}),
                ));
            }
        }
    }
}

#[derive(Deserialize)]
struct AudioResultReq {
    player: String,
    samples_ms: Vec<f64>,
}

/// A/V calibration, step 2: store the median heard-minus-expected delay.
/// Forget a light's measured delay and go back to the catalog estimate.
async fn reset_device_calibration(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> R<Json<Value>> {
    let cat = s.project.catalog()?;
    let mut devices = s.project.devices()?;
    let d = devices
        .iter_mut()
        .find(|d| d.id == id)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "no such device".into()))?;
    let mode_latency = d
        .config
        .get("catalog_model")
        .and_then(|v| v.as_str())
        .and_then(|m| cat.model(m))
        .and_then(|m| {
            m.mode(d.config.get("mode").and_then(|v| v.as_str()))
                .cloned()
        })
        .and_then(|spec| spec.latency_ms);
    let latency = marquee_model::catalog::estimated_latency_ms(d.tier, mode_latency);
    d.timing.transport_latency_ms = latency;
    d.timing.device_response_ms = 0.0;
    d.timing.jitter_ms_p95 = latency * 0.25;
    d.timing.measured_at = None;
    let out = json!({"device": d.id, "latency_ms": latency});
    s.project.save_devices(&devices)?;
    Ok(Json(out))
}

/// Forget a speaker's measured delay.
async fn reset_speaker_calibration(
    State(s): State<AppState>,
    Path(player): Path<String>,
) -> R<Json<Value>> {
    let mut st = s.project.settings()?;
    if st.audio_latency_ms.remove(&player).is_none() {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "no measured delay for that speaker".into(),
        ));
    }
    s.project.save_settings(&st)?;
    Ok(Json(json!({"removed": player})))
}

async fn calibrate_audio_result(
    State(s): State<AppState>,
    Json(r): Json<AudioResultReq>,
) -> R<Json<Value>> {
    let mut v: Vec<f64> = r
        .samples_ms
        .into_iter()
        .filter(|x| x.is_finite() && x.abs() < 10_000.0)
        .collect();
    if v.len() < 3 {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "need at least 3 clicks; move the phone closer to the speaker".into(),
        ));
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = v[v.len() / 2];
    let spread = v[v.len() - 1] - v[0];
    let mut st = s.project.settings()?;
    st.audio_latency_ms.insert(r.player.clone(), median);
    s.project.save_settings(&st)?;
    Ok(Json(
        json!({"player": r.player, "latency_ms": median, "spread_ms": spread, "samples": v.len()}),
    ))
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
                let msg = json!({"type": "status", "server_t": s.engine.now_ms(), "state": st.state, "sequence": st.sequence, "position_ms": st.position_ms, "duration_ms": st.duration_ms, "mode": st.mode, "player": st.player, "paused": st.paused, "live": st.live.iter().map(|(k, v)| (k.clone(), v.iter().map(|c| c.to_hex()).collect::<Vec<_>>())).collect::<BTreeMap<_, _>>()}).to_string();
                let mut l = last.lock().unwrap().clone();
                // Only push when something changed besides the clock.
                let key = msg.split("\"server_t\"").next().unwrap_or("").to_string() + &st.position_ms.to_string() + &format!("{:?}", st.live) + &st.state;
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
struct AnalyzeReq {
    /// Song path relative to `<project>/audio/` (subfolders allowed).
    audio: String,
    sequence: String,
    #[serde(default)]
    strobe_allowed: bool,
    #[serde(default)]
    palette: Option<Vec<String>>,
    /// `theme:scene` to generate with (instead of an automatic palette).
    #[serde(default)]
    scene: Option<String>,
    /// `palette` (default): the scene's exact palette through the normal
    /// auto-sequencer. `full`: also its effects, brightness, motion and roles.
    #[serde(default)]
    scene_mode: Option<marquee_render::scene::Mode>,
}

/// What the worker reads from `analysis/queue/<job>.json`.
#[derive(serde::Serialize)]
struct AnalyzeJob {
    audio: String,
    sequence: String,
    strobe_allowed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    palette: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scene: Option<marquee_model::SceneRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<marquee_render::scene::WorkerStyle>,
}

/// Queue an analysis + auto-sequence job for the Python worker.
async fn analyze(State(s): State<AppState>, Json(r): Json<AnalyzeReq>) -> R<Json<Value>> {
    if !crate::project::valid_name(&r.sequence) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "sequence names may use letters, numbers, spaces, - and _".into(),
        ));
    }
    crate::library::resolve(&s.project.root, &r.audio)
        .map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;
    let mut out = AnalyzeJob {
        audio: r.audio.clone(),
        sequence: r.sequence.clone(),
        strobe_allowed: r.strobe_allowed,
        palette: r.palette.clone(),
        scene: None,
        style: None,
    };
    if let Some(key) = &r.scene {
        if r.palette.is_some() {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                "give either a palette or a scene, not both".into(),
            ));
        }
        let lib = crate::themes::library(&s.project);
        let (t, sc) = lib
            .resolve(key)
            .map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;
        out.palette = Some(sc.palette.iter().map(|c| t.colors[c].hex.clone()).collect());
        out.scene = Some(t.scene_ref(sc));
        if r.scene_mode == Some(marquee_render::scene::Mode::Full) {
            out.style = Some(marquee_render::scene::worker_style(
                t,
                sc,
                &s.project.layout()?,
                &s.project.devices()?,
            ));
        }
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
        serde_json::to_string(&out)?.as_bytes(),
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

/// A worker heartbeat older than this means the worker is not running.
const WORKER_STALE_S: f64 = 20.0;
/// Finished jobs older than this drop out of the list.
const JOB_KEEP_S: f64 = 24.0 * 3600.0;

/// Generation jobs (newest first) and whether the worker is running.
async fn list_jobs(State(s): State<AppState>) -> R<Json<Value>> {
    let q = s.project.root.join("analysis").join("queue");
    Ok(Json(jobs_json(&q, now_s())))
}

fn now_s() -> f64 {
    chrono::Utc::now().timestamp_millis() as f64 / 1000.0
}

/// Shared by `GET /api/analyze` and its tests.
pub(crate) fn jobs_json(q: &std::path::Path, now: f64) -> Value {
    let read = |p: &std::path::Path| -> Option<Value> {
        serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
    };
    let mut ids = BTreeSet::new();
    if let Ok(rd) = std::fs::read_dir(q) {
        for e in rd.flatten() {
            let p = e.path();
            if matches!(
                p.extension().and_then(|x| x.to_str()),
                Some("json" | "status")
            ) {
                if let Some(stem) = p.file_stem().and_then(|x| x.to_str()) {
                    ids.insert(stem.to_string());
                }
            }
        }
    }
    let heartbeat = read(&q.join("worker.alive"));
    let last_seen = heartbeat.as_ref().and_then(|h| h["at"].as_f64());
    let mut jobs = vec![];
    for id in ids.iter().rev() {
        let spec = read(&q.join(format!("{id}.json")));
        let status = read(&q.join(format!("{id}.status")));
        let created = id
            .split('-')
            .next()
            .and_then(|t| t.parse::<f64>().ok())
            .map(|ms| ms / 1000.0);
        let state = match (&spec, &status) {
            (_, Some(st)) => st["state"].as_str().unwrap_or("unknown").to_string(),
            (Some(_), None) => "queued".into(),
            (None, None) => continue,
        };
        let finished = status.as_ref().and_then(|st| st["finished_at"].as_f64());
        if matches!(state.as_str(), "done" | "error")
            && now - finished.or(created).unwrap_or(now) > JOB_KEEP_S
        {
            continue;
        }
        let sequence = spec
            .as_ref()
            .and_then(|j| j["sequence"].as_str().map(String::from))
            .or_else(|| {
                status
                    .as_ref()
                    .and_then(|st| st["sequence"].as_str().map(String::from))
            })
            .unwrap_or_else(|| {
                id.split_once('-')
                    .map(|x| x.1)
                    .unwrap_or(id)
                    .replace('_', " ")
            });
        jobs.push(json!({
            "job": id,
            "sequence": sequence,
            "state": state,
            "error": status.as_ref().and_then(|st| st.get("error")).cloned(),
            "created_at": created,
            "started_at": status.as_ref().and_then(|st| st.get("started_at")).cloned(),
            "finished_at": finished,
        }));
        if jobs.len() >= 50 {
            break;
        }
    }
    let running = jobs.iter().any(|j| j["state"] == "running");
    let alive = last_seen.is_some_and(|t| now - t < WORKER_STALE_S) || running;
    json!({
        "worker": {"alive": alive, "last_seen": last_seen, "job": heartbeat.as_ref().and_then(|h| h.get("job")).cloned()},
        "jobs": jobs,
    })
}

/// Cancel a queued job, or clear a finished one from the list. A running
/// job cannot be stopped here.
async fn remove_job(State(s): State<AppState>, Path(job): Path<String>) -> R<Json<Value>> {
    if !crate::project::valid_name(&job) {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid job".into()));
    }
    let q = s.project.root.join("analysis").join("queue");
    let spec = q.join(format!("{job}.json"));
    let status = q.join(format!("{job}.status"));
    let state = std::fs::read_to_string(&status)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v["state"].as_str().map(String::from));
    match (spec.exists(), state.as_deref()) {
        (_, Some("running")) => Err(ApiError(
            StatusCode::CONFLICT,
            "this job is running and will finish on its own".into(),
        )),
        (false, None) => Err(ApiError(StatusCode::NOT_FOUND, "unknown job".into())),
        _ => {
            let _ = std::fs::remove_file(&spec);
            let _ = std::fs::remove_file(&status);
            Ok(Json(json!({"removed": job})))
        }
    }
}

// ---------------------------------------------------------------------------
// Ecosystems, catalog and device setup
// ---------------------------------------------------------------------------

/// Catalog with each ecosystem's connection state (secrets masked).
async fn catalog(State(s): State<AppState>) -> R<Json<Value>> {
    let cat = s.project.catalog()?;
    let conns = s.project.connections()?;
    let ecos: Vec<Value> = cat
        .ecosystems
        .iter()
        .map(|e| {
            let c = conns
                .get(&e.id)
                .cloned()
                .map(|m| crate::ecosystems::mask(&cat, &e.id, m));
            let mut v = serde_json::to_value(e).unwrap_or_default();
            v["connected"] = json!(c.is_some());
            v["connection"] = json!(c);
            v["models"] = json!(cat.models_for(&e.id).len());
            v
        })
        .collect();
    Ok(Json(json!({"ecosystems": ecos, "models": cat.models})))
}

// ---------------------------------------------------------------------------
// Scene and theme library
// ---------------------------------------------------------------------------

async fn list_themes(State(s): State<AppState>) -> Json<Value> {
    let lib = crate::themes::library(&s.project);
    Json(json!({
        "themes": lib.themes.iter().map(crate::themes::theme_json).collect::<Vec<_>>(),
        "roles": marquee_model::theme::ROLES,
        "problems": lib.problems,
    }))
}

async fn get_theme(State(s): State<AppState>, Path(id): Path<String>) -> R<Json<Value>> {
    let lib = crate::themes::library(&s.project);
    lib.theme(&id)
        .map(|t| Json(crate::themes::theme_json(t)))
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, format!("unknown theme {id}")))
}

#[derive(Deserialize)]
struct RecommendQuery {
    title: String,
}

/// Scenes suggested for a song title. Suggestions only.
async fn recommend_scene(
    State(s): State<AppState>,
    Query(q): Query<RecommendQuery>,
) -> Json<Value> {
    Json(crate::themes::recommend_json(
        &crate::themes::library(&s.project),
        &q.title,
    ))
}

#[derive(Deserialize)]
struct ApplySceneBody {
    sequence: Sequence,
    #[serde(flatten)]
    req: crate::themes::ApplyReq,
}

/// Apply a scene to the sequence in the request body and return the result
/// with a summary. Nothing is saved: the editor shows the change, and the
/// person saves it like any other edit.
async fn apply_scene(State(s): State<AppState>, Json(b): Json<ApplySceneBody>) -> R<Json<Value>> {
    let mut seq = b.sequence;
    let summary = crate::themes::apply(
        &s.project,
        &mut seq,
        &b.req,
        marquee_render::scene::Origin::Editor,
    )?;
    Ok(Json(json!({"sequence": seq, "summary": summary})))
}

/// Save a user-defined model to `<project>/catalog/models/custom.json`.
async fn add_custom_model(
    State(s): State<AppState>,
    Json(m): Json<marquee_model::catalog::ModelSpec>,
) -> R<Json<Value>> {
    let dir = s.project.root.join("catalog").join("models");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("custom.json");
    let mut list: Vec<marquee_model::catalog::ModelSpec> = if path.exists() {
        serde_json::from_str(&std::fs::read_to_string(&path)?)?
    } else {
        vec![]
    };
    list.retain(|x| x.id != m.id);
    list.push(m);
    crate::project::atomic_write(&path, serde_json::to_string_pretty(&list)?.as_bytes())?;
    let problems = s.project.catalog()?.check();
    if !problems.is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, problems.join("; ")));
    }
    Ok(Json(json!({"saved": true})))
}

async fn eco_connect(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(params): Json<serde_json::Map<String, Value>>,
) -> R<Json<Value>> {
    let (p, pl) = (s.project.clone(), s.plugins.clone());
    let stored =
        tokio::task::spawn_blocking(move || crate::ecosystems::connect(&p, &pl, &id, params))
            .await??;
    Ok(Json(json!({"connected": true, "connection": stored})))
}

async fn eco_disconnect(State(s): State<AppState>, Path(id): Path<String>) -> R<Json<Value>> {
    let mut c = s.project.connections()?;
    let removed = c.remove(&id).is_some();
    s.project.save_connections(&c)?;
    Ok(Json(json!({"removed": removed})))
}

async fn eco_discover(State(s): State<AppState>, Path(id): Path<String>) -> R<Json<Value>> {
    let (p, pl) = (s.project.clone(), s.plugins.clone());
    let found =
        tokio::task::spawn_blocking(move || crate::ecosystems::discover(&p, &pl, &id)).await??;
    Ok(Json(json!({"candidates": found})))
}

/// Add a device from the catalog and place it in the layout.
async fn add_device(
    State(s): State<AppState>,
    Json(req): Json<marquee_model::DeviceRequest>,
) -> R<Json<Value>> {
    let (device, fixture) = s.project.catalog()?.instantiate(&req)?;
    let mut devices = s.project.devices()?;
    let mut layout = s.project.layout()?;
    if devices.iter().any(|d| d.id == device.id)
        || layout.fixtures.iter().any(|f| f.id == fixture.id)
        || layout.groups.iter().any(|g| g.id == fixture.id)
    {
        return Err(ApiError(
            StatusCode::CONFLICT,
            format!("{} is already used; pick another id", device.id),
        ));
    }
    devices.push(device.clone());
    layout.fixtures.push(fixture);
    s.project.save_devices(&devices)?;
    s.project.save_layout(&layout)?;
    Ok(Json(json!({"device": device})))
}

#[derive(Deserialize)]
struct DevicePatch {
    name: Option<String>,
    address: Option<String>,
    enabled: Option<bool>,
    /// Switch driver mode; tier and rate come from the catalog model.
    mode: Option<String>,
}

async fn update_device(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(p): Json<DevicePatch>,
) -> R<Json<Value>> {
    let cat = s.project.catalog()?;
    let mut devices = s.project.devices()?;
    let d = devices
        .iter_mut()
        .find(|d| d.id == id)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "no such device".into()))?;
    if let Some(n) = p.name {
        d.name = n;
    }
    if let Some(a) = p.address {
        d.address = a;
    }
    if let Some(e) = p.enabled {
        d.enabled = e;
    }
    if let Some(mode) = p.mode {
        let model = d
            .config
            .get("catalog_model")
            .and_then(|v| v.as_str())
            .and_then(|m| cat.model(m))
            .ok_or_else(|| {
                ApiError(
                    StatusCode::BAD_REQUEST,
                    "device isn't from the catalog".into(),
                )
            })?;
        let spec = model.mode(Some(&mode)).ok_or_else(|| {
            ApiError(
                StatusCode::BAD_REQUEST,
                format!("{} has no mode {mode}", model.name),
            )
        })?;
        let eco = cat
            .ecosystem(&model.ecosystem)
            .ok_or_else(|| ApiError(StatusCode::BAD_REQUEST, "unknown ecosystem".into()))?;
        d.driver = marquee_model::catalog::driver_for(eco, &mode);
        d.tier = spec.tier;
        // Keep a measured latency; reset the rate to the mode's.
        d.timing.max_rate_hz = spec
            .max_rate_hz
            .unwrap_or_else(|| spec.tier.default_rate_hz());
        if let Some(cfg) = d.config.as_object_mut() {
            cfg.insert("mode".into(), mode.into());
        }
    }
    let out = d.clone();
    s.project.save_devices(&devices)?;
    Ok(Json(json!({"device": out})))
}

/// Remove a device and every fixture mapping that pointed at it.
async fn remove_device(State(s): State<AppState>, Path(id): Path<String>) -> R<Json<Value>> {
    let mut devices = s.project.devices()?;
    let before = devices.len();
    devices.retain(|d| d.id != id);
    if devices.len() == before {
        return Err(ApiError(StatusCode::NOT_FOUND, "no such device".into()));
    }
    let mut layout = s.project.layout()?;
    for f in layout.fixtures.iter_mut() {
        f.map.retain(|m| m.device != id);
    }
    let gone: Vec<String> = layout
        .fixtures
        .iter()
        .filter(|f| f.map.is_empty())
        .map(|f| f.id.clone())
        .collect();
    layout.fixtures.retain(|f| !f.map.is_empty());
    for g in layout.groups.iter_mut() {
        g.members.retain(|m| !gone.contains(m));
    }
    s.project.save_devices(&devices)?;
    s.project.save_layout(&layout)?;
    Ok(Json(json!({"removed": id, "fixtures_removed": gone})))
}

#[derive(Deserialize)]
struct ProbeReq {
    /// Mode to try; defaults to the device's current mode.
    mode: Option<String>,
}

/// Send a recognisable test pattern (red, green, blue thirds) in a given mode
/// so the person can confirm whether, e.g., Govee per-segment streaming works.
async fn probe_device(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(r): Json<ProbeReq>,
) -> R<Json<Value>> {
    let mut devices = s.project.devices_with_connections()?;
    let d = devices
        .iter_mut()
        .find(|d| d.id == id)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "no such device".into()))?;
    if let (Some(m), Some(cfg)) = (r.mode.clone(), d.config.as_object_mut()) {
        cfg.insert("mode".into(), m.into());
    }
    let n = d.cells().max(1) as usize;
    let cells: Vec<Rgb> = (0..n)
        .map(|i| {
            [
                Rgb::new(255, 0, 0),
                Rgb::new(0, 255, 0),
                Rgb::new(0, 0, 255),
            ][(i * 3 / n).min(2)]
        })
        .collect();
    let d = d.clone();
    let t = direct(&s, vec![d.clone()], &d.id, OutputCommand::Frame { cells }).await?;
    Ok(Json(
        json!({"sent_at_ms": t, "expect": if n >= 3 { "Red, green and blue sections, in that order" } else { "The light turns on" }}),
    ))
}

/// Fill `"discover"` address placeholders from discovery.
async fn eco_resolve(State(s): State<AppState>, Path(id): Path<String>) -> R<Json<Value>> {
    let (p, pl) = (s.project.clone(), s.plugins.clone());
    let assigned = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
        let found = crate::ecosystems::discover(&p, &pl, &id)?;
        crate::setup::resolve(&p, &id, &found)
    })
    .await??;
    Ok(Json(json!({"assigned": assigned})))
}

async fn setup_apply(
    State(s): State<AppState>,
    Json(plan): Json<crate::setup::Plan>,
) -> R<Json<Value>> {
    Ok(Json(serde_json::to_value(crate::setup::apply(
        &s.project, &plan,
    )?)?))
}

#[derive(Deserialize)]
struct AudioQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    limit: Option<usize>,
    /// Rescan the library instead of using the 10-minute cached listing.
    #[serde(default)]
    refresh: bool,
}

/// Search the music library (`<project>/audio`, subfolders included).
async fn audio_search(State(s): State<AppState>, Query(q): Query<AudioQuery>) -> R<Json<Value>> {
    let root = s.project.root.clone();
    let limit = q.limit.unwrap_or(50).clamp(1, 500);
    let (hits, total, library) = tokio::task::spawn_blocking(move || {
        let idx = crate::library::index(&root, q.refresh);
        let (hits, total) = crate::library::search(&idx, &q.q, limit);
        (hits, total, idx.len())
    })
    .await?;
    let songs: Vec<Value> = hits
        .into_iter()
        .map(|h| json!({"path": h.path, "size": h.size, "suggested_name": crate::library::suggest_sequence_name(&h.path)}))
        .collect();
    Ok(Json(
        json!({"songs": songs, "total": total, "library_size": library}),
    ))
}
