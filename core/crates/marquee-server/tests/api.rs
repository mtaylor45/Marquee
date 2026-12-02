use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use marquee_server::{api, demo, dry_run_factory, engine::Engine, ma, project::Project};

fn setup(token: Option<&str>) -> (axum::Router, Project, tempdir::Dir) {
    let dir = tempdir::Dir::new();
    let p = Project::open(&dir.0).unwrap();
    demo::write(&p).unwrap();
    let state = api::AppState {
        project: p.clone(),
        engine: Engine::start(dry_run_factory()),
        token: token.map(String::from),
        now_playing: Arc::new(Mutex::new(ma::NowPlaying::default())),
    };
    (api::router(state), p, dir)
}

mod tempdir {
    pub struct Dir(pub std::path::PathBuf);
    impl Dir {
        pub fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "marquee-test-{}-{}",
                std::process::id(),
                rand()
            ));
            std::fs::create_dir_all(&p).unwrap();
            Dir(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn rand() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    }
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Vec<u8>) {
    let mut req = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(b) => {
            req = req.header("content-type", "application/json");
            Body::from(b.to_string())
        }
        None => Body::empty(),
    };
    let res = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = res.status();
    (
        status,
        res.into_body().collect().await.unwrap().to_bytes().to_vec(),
    )
}

fn js(b: &[u8]) -> Value {
    serde_json::from_slice(b).unwrap()
}

#[tokio::test]
async fn auth_is_enforced() {
    let (app, _, _d) = setup(Some("s3cret"));
    assert_eq!(
        call(&app, "GET", "/api/health", None).await.0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, "GET", "/api/devices", None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&app, "GET", "/api/devices?token=s3cret", None).await.0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn preview_shows_degradation_per_tier() {
    let (app, _, _d) = setup(None);
    let (s, b) = call(&app, "GET", "/api/sequences/demo/preview", None).await;
    assert_eq!(s, StatusCode::OK);
    let v = js(&b);
    let kind = |id: &str| {
        v["lanes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["device"] == id)
            .unwrap()["kind"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(kind("tree-px"), "frames");
    assert_eq!(kind("porch"), "cues");
    assert_eq!(kind("litetunes"), "cues");
}

#[tokio::test]
async fn fseq_export_parses() {
    let (app, _, _d) = setup(None);
    let (s, b) = call(
        &app,
        "GET",
        "/api/sequences/demo/export/fseq?compression=zstd",
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let f = marquee_fseq::Fseq::from_bytes(&b).unwrap();
    assert_eq!(f.frames, 1280);
    assert!(f.channels >= 300);
}

#[tokio::test]
async fn play_and_stop_dry_run() {
    let (app, _, _d) = setup(None);
    assert_eq!(
        call(&app, "POST", "/api/play", Some(json!({"sequence": "demo"})))
            .await
            .0,
        StatusCode::OK
    );
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    let v = js(&call(&app, "GET", "/api/status", None).await.1);
    assert_eq!(v["engine"]["state"], "playing");
    assert!(v["engine"]["sent"].as_u64().unwrap() > 0);
    assert!(v["engine"]["live"]["tree-px"].is_array());
    call(&app, "POST", "/api/stop", Some(json!({}))).await;
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    assert_eq!(
        js(&call(&app, "GET", "/api/status", None).await.1)["engine"]["state"],
        "idle"
    );
}

#[tokio::test]
async fn editing_a_generated_effect_locks_it() {
    let (app, p, _d) = setup(None);
    let mut seq = p.sequence("demo").unwrap();
    seq.layers[0].effects[0].end_ms = 7000;
    let (s, _) = call(
        &app,
        "PUT",
        "/api/sequences/demo",
        Some(serde_json::to_value(&seq).unwrap()),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let after = p.sequence("demo").unwrap();
    assert!(after.layers[0].effects[0].locked);
    assert!(!after.layers[0].effects[1].locked);
}

#[tokio::test]
async fn mcp_tools_roundtrip() {
    let (app, p, _d) = setup(None);
    let v = js(&call(
        &app,
        "POST",
        "/mcp",
        Some(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})),
    )
    .await
    .1);
    let names: Vec<_> = v["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    assert!(names.contains(&"add_effects".to_string()));

    let add = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "add_effects", "arguments": {"sequence": "demo", "effects": [{"type": "strobe", "target": "roof", "start_ms": 1000, "end_ms": 2000, "palette": {"colors": [{"r": 255, "g": 255, "b": 255}]}}]}}});
    let v = js(&call(&app, "POST", "/mcp", Some(add)).await.1);
    assert!(v["result"].get("isError").is_none(), "{v}");
    assert!(p
        .sequence("demo")
        .unwrap()
        .effects()
        .any(|e| e.generated_by.as_deref() == Some("mcp")));

    let stats = json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "get_frame_stats", "arguments": {"sequence": "demo", "window_ms": 8000}}});
    let v = js(&call(&app, "POST", "/mcp", Some(stats)).await.1);
    let inner: Value =
        serde_json::from_str(v["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(inner.as_array().unwrap().len(), 4);
}

#[tokio::test]
async fn calibration_result_updates_profile() {
    let (app, p, _d) = setup(None);
    let (s, b) = call(
        &app,
        "POST",
        "/api/calibrate/result",
        Some(json!({"device": "sconce-l", "samples_ms": [52, 48, 50, 51, 49, 120]})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b));
    let d = p
        .devices()
        .unwrap()
        .into_iter()
        .find(|d| d.id == "sconce-l")
        .unwrap();
    assert_eq!(d.timing.transport_latency_ms, 51.0);
    assert!(d.timing.measured_at.is_some());
}
