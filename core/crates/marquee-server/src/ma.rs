//! Music Assistant WebSocket client.
//!
//! One long-lived connection (with reconnect) that can send commands and
//! await their results, keeps a now-playing snapshot, and broadcasts player
//! events to show mode.
//!
//! MA pushes position only every few seconds (`elapsed_time` +
//! `elapsed_time_last_updated`), so position is extrapolated between reports.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, Result};
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

pub fn unix_now() -> f64 {
    chrono::Utc::now().timestamp_millis() as f64 / 1000.0
}

/// Snapshot of one player as last reported.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct PlayerState {
    pub player_id: String,
    pub name: Option<String>,
    pub state: Option<String>,
    pub uri: Option<String>,
    pub title: Option<String>,
    pub duration_s: Option<f64>,
    pub elapsed_s: Option<f64>,
    /// Unix seconds at which `elapsed_s` was sampled (MA's clock).
    pub elapsed_updated: Option<f64>,
    /// Unix seconds when we received it (our clock).
    pub received: f64,
}

impl PlayerState {
    pub fn playing(&self) -> bool {
        self.state.as_deref() == Some("playing")
    }

    /// Extrapolated position in ms at unix time `now`. Uses MA's sample time
    /// when present (hosts are NTP-synced), else our receive time.
    pub fn position_ms(&self, now: f64) -> Option<f64> {
        let e = self.elapsed_s?;
        let base = self.elapsed_updated.unwrap_or(self.received);
        let ahead = if self.playing() {
            (now - base).clamp(0.0, 30.0)
        } else {
            0.0
        };
        Some((e + ahead) * 1000.0)
    }
}

