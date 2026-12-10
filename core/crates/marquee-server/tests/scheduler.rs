//! Scheduled shows: the runner plays the slot's playlist on the right
//! speaker, holds after a manual stop, and stops when the slot ends.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use marquee_model::schedule::TimeAnchor;
use marquee_model::Schedule;
use marquee_server::{
    demo, dry_run_factory,
    engine::Engine,
    project::MaSettings,
    project::Project,
    showmode::ShowMode,
    showrunner::{step, stop_then_step, Scheduler},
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

fn slot(player: Option<&str>, enabled: bool) -> Schedule {
    let now = chrono::Local::now();
    let hhmm = |m: i64| {
        (now + chrono::Duration::minutes(m))
            .format("%H:%M")
            .to_string()
    };
    Schedule {
        id: "evening".into(),
        playlist: "nightly".into(),
        rrule: "FREQ=DAILY".into(),
        start: TimeAnchor::Clock { hhmm: hhmm(-5) },
        end: TimeAnchor::Clock { hhmm: hhmm(60) },
        priority: 0,
        curfew: None,
        enabled,
        player: player.map(String::from),
    }
}

fn play_commands(fake: &FakeMa) -> Vec<Value> {
    fake.commands
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c["command"] == "player_queues/play_media")
        .cloned()
        .collect()
}

