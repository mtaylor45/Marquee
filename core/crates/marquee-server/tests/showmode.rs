//! Show mode against a fake Music Assistant WebSocket server.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use marquee_server::{
    api, demo, dry_run_factory, engine::Engine, ma::MaClient, plugins::PluginManager,
    project::Project, showmode::ShowMode,
};

/// Fake MA: records commands, answers them, and pushes whatever events the test sends.
struct FakeMa {
    url: String,
    commands: Arc<Mutex<Vec<Value>>>,
    push: mpsc::UnboundedSender<Value>,
}

async fn fake_ma() -> FakeMa {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws", l.local_addr().unwrap());
    let commands: Arc<Mutex<Vec<Value>>> = Default::default();
    let (push, mut events) = mpsc::unbounded_channel::<Value>();
    let cmds = commands.clone();
    tokio::spawn(async move {
        let (tcp, _) = l.accept().await.unwrap();
        let ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        let (mut tx, mut rx) = ws.split();
        loop {
            tokio::select! {
                m = rx.next() => {
                    let Some(Ok(Message::Text(t))) = m else { return };
                    let v: Value = serde_json::from_str(&t).unwrap();
                    let result = match v["command"].as_str().unwrap() {
                        "players/all" => json!([{"player_id": "yard", "display_name": "Yard speakers", "state": "idle"}]),
                        _ => Value::Null,
                    };
                    cmds.lock().unwrap().push(v.clone());
                    tx.send(Message::Text(json!({"message_id": v["message_id"], "result": result}).to_string())).await.unwrap();
                }
                e = events.recv() => {
                    let Some(e) = e else { return };
                    tx.send(Message::Text(e.to_string())).await.unwrap();
                }
            }
        }
    });
    FakeMa {
        url,
        commands,
        push,
    }
}

fn now() -> f64 {
    marquee_server::ma::unix_now()
}

fn player_event(state: &str, uri: &str, elapsed: f64) -> Value {
    json!({"event": "player_updated", "object_id": "yard", "data": {"player_id": "yard", "state": state,
        "current_media": {"uri": uri, "title": "Song", "duration": 32.0, "elapsed_time": elapsed, "elapsed_time_last_updated": now()}}})
}

fn write_wav(path: &std::path::Path) {
    std::fs::write(path, marquee_server::media::click_track(2)).unwrap();
}

async fn status(base: &str) -> Value {
    reqwest_get(&format!("{base}/api/status")).await
}

async fn reqwest_get(url: &str) -> Value {
    let url = url.to_string();
    tokio::task::spawn_blocking(move || {
        ureq::get(&url)
            .call()
            .unwrap()
            .into_json::<Value>()
            .unwrap()
    })
    .await
    .unwrap()
}

async fn post(url: &str, body: Value) -> (u16, Value) {
    let url = url.to_string();
    tokio::task::spawn_blocking(move || match ureq::post(&url).send_json(body) {
        Ok(r) => (r.status(), r.into_json().unwrap_or(Value::Null)),
        Err(ureq::Error::Status(c, r)) => (c, r.into_json().unwrap_or(Value::Null)),
        Err(e) => panic!("{e}"),
    })
    .await
    .unwrap()
}

