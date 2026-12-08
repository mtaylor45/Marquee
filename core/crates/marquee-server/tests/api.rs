use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use marquee_server::{api, demo, dry_run_factory, engine::Engine, project::Project};

fn setup(token: Option<&str>) -> (axum::Router, Project, tempdir::Dir) {
    let dir = tempdir::Dir::new();
    let p = Project::open(&dir.0).unwrap();
    demo::write(&p).unwrap();
    let engine = Engine::start(dry_run_factory());
    let state = api::AppState {
        plugins: marquee_server::plugins::PluginManager::new(p.clone()),
        show: marquee_server::showmode::ShowMode::new(
            p.clone(),
            engine.clone(),
            None,
            String::new(),
            0,
        ),
        project: p.clone(),
        engine,
        token: token.map(String::from),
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
    assert_eq!(kind("roof"), "frames");
    assert_eq!(kind("sconce-porch-l"), "frames");
    assert_eq!(kind("strings-left"), "cues");
    assert_eq!(kind("outlet-1"), "cues");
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
    // T1 devices: roof (20 segments) + path lights (15) → 35 × RGB.
    assert_eq!(f.channels, 105);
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
    assert!(v["engine"]["live"]["roof"].is_array());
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
        Some(json!({"device": "sconce-porch-l", "samples_ms": [52, 48, 50, 51, 49, 120]})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b));
    let d = p
        .devices()
        .unwrap()
        .into_iter()
        .find(|d| d.id == "sconce-porch-l")
        .unwrap();
    assert_eq!(d.timing.transport_latency_ms, 51.0);
    assert!(d.timing.measured_at.is_some());
}

#[tokio::test]
async fn catalog_lists_ecosystems_and_planned_ones() {
    let (app, _, _d) = setup(None);
    let v = js(&call(&app, "GET", "/api/catalog", None).await.1);
    let ecos = v["ecosystems"].as_array().unwrap();
    let get = |id: &str| ecos.iter().find(|e| e["id"] == id).unwrap().clone();
    assert_eq!(get("govee")["status"], "available");
    assert_eq!(get("matter")["status"], "planned");
    assert!(v["models"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["id"] == "govee-h706c"));
    // Planned ecosystems refuse to connect.
    let (s, _) = call(
        &app,
        "POST",
        "/api/ecosystems/google-home/connect",
        Some(json!({})),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn add_patch_probe_and_remove_a_device() {
    let (app, p, _d) = setup(None);
    let req = json!({"id": "garage", "name": "Garage strip", "model": "govee-generic-strip", "address": "127.0.0.1:9", "cells": 6,
        "placement": {"geometry": "line", "from": {"x": 0, "y": 3}, "to": {"x": 5, "y": 3}}});
    let (s, b) = call(&app, "POST", "/api/devices/add", Some(req.clone())).await;
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b));
    assert_eq!(
        call(&app, "POST", "/api/devices/add", Some(req)).await.0,
        StatusCode::CONFLICT
    );
    assert!(p.layout().unwrap().fixture("garage").is_some());

    let v = js(&call(
        &app,
        "PATCH",
        "/api/devices/garage",
        Some(json!({"mode": "ptreal"})),
    )
    .await
    .1);
    assert_eq!(v["device"]["tier"], "T2");
    assert_eq!(v["device"]["config"]["mode"], "ptreal");
    assert_eq!(
        call(
            &app,
            "PATCH",
            "/api/devices/garage",
            Some(json!({"mode": "laser"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );

    let (s, b) = call(
        &app,
        "POST",
        "/api/devices/garage/probe",
        Some(json!({"mode": "razer"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b));
    assert!(js(&b)["expect"].as_str().unwrap().contains("Red"));

    assert_eq!(
        call(&app, "DELETE", "/api/devices/garage", None).await.0,
        StatusCode::OK
    );
    assert!(p.layout().unwrap().fixture("garage").is_none());
    assert!(!p.devices().unwrap().iter().any(|d| d.id == "garage"));
}

#[tokio::test]
async fn lumitunes_connection_is_injected_not_stored() {
    let (app, p, _d) = setup(None);
    // A stand-in lumitunes server.
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            l,
            axum::Router::new().route(
                "/api/state",
                axum::routing::get(|| async { axum::Json(json!({"light": {"on": false}})) }),
            ),
        )
        .await
        .unwrap();
    });
    let (s, b) = call(
        &app,
        "POST",
        "/api/ecosystems/lumitunes/connect",
        Some(json!({"url": format!("http://{addr}"), "token": "t0k"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b));
    assert_eq!(js(&b)["connection"]["token"], "********");
    let raw = std::fs::read_to_string(p.root.join("devices.json")).unwrap();
    assert!(!raw.contains("t0k"), "secrets stay out of devices.json");
    let merged = p.devices_with_connections().unwrap();
    let outlet = merged.iter().find(|d| d.id == "outlet-2").unwrap();
    assert_eq!(outlet.config["token"], "t0k");
    assert_eq!(outlet.config["url"], format!("http://{addr}"));
    let v = js(
        &call(&app, "GET", "/api/ecosystems/lumitunes/discover", None)
            .await
            .1,
    );
    let c = v["candidates"].as_array().unwrap();
    assert_eq!(c.len(), 8);
}

#[tokio::test]
async fn audio_search_finds_songs_in_subfolders() {
    let (app, p, _d) = setup(None);
    let dir = p.root.join("audio/Bing Crosby/White Christmas (1947)");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("01 White Christmas.flac"), b"x").unwrap();
    std::fs::write(dir.join("folder.jpg"), b"x").unwrap();
    std::fs::write(p.root.join("audio/Carol of the Bells.mp3"), b"x").unwrap();

    let v = js(&call(
        &app,
        "GET",
        "/api/audio?q=white%20crosby&refresh=true",
        None,
    )
    .await
    .1);
    assert_eq!(v["total"], 1);
    assert_eq!(
        v["songs"][0]["path"],
        "Bing Crosby/White Christmas (1947)/01 White Christmas.flac"
    );
    assert_eq!(v["songs"][0]["suggested_name"], "White Christmas");
    assert_eq!(v["library_size"], 2, "non-audio files are skipped");

    // Analysis jobs accept library paths, but not ones escaping the folder.
    let ok = json!({"audio": "Bing Crosby/White Christmas (1947)/01 White Christmas.flac", "sequence": "White Christmas"});
    assert_eq!(
        call(&app, "POST", "/api/analyze", Some(ok)).await.0,
        StatusCode::OK
    );
    let bad = json!({"audio": "../settings.json", "sequence": "x"});
    assert_eq!(
        call(&app, "POST", "/api/analyze", Some(bad)).await.0,
        StatusCode::NOT_FOUND
    );
}
