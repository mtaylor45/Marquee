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
        scheduler: marquee_server::showrunner::Scheduler::new(),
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

#[tokio::test]
async fn theme_library_is_served_and_protected() {
    let (app, _p, _d) = setup(Some("secret"));
    assert_eq!(
        call(&app, "GET", "/api/themes", None).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (app, _p, _d) = setup(None);
    let (st, b) = call(&app, "GET", "/api/themes", None).await;
    assert_eq!(st, StatusCode::OK);
    let v = js(&b);
    let t = &v["themes"][0];
    assert_eq!(t["id"], "christmas-at-hogwarts");
    assert_eq!(t["name"], "Christmas at Hogwarts");
    assert_eq!(t["source"], "builtin");
    assert_eq!(t["scenes"].as_array().unwrap().len(), 12);
    assert_eq!(t["scenes"][0]["key"], "christmas-at-hogwarts:great-hall");
    assert_eq!(
        t["scenes"][0]["palette"][0],
        json!({"id": "cranberry", "name": "Cranberry", "hex": "#821821", "rgb": {"r": 130, "g": 24, "b": 33}})
    );
    assert_eq!(v["problems"], json!([]));

    let (st, b) = call(&app, "GET", "/api/themes/christmas-at-hogwarts", None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(js(&b)["scenes"][11]["name"], "Hufflepuff");
    assert_eq!(
        call(&app, "GET", "/api/themes/nope", None).await.0,
        StatusCode::NOT_FOUND
    );

    let (_, b) = call(
        &app,
        "GET",
        "/api/themes/recommend?title=05%20Hedwig%27s%20Theme.mp3",
        None,
    )
    .await;
    assert_eq!(js(&b)[0]["key"], "christmas-at-hogwarts:hedwigs-flight");
}

#[tokio::test]
async fn project_themes_extend_the_library_and_bad_files_are_reported() {
    let (app, p, _d) = setup(None);
    let dir = p.root.join("catalog").join("themes");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("broken.json"), "{").unwrap();
    let mut mine: Value = serde_json::from_str(include_str!(
        "../../../../catalog/themes/christmas-at-hogwarts.json"
    ))
    .unwrap();
    mine["id"] = json!("our-street");
    mine["name"] = json!("Our street");
    mine["scenes"][0]["looks"]["calm"]["type"] = json!("strobe");
    std::fs::write(dir.join("bad.json"), mine.to_string()).unwrap();
    mine["scenes"][0]["looks"]["calm"]["type"] = json!("color_wash");
    std::fs::write(dir.join("ok.json"), mine.to_string()).unwrap();
    let v = js(&call(&app, "GET", "/api/themes", None).await.1);
    let ids: Vec<_> = v["themes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ids, vec!["christmas-at-hogwarts", "our-street"]);
    let problems = v["problems"].to_string();
    assert!(
        problems.contains("broken.json") && problems.contains("strobe flashes"),
        "{problems}"
    );
}

#[tokio::test]
async fn applying_a_scene_returns_an_unsaved_sequence() {
    let (app, p, _d) = setup(None);
    let seq = serde_json::to_value(p.sequence("demo").unwrap()).unwrap();
    let body = json!({"sequence": seq, "scene": "christmas-at-hogwarts:yule-ball", "mode": "full", "scope": {"kind": "sequence"}});
    let (st, b) = call(&app, "POST", "/api/themes/apply", Some(body)).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&b));
    let v = js(&b);
    assert!(v["summary"]["added"].as_u64().unwrap() > 0);
    let out: marquee_model::Sequence = serde_json::from_value(v["sequence"].clone()).unwrap();
    out.validate().unwrap();
    assert!(out
        .effects()
        .any(|e| e.scene.as_ref().is_some_and(|s| s.scene == "yule-ball")));
    assert_eq!(
        serde_json::to_value(p.sequence("demo").unwrap()).unwrap(),
        seq,
        "nothing saved"
    );

    let bad = json!({"sequence": seq, "scene": "christmas-at-hogwarts:nope", "mode": "palette", "scope": {"kind": "sequence"}});
    assert_eq!(
        call(&app, "POST", "/api/themes/apply", Some(bad)).await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn generating_with_a_scene_queues_its_exact_palette() {
    let (app, p, _d) = setup(None);
    std::fs::create_dir_all(p.root.join("audio")).unwrap();
    std::fs::write(p.root.join("audio/song.wav"), b"RIFF").unwrap();
    let job = |b: &[u8]| -> Value {
        let id = js(b)["job"].as_str().unwrap().to_string();
        serde_json::from_str(
            &std::fs::read_to_string(p.root.join(format!("analysis/queue/{id}.json"))).unwrap(),
        )
        .unwrap()
    };
    // Palette only: just the palette (+ provenance) for the existing auto-sequencer.
    let (st, b) = call(&app, "POST", "/api/analyze", Some(json!({"audio": "song.wav", "sequence": "Waltz", "scene": "christmas-at-hogwarts:yule-ball"}))).await;
    assert_eq!(st, StatusCode::OK);
    let j = job(&b);
    assert_eq!(
        j["palette"],
        json!(["#25265C", "#53478F", "#9E88C8", "#B9D4E8", "#F6F0FF"])
    );
    assert_eq!(j["scene"]["scene"], "yule-ball");
    assert!(j.get("style").is_none());
    // Full scene: resolved looks for the worker.
    let (_, b) = call(&app, "POST", "/api/analyze", Some(json!({"audio": "song.wav", "sequence": "Waltz", "scene": "christmas-at-hogwarts:yule-ball", "scene_mode": "full"}))).await;
    let j = job(&b);
    assert!(j["style"]["looks"]["default"]["chorus"]["rich"]["base"]["type"].is_string());
    // Automatic palette: unchanged request shape.
    let (_, b) = call(
        &app,
        "POST",
        "/api/analyze",
        Some(json!({"audio": "song.wav", "sequence": "Auto"})),
    )
    .await;
    let j = job(&b);
    assert!(j.get("palette").is_none() && j.get("scene").is_none());
    // Both a palette and a scene is ambiguous.
    let (st, _) = call(&app, "POST", "/api/analyze", Some(json!({"audio": "song.wav", "sequence": "X", "scene": "christmas-at-hogwarts:yule-ball", "palette": ["#ffffff"]}))).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn layout_roles_are_validated() {
    let (app, p, _d) = setup(None);
    let mut l = serde_json::to_value(p.layout().unwrap()).unwrap();
    l["roles"] =
        json!({"roofline": ["roof"], "entrance_lantern": ["sconces"], "pathway": ["path"]});
    assert_eq!(
        call(&app, "PUT", "/api/layout", Some(l.clone())).await.0,
        StatusCode::OK
    );
    assert_eq!(
        p.layout().unwrap().fixture_roles()["sconce-side"],
        "entrance_lantern"
    );
    l["roles"] = json!({"garage": ["roof"]});
    assert_eq!(
        call(&app, "PUT", "/api/layout", Some(l.clone())).await.0,
        StatusCode::BAD_REQUEST
    );
    l["roles"] = json!({"roofline": ["roof"], "pathway": ["house"]});
    assert_eq!(
        call(&app, "PUT", "/api/layout", Some(l)).await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn mcp_scene_tools() {
    let (app, p, _d) = setup(None);
    let tool = |id: u32, name: &str, args: Value| json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": args}});
    let text = |v: &Value| -> Value {
        serde_json::from_str(v["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap_or(Value::Null)
    };

    let v = js(&call(
        &app,
        "POST",
        "/mcp",
        Some(tool(1, "list_themes", json!({}))),
    )
    .await
    .1);
    assert_eq!(
        text(&v)["themes"][0]["scenes"].as_array().unwrap().len(),
        12
    );
    let v = js(&call(
        &app,
        "POST",
        "/mcp",
        Some(tool(
            2,
            "get_scene",
            json!({"scene": "christmas-at-hogwarts:spellbound"}),
        )),
    )
    .await
    .1);
    assert_eq!(text(&v)["scene"]["palette"][2]["hex"], "#30B9C4");

    // Lock one effect as a person would, then let MCP apply a full scene.
    let mut seq = p.sequence("demo").unwrap();
    let locked = {
        let e = seq.layers[0].effects.first_mut().unwrap();
        e.locked = true;
        e.clone()
    };
    p.save_sequence("demo", &seq).unwrap();
    let v = js(&call(&app, "POST", "/mcp", Some(tool(3, "apply_scene", json!({"sequence": "demo", "scene": "christmas-at-hogwarts:great-hall", "mode": "full", "replace_locked": true})))).await.1);
    assert!(v["result"].get("isError").is_none(), "{v}");
    assert!(text(&v)["added"].as_u64().unwrap() > 0);
    let after = p.sequence("demo").unwrap();
    assert_eq!(
        after.effects().find(|e| e.id == locked.id),
        Some(&locked),
        "locked effect untouched"
    );
    assert!(after
        .effects()
        .any(|e| e.generated_by.as_deref() == Some("mcp") && e.scene.is_some()));
    // MCP cannot recolour a locked effect.
    let v = js(&call(&app, "POST", "/mcp", Some(tool(4, "apply_scene", json!({"sequence": "demo", "scene": "christmas-at-hogwarts:great-hall", "mode": "palette", "scope": {"kind": "effect", "effect": locked.id}})))).await.1);
    assert_eq!(v["result"]["isError"], true);
}

#[tokio::test]
async fn generation_jobs_are_listed_cancelled_and_cleared() {
    let (app, p, _d) = setup(None);
    std::fs::create_dir_all(p.root.join("audio")).unwrap();
    std::fs::write(p.root.join("audio/song.wav"), b"RIFF").unwrap();
    let q = p.root.join("analysis/queue");
    // No worker yet.
    let (st, b) = call(&app, "GET", "/api/analyze", None).await;
    assert_eq!(st, StatusCode::OK);
    let v = js(&b);
    assert_eq!(v["worker"]["alive"], false);
    assert_eq!(v["jobs"], json!([]));

    let (_, b) = call(
        &app,
        "POST",
        "/api/analyze",
        Some(json!({"audio": "song.wav", "sequence": "First"})),
    )
    .await;
    let first = js(&b)["job"].as_str().unwrap().to_string();
    std::thread::sleep(std::time::Duration::from_millis(5));
    let (_, b) = call(
        &app,
        "POST",
        "/api/analyze",
        Some(json!({"audio": "song.wav", "sequence": "Second"})),
    )
    .await;
    let second = js(&b)["job"].as_str().unwrap().to_string();

    // A live worker picks up the first one.
    let now = chrono::Utc::now().timestamp_millis() as f64 / 1000.0;
    std::fs::write(
        q.join("worker.alive"),
        json!({"at": now, "pid": 1, "job": first}).to_string(),
    )
    .unwrap();
    std::fs::write(
        q.join(format!("{first}.status")),
        json!({"state": "running", "sequence": "First", "started_at": now}).to_string(),
    )
    .unwrap();
    let v = js(&call(&app, "GET", "/api/analyze", None).await.1);
    assert_eq!(v["worker"]["alive"], true);
    let jobs = v["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 2);
    assert_eq!(jobs[0]["sequence"], "Second", "newest first");
    assert_eq!(jobs[0]["state"], "queued");
    assert_eq!(jobs[1]["state"], "running");

    // Running jobs can't be removed; queued ones can be cancelled.
    let (st, _) = call(&app, "DELETE", &format!("/api/analyze/{first}"), None).await;
    assert_eq!(st, StatusCode::CONFLICT);
    let (st, _) = call(&app, "DELETE", &format!("/api/analyze/{second}"), None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(!q.join(format!("{second}.json")).exists());

    // Finished: the worker removed the spec; the result can be cleared.
    std::fs::remove_file(q.join(format!("{first}.json"))).unwrap();
    std::fs::write(
        q.join(format!("{first}.status")),
        json!({"state": "error", "error": "boom", "sequence": "First", "finished_at": now})
            .to_string(),
    )
    .unwrap();
    let v = js(&call(&app, "GET", "/api/analyze", None).await.1);
    assert_eq!(v["jobs"][0]["state"], "error");
    assert_eq!(v["jobs"][0]["error"], "boom");
    let (st, _) = call(&app, "DELETE", &format!("/api/analyze/{first}"), None).await;
    assert_eq!(st, StatusCode::OK);
    let v = js(&call(&app, "GET", "/api/analyze", None).await.1);
    assert_eq!(v["jobs"], json!([]));
    let (st, _) = call(&app, "DELETE", "/api/analyze/nope", None).await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // A stale heartbeat means the worker stopped.
    std::fs::write(
        q.join("worker.alive"),
        json!({"at": now - 120.0}).to_string(),
    )
    .unwrap();
    assert_eq!(
        js(&call(&app, "GET", "/api/analyze", None).await.1)["worker"]["alive"],
        false
    );
}

#[tokio::test]
async fn unsaved_sequences_can_be_previewed() {
    let (app, _, _d) = setup(None);
    let mut seq = js(&call(&app, "GET", "/api/sequences/demo", None).await.1);
    for l in seq["layers"].as_array_mut().unwrap() {
        l["effects"] = json!([]);
    }
    let (st, b) = call(&app, "POST", "/api/preview", Some(seq)).await;
    assert_eq!(st, StatusCode::OK);
    let v = js(&b);
    let roof = v["lanes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["device"] == "roof")
        .unwrap();
    // No effects: every frame is dark.
    for ev in roof["events"].as_array().unwrap() {
        for c in ev[1].as_array().unwrap() {
            assert_eq!(c, "#000000");
        }
    }
    // Nothing was saved.
    let saved = js(&call(&app, "GET", "/api/sequences/demo", None).await.1);
    assert!(!saved["layers"][0]["effects"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn sequences_can_be_created_renamed_duplicated_and_deleted() {
    let (app, p, _d) = setup(None);
    // Create a blank one.
    let (st, _) = call(
        &app,
        "POST",
        "/api/sequences",
        Some(json!({"name": "Blank", "duration_ms": 30000})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let seq = js(&call(&app, "GET", "/api/sequences/Blank", None).await.1);
    assert_eq!(seq["duration_ms"], 30000);
    assert_eq!(seq["layers"].as_array().unwrap().len(), 1);
    let (st, _) = call(
        &app,
        "POST",
        "/api/sequences",
        Some(json!({"name": "Blank"})),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    let (st, _) = call(
        &app,
        "POST",
        "/api/sequences",
        Some(json!({"name": "../x"})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Duplicate, then rename the demo: the playlist that uses it follows.
    let (st, _) = call(
        &app,
        "POST",
        "/api/sequences/demo/duplicate",
        Some(json!({"to": "Demo copy"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        js(&call(&app, "GET", "/api/sequences/Demo%20copy", None)
            .await
            .1)["name"],
        "Demo copy"
    );
    let (st, _) = call(
        &app,
        "POST",
        "/api/sequences/demo/duplicate",
        Some(json!({"to": "Blank"})),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    let uses = |name: &str| -> bool {
        p.playlists().unwrap().iter().any(|pl| {
            pl.items.iter().any(
                |i| matches!(i, marquee_model::PlaylistItem::Sequence { name: n } if n == name),
            )
        })
    };
    assert!(uses("demo"));
    let (st, b) = call(
        &app,
        "POST",
        "/api/sequences/demo/rename",
        Some(json!({"to": "Front yard"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(!js(&b)["playlists_updated"].as_array().unwrap().is_empty());
    assert!(uses("Front yard") && !uses("demo"));
    let (st, _) = call(&app, "GET", "/api/sequences/demo", None).await;
    assert_ne!(st, StatusCode::OK);

    // Delete: the playlist entry goes too.
    let (st, b) = call(&app, "DELETE", "/api/sequences/Front%20yard", None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(!js(&b)["removed_from_playlists"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(!uses("Front yard"));
    let names = js(&call(&app, "GET", "/api/sequences", None).await.1);
    assert_eq!(names, json!(["Blank", "Demo copy"]));
    let (st, _) = call(&app, "DELETE", "/api/sequences/Front%20yard", None).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_playing_sequence_cannot_be_deleted() {
    let (app, _, _d) = setup(None);
    call(&app, "POST", "/api/play", Some(json!({"sequence": "demo"}))).await;
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    let (st, _) = call(&app, "DELETE", "/api/sequences/demo", None).await;
    assert_eq!(st, StatusCode::CONFLICT);
    call(&app, "POST", "/api/stop", None).await;
}

fn scene_input(name: &str) -> Value {
    json!({
        "name": name,
        "mood": ["calm", " "],
        "description": "",
        "colors": [{"name": "Midnight", "hex": "#101040"}, {"name": "Frost", "hex": "#c0e0ff"}],
        "motion": 0.3,
        "brightness": {"default": 0.7, "pathway": 0.4},
        "roles": {"pathway": ["#C0E0FF"]},
        "looks": {"calm": {"type": "color_wash"}, "lift": {"type": "wave"}, "sparkle": {"type": "twinkle", "params": {"density": 0.1}, "colors": ["#c0e0ff"]}}
    })
}

#[tokio::test]
async fn user_scenes_can_be_created_edited_used_and_deleted() {
    let (app, p, _d) = setup(None);
    // Create: "My scenes" appears on first save.
    let (st, b) = call(
        &app,
        "POST",
        "/api/themes/my-scenes/scenes",
        Some(scene_input("Frosty Night")),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&b));
    assert_eq!(js(&b)["key"], "my-scenes:frosty-night");
    let (_, b) = call(
        &app,
        "POST",
        "/api/themes/my-scenes/scenes",
        Some(scene_input("Frosty Night")),
    )
    .await;
    assert_eq!(
        js(&b)["key"],
        "my-scenes:frosty-night-2",
        "names don't collide"
    );
    let t = js(&call(&app, "GET", "/api/themes/my-scenes", None).await.1);
    assert_eq!(t["source"], "project");
    let s = &t["scenes"][0];
    assert_eq!(s["palette"][1]["hex"], "#C0E0FF");
    assert_eq!(s["mood"], json!(["calm"]));
    assert_eq!(
        s["description"], "Frosty Night",
        "description defaults to the name"
    );
    assert_eq!(s["roles"]["pathway"][0]["name"], "Frost");

    // It can be applied like a built-in scene.
    let seq = js(&call(&app, "GET", "/api/sequences/demo", None).await.1);
    let (st, b) = call(&app, "POST", "/api/themes/apply", Some(json!({"sequence": seq, "scene": "my-scenes:frosty-night", "mode": "full", "scope": {"kind": "sequence"}}))).await;
    assert_eq!(st, StatusCode::OK);
    call(
        &app,
        "PUT",
        "/api/sequences/demo",
        Some(js(&b)["sequence"].clone()),
    )
    .await;
    let (_, b) = call(
        &app,
        "GET",
        "/api/themes/my-scenes/scenes/frosty-night/usage",
        None,
    )
    .await;
    assert_eq!(js(&b)["sequences"], json!(["demo"]));

    // Update: new colours, old ones pruned.
    let mut edited = scene_input("Frosty Night");
    edited["colors"] = json!([{"name": "Ice", "hex": "#E0F8FF"}]);
    edited["roles"] = json!({});
    edited["looks"]["sparkle"] = Value::Null;
    let (st, b) = call(
        &app,
        "PUT",
        "/api/themes/my-scenes/scenes/frosty-night",
        Some(edited),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&b));
    let t = js(&call(&app, "GET", "/api/themes/my-scenes", None).await.1);
    assert_eq!(t["scenes"][0]["palette"].as_array().unwrap().len(), 1);
    let file: Value = serde_json::from_str(
        &std::fs::read_to_string(p.root.join("catalog/themes/my-scenes.json")).unwrap(),
    )
    .unwrap();
    assert!(file["colors"].get("ice").is_some());
    assert!(file.get("source").is_none());

    // Invalid input is refused with a reason; nothing is written.
    let mut bad = scene_input("Strobe");
    bad["looks"]["lift"] = json!({"type": "strobe"});
    let (st, b) = call(&app, "POST", "/api/themes/my-scenes/scenes", Some(bad)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(String::from_utf8_lossy(&b).contains("flash"));
    let mut bad = scene_input("Bad hex");
    bad["colors"] = json!([{"name": "x", "hex": "red"}]);
    let (st, _) = call(&app, "POST", "/api/themes/my-scenes/scenes", Some(bad)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Built-in scenes are read-only.
    let (st, _) = call(
        &app,
        "PUT",
        "/api/themes/christmas-at-hogwarts/scenes/great-hall",
        Some(scene_input("x")),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st, _) = call(
        &app,
        "DELETE",
        "/api/themes/christmas-at-hogwarts/scenes/great-hall",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st, _) = call(&app, "DELETE", "/api/themes/christmas-at-hogwarts", None).await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Delete one scene, then the last one removes the collection.
    let (st, b) = call(
        &app,
        "DELETE",
        "/api/themes/my-scenes/scenes/frosty-night",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(js(&b)["collection_removed"], false);
    let (_, b) = call(
        &app,
        "DELETE",
        "/api/themes/my-scenes/scenes/frosty-night-2",
        None,
    )
    .await;
    assert_eq!(js(&b)["collection_removed"], true);
    let (st, _) = call(&app, "GET", "/api/themes/my-scenes", None).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    // Sequences that used it still load and play.
    let (st, _) = call(&app, "GET", "/api/sequences/demo/preview", None).await;
    assert_eq!(st, StatusCode::OK);
}

#[tokio::test]
async fn calibration_can_be_reset() {
    let (app, p, _d) = setup(None);
    let (st, _) = call(
        &app,
        "POST",
        "/api/calibrate/result",
        Some(json!({"device": "roof", "samples_ms": [100.0, 110.0, 120.0]})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(p
        .devices()
        .unwrap()
        .iter()
        .find(|d| d.id == "roof")
        .unwrap()
        .timing
        .measured_at
        .is_some());
    let (st, _) = call(&app, "DELETE", "/api/calibrate/devices/roof", None).await;
    assert_eq!(st, StatusCode::OK);
    let d = p
        .devices()
        .unwrap()
        .into_iter()
        .find(|d| d.id == "roof")
        .unwrap();
    assert!(d.timing.measured_at.is_none());
    assert!(d.timing.transport_latency_ms < 100.0);

    let mut st = p.settings().unwrap();
    st.audio_latency_ms.insert("kitchen".into(), 250.0);
    p.save_settings(&st).unwrap();
    let (code, _) = call(&app, "DELETE", "/api/calibrate/speakers/kitchen", None).await;
    assert_eq!(code, StatusCode::OK);
    assert!(p.settings().unwrap().audio_latency_ms.is_empty());
    let (code, _) = call(&app, "DELETE", "/api/calibrate/speakers/kitchen", None).await;
    assert_eq!(code, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn about_reports_the_build_and_refuses_updates_without_the_service() {
    let (app, p, _d) = setup(None);
    let (st, body) = call(&app, "GET", "/api/about", None).await;
    assert_eq!(st, StatusCode::OK);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
    assert!(v["commit"].as_str().is_some_and(|c| !c.is_empty()));
    let (_, body) = call(&app, "GET", "/api/health", None).await;
    let h: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(h["commit"], v["commit"]);
    let (_, body) = call(&app, "GET", "/api/about/update", None).await;
    let u: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(u["state"], "idle");
    // Tests run from the crate folder, which isn't a checkout with the
    // update service, so the request is refused and nothing is written.
    if v["self_update"] == false {
        let (st, _) = call(&app, "POST", "/api/about/update", None).await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert!(!p.root.join("update").join("request").exists());
    }
}

#[tokio::test]
async fn guest_view_is_public_and_shows_nothing_private() {
    let (app, p, _d) = setup(Some("s3cret"));
    let now = chrono::Local::now();
    let hhmm = |m: i64| {
        (now + chrono::Duration::minutes(m))
            .format("%H:%M")
            .to_string()
    };
    p.save_schedules(&[marquee_model::Schedule {
        id: "evening".into(),
        playlist: "nightly".into(),
        rrule: "FREQ=DAILY".into(),
        start: marquee_model::schedule::TimeAnchor::Clock { hhmm: hhmm(30) },
        end: marquee_model::schedule::TimeAnchor::Clock { hhmm: hhmm(90) },
        priority: 0,
        curfew: None,
        enabled: true,
        player: Some("secret_speaker".into()),
    }])
    .unwrap();

    // No token needed, even when the rest of the API needs one.
    let (code, b) = call(&app, "GET", "/api/guest", None).await;
    assert_eq!(code, StatusCode::OK);
    let v = js(&b);
    assert!(v["playing"].is_null());
    assert_eq!(v["week"].as_array().unwrap().len(), 7);
    let shows: Vec<&Value> = v["week"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|d| d["shows"].as_array().unwrap())
        .collect();
    assert!(shows.len() >= 6, "a show each day");
    assert_eq!(shows[0]["playlist"], "Nightly");
    if now.format("%H:%M").to_string().as_str() < "22:20" {
        assert_eq!(v["next_show"]["playlist"], "Nightly");
    }
    // No speakers, devices or tokens.
    let text = String::from_utf8(b).unwrap();
    for private in ["secret_speaker", "s3cret", "device", "player"] {
        assert!(
            !text.contains(private),
            "guest view leaks {private}: {text}"
        );
    }
    // And it can't change anything.
    assert_eq!(
        call(&app, "POST", "/api/guest", Some(json!({}))).await.0,
        StatusCode::METHOD_NOT_ALLOWED
    );
}