async fn wait_for(base: &str, what: &str, f: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..100 {
        let s = status(base).await;
        if f(&s["engine"]) {
            return s["engine"].clone();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for {what}: {}", status(base).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn show_mode_follows_music_assistant() {
    let dir = std::env::temp_dir().join(format!("mq-show-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let p = Project::open(&dir).unwrap();
    demo::write(&p).unwrap();
    // A song deep in a library, with ordinary song-title punctuation.
    let rel = "Mariah Carey/Merry Christmas (Deluxe)/Rockin' & Rollin'/song one.wav";
    std::fs::create_dir_all(p.root.join("audio").join(rel).parent().unwrap()).unwrap();
    write_wav(&p.root.join("audio").join(rel));
    let mut seq = p.sequence("demo").unwrap();
    seq.audio = Some(rel.into());
    p.save_sequence("demo", &seq).unwrap();

    // Real HTTP server so the fake player can fetch the media link.
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let base = format!("http://127.0.0.1:{port}");
    let mut st = p.settings().unwrap();
    st.public_url = Some(base.clone());
    st.audio_latency_ms.insert("yard".into(), 250.0);
    p.save_settings(&st).unwrap();

    let fake = fake_ma().await;
    let ma = MaClient::spawn(fake.url.clone(), String::new(), Some("yard".into()));
    let engine = Engine::start(dry_run_factory());
    let show = ShowMode::new(
        p.clone(),
        engine.clone(),
        Some(ma.clone()),
        fake.url.clone(),
        port,
    );
    let state = api::AppState {
        project: p.clone(),
        engine,
        token: None,
        plugins: PluginManager::new(p.clone()),
        show,
        scheduler: marquee_server::showrunner::Scheduler::new(),
    };
    tokio::spawn(async move { axum::serve(l, api::router(state)).await.unwrap() });
    for _ in 0..50 {
        if ma.status().connected && !ma.players().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let players = reqwest_get(&format!("{base}/api/music/players")).await;
    assert_eq!(players["players"][0]["name"], "Yard speakers");
    assert_eq!(players["players"][0]["latency_ms"], 250.0);

    // Play in show mode: MA is told to play a Marquee media link.
    let (code, body) = post(
        &format!("{base}/api/play"),
        json!({"sequence": "demo", "player": "yard"}),
    )
    .await;
    assert_eq!(code, 200, "{body}");
    let play = fake
        .commands
        .lock()
        .unwrap()
        .iter()
        .find(|c| c["command"] == "player_queues/play_media")
        .cloned()
        .expect("play_media sent");
    let url = play["args"]["media"][0].as_str().unwrap().to_string();
    assert!(
        url.starts_with(&format!("{base}/media/")) && url.ends_with("/song%20one.wav"),
        "{url}"
    );
    assert_eq!(play["args"]["queue_id"], "yard");

    // The link serves the song with range support; a wrong key doesn't.
    let (u2, u3) = (url.clone(), url.replace("/media/", "/media/0"));
    let (code, len, bad) = tokio::task::spawn_blocking(move || {
        let r = ureq::get(&u2).set("Range", "bytes=0-99").call().unwrap();
        let code = r.status();
        let mut b = vec![];
        std::io::Read::read_to_end(&mut r.into_reader(), &mut b).unwrap();
        let bad = match ureq::get(&u3).call() {
            Err(ureq::Error::Status(c, _)) => c,
            _ => 200,
        };
        (code, b.len(), bad)
    })
    .await
    .unwrap();
    assert_eq!((code, len, bad), (206, 100, 404));

    // Nothing lights up until the player actually starts.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(status(&base).await["engine"]["state"], "idle");

    // Player reports playing at 2.0 s → lights at 2.0 s − 250 ms latency.
    fake.push.send(player_event("playing", &url, 2.0)).unwrap();
    let e = wait_for(&base, "show start", |e| {
        e["state"] == "playing" && e["mode"] == "show"
    })
    .await;
    let pos = e["position_ms"].as_f64().unwrap();
    assert!((1700.0..2200.0).contains(&pos), "anchored at {pos}");
    assert_eq!(e["player"], "yard");

    // Pause holds the lights; resume at 10 s jumps them there.
    fake.push.send(player_event("paused", &url, 3.0)).unwrap();
    let e = wait_for(&base, "pause", |e| e["paused"] == true).await;
    let held = e["position_ms"].as_f64().unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        status(&base).await["engine"]["position_ms"]
            .as_f64()
            .unwrap(),
        held,
        "paused timeline doesn't move"
    );
    fake.push.send(player_event("playing", &url, 10.0)).unwrap();
    let e = wait_for(&base, "resume", |e| {
        e["paused"] == false && e["position_ms"].as_f64().unwrap() > 9000.0
    })
    .await;
    assert!(e["position_ms"].as_f64().unwrap() < 10_500.0);

    // Seeking from Marquee asks the player to seek.
    let (code, _) = post(&format!("{base}/api/seek"), json!({"position_ms": 20000})).await;
    assert_eq!(code, 200);
    assert!(fake
        .commands
        .lock()
        .unwrap()
        .iter()
        .any(|c| c["command"] == "player_queues/seek" && c["args"]["position"] == 20));

    // Another track on the player ends the show.
    fake.push
        .send(player_event("playing", "spotify://track/xyz", 0.0))
        .unwrap();
    wait_for(&base, "show end", |e| e["state"] == "idle").await;

    // Stop from Marquee stops the player too.
    let (code, _) = post(
        &format!("{base}/api/play"),
        json!({"sequence": "demo", "player": "yard"}),
    )
    .await;
    assert_eq!(code, 200);
    let url2 = fake
        .commands
        .lock()
        .unwrap()
        .iter()
        .rfind(|c| c["command"] == "player_queues/play_media")
        .unwrap()["args"]["media"][0]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(url2, url, "each show gets a fresh link");
    fake.push.send(player_event("playing", &url2, 0.5)).unwrap();
    wait_for(&base, "second show", |e| e["state"] == "playing").await;
    post(&format!("{base}/api/stop"), json!({})).await;
    wait_for(&base, "stop", |e| e["state"] == "idle").await;
    assert!(fake
        .commands
        .lock()
        .unwrap()
        .iter()
        .any(|c| c["command"] == "player_queues/stop"));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn show_mode_needs_music_assistant_and_a_song() {
    let dir = std::env::temp_dir().join(format!("mq-show2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let p = Project::open(&dir).unwrap();
    demo::write(&p).unwrap();
    let engine = Engine::start(dry_run_factory());
    let show = ShowMode::new(p.clone(), engine, None, String::new(), 0);
    let err = show
        .start("demo", "yard", 0.0)
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("Music Assistant isn't set up"), "{err}");

    let fake = fake_ma().await;
    let ma = MaClient::spawn(fake.url.clone(), String::new(), None);
    let show = ShowMode::new(
        p.clone(),
        Engine::start(dry_run_factory()),
        Some(ma),
        fake.url,
        0,
    );
    let err = show
        .start("demo", "yard", 0.0)
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("has no song"), "{err}");
    std::fs::remove_dir_all(&dir).unwrap();
}