/// Merge a `player_updated` / `queue_updated` payload into a player state.
pub fn apply_event(st: &mut PlayerState, data: &Value, now: f64) {
    if let Some(p) = data
        .get("player_id")
        .or_else(|| data.get("queue_id"))
        .and_then(|v| v.as_str())
    {
        st.player_id = p.to_string();
    }
    if let Some(n) = data
        .get("display_name")
        .or_else(|| data.get("name"))
        .and_then(|v| v.as_str())
    {
        st.name = Some(n.to_string());
    }
    if let Some(s) = data.get("state").and_then(|v| v.as_str()) {
        st.state = Some(s.to_string());
    }
    let media = data
        .get("current_media")
        .or_else(|| data.get("current_item"));
    if let Some(m) = media.filter(|m| m.is_object()) {
        st.uri = m
            .get("uri")
            .and_then(|v| v.as_str())
            .map(String::from)
            .or(st.uri.take());
        st.title = m
            .get("title")
            .or_else(|| m.get("name"))
            .and_then(|v| v.as_str())
            .map(String::from)
            .or(st.title.take());
        st.duration_s = m.get("duration").and_then(|v| v.as_f64()).or(st.duration_s);
        if let Some(e) = m.get("elapsed_time").and_then(|v| v.as_f64()) {
            st.elapsed_s = Some(e);
            st.elapsed_updated = m.get("elapsed_time_last_updated").and_then(|v| v.as_f64());
        }
    }
    if let Some(e) = data.get("elapsed_time").and_then(|v| v.as_f64()) {
        st.elapsed_s = Some(e);
        st.elapsed_updated = data
            .get("elapsed_time_last_updated")
            .and_then(|v| v.as_f64());
    }
    st.received = now;
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Status {
    pub configured: bool,
    pub connected: bool,
    pub error: Option<String>,
}

struct Request {
    command: String,
    args: Value,
    reply: oneshot::Sender<Result<Value>>,
}

#[derive(Clone)]
pub struct MaClient {
    tx: mpsc::Sender<Request>,
    events: broadcast::Sender<PlayerState>,
    players: Arc<Mutex<HashMap<String, PlayerState>>>,
    status: Arc<Mutex<Status>>,
    default_player: Arc<Mutex<Option<String>>>,
    closed: Arc<std::sync::atomic::AtomicBool>,
    shutdown: Arc<tokio::sync::Notify>,
}

impl MaClient {
    /// Connect (and keep reconnecting) in the background.
    pub fn spawn(url: String, token: String, default_player: Option<String>) -> Self {
        let (tx, rx) = mpsc::channel(64);
        let (events, _) = broadcast::channel(256);
        let c = Self {
            tx,
            events,
            players: Default::default(),
            status: Arc::new(Mutex::new(Status {
                configured: true,
                ..Default::default()
            })),
            default_player: Arc::new(Mutex::new(default_player)),
            closed: Default::default(),
            shutdown: Default::default(),
        };
        tokio::spawn(c.clone().run(url, token, rx));
        c
    }

    /// The speaker used when nothing else is chosen (Settings).
    pub fn default_player(&self) -> Option<String> {
        self.default_player.lock().unwrap().clone()
    }

    pub fn set_default_player(&self, p: Option<String>) {
        *self.default_player.lock().unwrap() = p;
    }

    /// Disconnect for good (the settings changed and a new client replaces this one).
    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.shutdown.notify_one();
        let mut s = self.status.lock().unwrap();
        s.connected = false;
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<PlayerState> {
        self.events.subscribe()
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    pub fn player(&self, id: &str) -> Option<PlayerState> {
        self.players.lock().unwrap().get(id).cloned()
    }

    pub fn players(&self) -> Vec<PlayerState> {
        let mut v: Vec<_> = self.players.lock().unwrap().values().cloned().collect();
        v.sort_by(|a, b| a.player_id.cmp(&b.player_id));
        v
    }

    /// The configured player, else whichever is playing.
    pub fn now_playing(&self) -> Option<PlayerState> {
        let default = self.default_player();
        let p = self.players.lock().unwrap();
        default
            .as_ref()
            .and_then(|d| p.get(d).cloned())
            .or_else(|| p.values().find(|x| x.playing()).cloned())
    }

    /// Send a command and wait for its result.
    pub async fn call(&self, command: &str, args: Value) -> Result<Value> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Request {
                command: command.into(),
                args,
                reply,
            })
            .await
            .map_err(|_| anyhow!("Music Assistant client stopped"))?;
        tokio::time::timeout(Duration::from_secs(15), rx)
            .await
            .map_err(|_| anyhow!("Music Assistant didn't answer {command}"))?
            .map_err(|_| anyhow!("Music Assistant connection dropped"))?
    }

    async fn run(self, url: String, token: String, mut rx: mpsc::Receiver<Request>) {
        let mut backoff = 1u64;
        loop {
            if self.is_closed() {
                return;
            }
            match self.session(&url, &token, &mut rx).await {
                Ok(()) => backoff = 1,
                Err(e) => {
                    let mut s = self.status.lock().unwrap();
                    s.connected = false;
                    s.error = Some(e.to_string());
                }
            }
            // Fail queued requests while disconnected instead of hanging.
            while let Ok(r) = rx.try_recv() {
                let _ = r
                    .reply
                    .send(Err(anyhow!("not connected to Music Assistant")));
            }
            if self.is_closed() {
                return;
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(backoff)) => {}
                _ = self.shutdown.notified() => return,
            }
            backoff = (backoff * 2).min(30);
        }
    }

    async fn session(
        &self,
        url: &str,
        token: &str,
        rx: &mut mpsc::Receiver<Request>,
    ) -> Result<()> {
        let (ws, _) = tokio_tungstenite::connect_async(url).await?;
        let (mut sink, mut stream) = ws.split();
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let mut pending: HashMap<String, oneshot::Sender<Result<Value>>> = HashMap::new();
        let send = |cmd: &str, args: Value, id: &str| {
            Message::Text(json!({"message_id": id, "command": cmd, "args": args}).to_string())
        };
        if !token.is_empty() {
            sink.send(send("auth", json!({"token": token}), "auth"))
                .await?;
        }
        sink.send(send("players/all", json!({}), "players")).await?;
        {
            let mut s = self.status.lock().unwrap();
            s.connected = true;
            s.error = None;
        }
        loop {
            tokio::select! {
                _ = self.shutdown.notified() => return Ok(()),
                req = rx.recv() => {
                    let Some(req) = req else { return Ok(()) };
                    let id = format!("m{}", NEXT.fetch_add(1, Ordering::Relaxed));
                    sink.send(send(&req.command, req.args, &id)).await?;
                    pending.insert(id, req.reply);
                }
                msg = stream.next() => {
                    let Some(msg) = msg else { return Ok(()) };
                    let Message::Text(t) = msg? else { continue };
                    let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
                    self.handle(&v, &mut pending);
                }
            }
        }
    }

    fn handle(&self, v: &Value, pending: &mut HashMap<String, oneshot::Sender<Result<Value>>>) {
        let now = unix_now();
        if let Some(id) = v.get("message_id").and_then(|m| m.as_str()) {
            if id == "auth" {
                if let Some(e) = v.get("error_code").or_else(|| v.get("error")) {
                    self.status.lock().unwrap().error = Some(format!("authentication failed: {e}"));
                }
                return;
            }
            if id == "players" {
                for p in v
                    .get("result")
                    .and_then(|r| r.as_array())
                    .cloned()
                    .unwrap_or_default()
                {
                    self.update(&p, now);
                }
                return;
            }
            if let Some(reply) = pending.remove(id) {
                let r = match v.get("error_code").or_else(|| v.get("error")) {
                    Some(e) => Err(anyhow!(
                        "Music Assistant: {} {}",
                        e,
                        v.get("details").cloned().unwrap_or_default()
                    )),
                    None => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
                };
                let _ = reply.send(r);
            }
            return;
        }
        let (Some(ev), Some(data)) = (v.get("event").and_then(|e| e.as_str()), v.get("data"))
        else {
            return;
        };
        match ev {
            "player_updated" | "player_added" | "queue_updated" => self.update(data, now),
            "queue_time_updated" => {
                // data is the elapsed seconds; object_id is the queue/player id.
                let (Some(id), Some(e)) =
                    (v.get("object_id").and_then(|o| o.as_str()), data.as_f64())
                else {
                    return;
                };
                let snapshot = {
                    let mut p = self.players.lock().unwrap();
                    let st = p.entry(id.to_string()).or_insert_with(|| PlayerState {
                        player_id: id.into(),
                        ..Default::default()
                    });
                    st.elapsed_s = Some(e);
                    st.elapsed_updated = Some(now);
                    st.received = now;
                    st.clone()
                };
                let _ = self.events.send(snapshot);
            }
            _ => {}
        }
    }

    fn update(&self, data: &Value, now: f64) {
        let Some(id) = data
            .get("player_id")
            .or_else(|| data.get("queue_id"))
            .and_then(|v| v.as_str())
        else {
            return;
        };
        let snapshot = {
            let mut p = self.players.lock().unwrap();
            let st = p.entry(id.to_string()).or_insert_with(|| PlayerState {
                player_id: id.into(),
                ..Default::default()
            });
            apply_event(st, data, now);
            st.clone()
        };
        let _ = self.events.send(snapshot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn event_normalisation_and_extrapolation() {
        let mut st = PlayerState::default();
        apply_event(
            &mut st,
            &json!({"player_id": "yard", "state": "playing", "current_media": {"uri": "http://m/a.flac", "title": "A", "duration": 180.0, "elapsed_time": 10.0, "elapsed_time_last_updated": 1000.0}}),
            1001.0,
        );
        assert_eq!(st.uri.as_deref(), Some("http://m/a.flac"));
        assert_eq!(st.position_ms(1002.5), Some(12_500.0));
        apply_event(
            &mut st,
            &json!({"player_id": "yard", "state": "paused"}),
            1003.0,
        );
        assert_eq!(
            st.position_ms(1010.0),
            Some(10_000.0),
            "paused positions don't advance"
        );
        assert_eq!(
            st.uri.as_deref(),
            Some("http://m/a.flac"),
            "partial updates keep media"
        );
    }
}