async fn wait(what: &str, f: impl Fn() -> bool) {
    for _ in 0..100 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scheduled_show_plays_music_on_the_default_speaker() {
    if chrono::Local::now().format("%H:%M").to_string().as_str() > "22:50" {
        return; // the test slot would cross midnight; covered by calendar tests
    }
    let dir = std::env::temp_dir().join(format!("mq-sched-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let p = Project::open(&dir).unwrap();
    demo::write(&p).unwrap();
    std::fs::write(
        p.root.join("audio/song.wav"),
        marquee_server::media::click_track(2),
    )
    .unwrap();
    let mut seq = p.sequence("demo").unwrap();
    seq.audio = Some("song.wav".into());
    p.save_sequence("demo", &seq).unwrap();

    let fake = fake_ma().await;
    let mut st = p.settings().unwrap();
    st.public_url = Some("http://127.0.0.1:9".into());
    st.music_assistant = Some(MaSettings {
        url: fake.url.clone(),
        token: String::new(),
        player_id: Some("yard".into()),
    });
    p.save_settings(&st).unwrap();
    p.save_schedules(&[slot(None, true)]).unwrap();

    let engine = Engine::start(dry_run_factory());
    let show = ShowMode::new(p.clone(), engine.clone(), None, String::new(), 0);
    show.configure(st.music_assistant.as_ref()); // as at startup or after saving Settings
    let ma = show.ma().unwrap();
    wait("MA connection", || {
        ma.status().connected && !ma.players().is_empty()
    })
    .await;
    assert_eq!(ma.default_player().as_deref(), Some("yard"));
    let sched = Scheduler::new();

    // The slot is on: the song is sent to the default speaker.
    step(&p, &engine, &show, &sched).await;
    let cmds = play_commands(&fake);
    assert_eq!(cmds.len(), 1, "one play_media");
    assert_eq!(cmds[0]["args"]["queue_id"], "yard");
    let url = cmds[0]["args"]["media"][0].as_str().unwrap().to_string();
    assert_eq!(
        sched.snapshot().running.unwrap().player.as_deref(),
        Some("yard")
    );

    // Waiting for the speaker: nothing else starts.
    step(&p, &engine, &show, &sched).await;
    assert_eq!(play_commands(&fake).len(), 1);

    // The speaker plays; the lights follow in show mode.
    fake.push.send(player_event("playing", &url, 1.0)).unwrap();
    wait("show mode", || {
        let e = engine.snapshot();
        e.state == "playing" && e.mode.as_deref() == Some("show")
    })
    .await;
    step(&p, &engine, &show, &sched).await;
    assert_eq!(play_commands(&fake).len(), 1);

    // Stop by hand holds the schedule for the rest of the slot...
    sched.stopped_by_hand();
    show.stop().await;
    wait("stopped", || engine.snapshot().state == "idle").await;
    for _ in 0..3 {
        step(&p, &engine, &show, &sched).await;
    }
    assert_eq!(play_commands(&fake).len(), 1, "held after Stop");
    assert!(sched.snapshot().paused.is_some());

    // ...until Resume.
    sched.resume();
    step(&p, &engine, &show, &sched).await;
    assert_eq!(play_commands(&fake).len(), 2, "resumed");
    show.stop().await;
    sched.stopped_by_hand();
    sched.resume();

    // A slot set to "no music" plays the lights on their own.
    p.save_schedules(&[slot(Some(""), true)]).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    step(&p, &engine, &show, &sched).await;
    wait("lights only", || {
        let e = engine.snapshot();
        e.state == "playing" && e.mode.as_deref() == Some("lights")
    })
    .await;
    assert_eq!(play_commands(&fake).len(), 2, "no music");

    // A slot's own speaker beats the default.
    show.stop().await;
    sched.stopped_by_hand();
    sched.resume();
    p.save_schedules(&[slot(Some("porch"), true)]).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    step(&p, &engine, &show, &sched).await;
    let cmds = play_commands(&fake);
    assert_eq!(cmds.last().unwrap()["args"]["queue_id"], "porch");
    show.stop().await;
    sched.stopped_by_hand();
    sched.resume();

    // When the slot ends, the show stops.
    p.save_schedules(&[slot(Some(""), true)]).unwrap();
    step(&p, &engine, &show, &sched).await;
    wait("playing", || engine.snapshot().state == "playing").await;
    step(&p, &engine, &show, &sched).await;
    p.save_schedules(&[slot(Some(""), false)]).unwrap();
    step(&p, &engine, &show, &sched).await;
    wait("slot over", || engine.snapshot().state == "idle").await;
    assert!(sched.snapshot().running.is_none());

    // Changing the default speaker in Settings needs no restart.
    st.music_assistant.as_mut().unwrap().player_id = Some("porch".into());
    show.configure(st.music_assistant.as_ref());
    assert_eq!(
        show.ma().unwrap().default_player().as_deref(),
        Some("porch")
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn scheduled_show_without_music_assistant_plays_lights() {
    if chrono::Local::now().format("%H:%M").to_string().as_str() > "22:50" {
        return;
    }
    let dir = std::env::temp_dir().join(format!("mq-sched2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let p = Project::open(&dir).unwrap();
    demo::write(&p).unwrap();
    p.save_schedules(&[slot(Some("yard"), true)]).unwrap();
    let engine = Engine::start(dry_run_factory());
    let show = ShowMode::new(p.clone(), engine.clone(), None, String::new(), 0);
    let sched = Scheduler::new();
    step(&p, &engine, &show, &sched).await;
    wait("lights", || {
        let e = engine.snapshot();
        e.state == "playing" && e.mode.as_deref() == Some("lights")
    })
    .await;

    // A playlist pointing at a missing sequence is reported, not silent.
    let mut pls = p.playlists().unwrap();
    pls[0].items = vec![marquee_model::schedule::PlaylistItem::Sequence {
        name: "gone".into(),
    }];
    p.save_playlists(&pls).unwrap();
    show.stop().await;
    sched.stopped_by_hand();
    sched.resume();
    wait("idle", || engine.snapshot().state == "idle").await;
    step(&p, &engine, &show, &sched).await;
    let problem = sched.snapshot().problem.expect("problem reported");
    assert!(problem.message.contains("gone"), "{}", problem.message);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn playlist_played_by_hand() {
    if chrono::Local::now().format("%H:%M").to_string().as_str() > "22:50" {
        return;
    }
    let dir = std::env::temp_dir().join(format!("mq-sched3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let p = Project::open(&dir).unwrap();
    demo::write(&p).unwrap();
    let seq = p.sequence("demo").unwrap();
    p.save_sequence("second", &seq).unwrap();
    let mut pls = p.playlists().unwrap();
    pls.push(marquee_model::Playlist {
        id: "party".into(),
        name: "Party".into(),
        items: vec![
            marquee_model::schedule::PlaylistItem::Sequence {
                name: "demo".into(),
            },
            marquee_model::schedule::PlaylistItem::Sequence {
                name: "second".into(),
            },
        ],
        repeat: false,
        shuffle: false,
    });
    p.save_playlists(&pls).unwrap();
    p.save_schedules(&[]).unwrap();
    let engine = Engine::start(dry_run_factory());
    let show = ShowMode::new(p.clone(), engine.clone(), None, String::new(), 0);
    let sched = Scheduler::new();
    let playing = |name: &'static str| {
        let e = engine.clone();
        move || {
            let s = e.snapshot();
            s.state == "playing" && s.sequence.as_deref() == Some(name)
        }
    };

    // Nothing scheduled: Play now on a playlist starts its first song...
    sched.play_playlist("party", "");
    step(&p, &engine, &show, &sched).await;
    wait("first song", playing("demo")).await;
    let r = sched.snapshot().running.unwrap();
    assert_eq!((r.schedule.as_str(), r.position, r.total), ("now", 1, 2));
    step(&p, &engine, &show, &sched).await;
    assert!(playing("demo")(), "keeps playing while busy");

    // ...Skip moves to the next...
    assert!(sched.skip());
    stop_then_step(&p, &engine, &show, &sched).await;
    wait("second song", playing("second")).await;
    assert_eq!(sched.snapshot().running.unwrap().position, 2);

    // ...and after the last song it's done (no repeat).
    assert!(sched.skip());
    stop_then_step(&p, &engine, &show, &sched).await;
    step(&p, &engine, &show, &sched).await;
    assert_eq!(engine.snapshot().state, "idle");
    assert!(sched.snapshot().running.is_none());

    // It outranks a time slot that's on, and Stop then holds the slot.
    p.save_schedules(&[slot(Some(""), true)]).unwrap();
    sched.play_playlist("party", "");
    step(&p, &engine, &show, &sched).await;
    wait("playlist over schedule", playing("demo")).await;
    assert_eq!(sched.snapshot().running.unwrap().playlist, "party");
    sched.stopped_by_hand();
    show.stop().await;
    wait("idle", || engine.snapshot().state == "idle").await;
    for _ in 0..3 {
        step(&p, &engine, &show, &sched).await;
    }
    assert_eq!(engine.snapshot().state, "idle", "schedule held after Stop");
    assert_eq!(sched.snapshot().paused.as_deref(), Some("evening"));

    // Resume: the time slot's own playlist carries on.
    sched.resume();
    step(&p, &engine, &show, &sched).await;
    wait("schedule resumes", || engine.snapshot().state == "playing").await;
    assert_eq!(sched.snapshot().running.unwrap().playlist, "nightly");

    // Playing a single sequence by hand ends a playlist started by hand.
    sched.play_playlist("party", "");
    sched.cancel_manual();
    stop_then_step(&p, &engine, &show, &sched).await;
    wait("back to schedule", || engine.snapshot().state == "playing").await;
    assert_eq!(sched.snapshot().running.unwrap().playlist, "nightly");
    std::fs::remove_dir_all(&dir).unwrap();
}
