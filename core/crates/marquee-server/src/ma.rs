//! Music Assistant WebSocket client.
//!
//! MA pushes position only every few seconds (`elapsed_time` +
//! `elapsed_time_last_updated`), so position is extrapolated between reports.
//! Show mode uses it only for drift/seek detection; follow mode uses it as the clock.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

use crate::engine::{Cmd, Engine};

#[derive(Debug, Clone, Default, Serialize)]
pub struct NowPlaying {
    pub connected: bool,
    pub player_id: Option<String>,
    pub state: Option<String>,
    pub uri: Option<String>,
    pub title: Option<String>,
    pub duration_s: Option<f64>,
    pub elapsed_s: Option<f64>,
    /// Unix seconds when `elapsed_s` was sampled by MA.
    pub elapsed_updated: Option<f64>,
    pub error: Option<String>,
}

impl NowPlaying {
    /// Extrapolated position in ms at unix time `now_s`.
    pub fn position_ms(&self, now_s: f64) -> Option<f64> {
        let e = self.elapsed_s?;
        let base = self.elapsed_updated.unwrap_or(now_s);
        let playing = self.state.as_deref() == Some("playing");
        Some(
            (e + if playing {
                (now_s - base).max(0.0)
            } else {
                0.0
            }) * 1000.0,
        )
    }
}

/// Normalise a `player_updated` / `queue_updated` payload.
pub fn apply_event(np: &mut NowPlaying, data: &Value, want_player: Option<&str>) {
    let pid = data
        .get("player_id")
        .or_else(|| data.get("queue_id"))
        .and_then(|v| v.as_str());
    if let (Some(w), Some(p)) = (want_player, pid) {
        if w != p {
            return;
        }
    }
    if let Some(p) = pid {
        np.player_id = Some(p.to_string());
    }
    if let Some(s) = data.get("state").and_then(|v| v.as_str()) {
        np.state = Some(s.to_string());
    }
    let media = data
        .get("current_media")
        .or_else(|| data.get("current_item"));
    if let Some(m) = media.filter(|m| m.is_object()) {
        np.uri = m
            .get("uri")
            .and_then(|v| v.as_str())
            .map(String::from)
            .or(np.uri.take());
        np.title = m
            .get("title")
            .or_else(|| m.get("name"))
            .and_then(|v| v.as_str())
            .map(String::from)
            .or(np.title.take());
        np.duration_s = m.get("duration").and_then(|v| v.as_f64()).or(np.duration_s);
        if let Some(e) = m.get("elapsed_time").and_then(|v| v.as_f64()) {
            np.elapsed_s = Some(e);
            np.elapsed_updated = m.get("elapsed_time_last_updated").and_then(|v| v.as_f64());
        }
    }
    if let Some(e) = data.get("elapsed_time").and_then(|v| v.as_f64()) {
        np.elapsed_s = Some(e);
        np.elapsed_updated = data
            .get("elapsed_time_last_updated")
            .and_then(|v| v.as_f64());
    }
}

pub type Shared = Arc<Mutex<NowPlaying>>;

/// Run forever with reconnect/backoff. When `follow` is true, position
/// reports are fed to the engine clock.
pub async fn run(
    url: String,
    token: String,
    player: Option<String>,
    np: Shared,
    engine: Engine,
    follow: bool,
) {
    let mut backoff = 1u64;
    loop {
        match session(&url, &token, player.as_deref(), &np, &engine, follow).await {
            Ok(()) => backoff = 1,
            Err(e) => {
                let mut g = np.lock().unwrap();
                g.connected = false;
                g.error = Some(e.to_string());
            }
        }
        tokio::time::sleep(Duration::from_secs(backoff)).await;
        backoff = (backoff * 2).min(60);
    }
}

async fn session(
    url: &str,
    token: &str,
    player: Option<&str>,
    np: &Shared,
    engine: &Engine,
    follow: bool,
) -> anyhow::Result<()> {
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await?;
    if !token.is_empty() {
        ws.send(Message::Text(
            json!({"message_id": "auth", "command": "auth", "args": {"token": token}}).to_string(),
        ))
        .await?;
    }
    ws.send(Message::Text(
        json!({"message_id": "players", "command": "players/all", "args": {}}).to_string(),
    ))
    .await?;
    {
        let mut g = np.lock().unwrap();
        g.connected = true;
        g.error = None;
    }
    while let Some(msg) = ws.next().await {
        let Message::Text(t) = msg? else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&t) else {
            continue;
        };
        let mut g = np.lock().unwrap();
        if v.get("message_id").and_then(|m| m.as_str()) == Some("players") {
            if let Some(list) = v.get("result").and_then(|r| r.as_array()) {
                let pick = list.iter().find(|p| {
                    player
                        .map(|w| p["player_id"] == w)
                        .unwrap_or(p["state"] == "playing")
                });
                if let Some(p) = pick {
                    apply_event(&mut g, p, player);
                }
            }
            continue;
        }
        if let (Some(ev), Some(data)) = (v.get("event").and_then(|e| e.as_str()), v.get("data")) {
            if matches!(
                ev,
                "player_updated" | "queue_updated" | "queue_time_updated"
            ) {
                if ev == "queue_time_updated" {
                    if let Some(e) = data.as_f64() {
                        g.elapsed_s = Some(e);
                        g.elapsed_updated =
                            Some(chrono::Utc::now().timestamp_millis() as f64 / 1000.0);
                    }
                } else {
                    apply_event(&mut g, data, player);
                }
                if follow {
                    if let Some(p) =
                        g.position_ms(chrono::Utc::now().timestamp_millis() as f64 / 1000.0)
                    {
                        engine.send(Cmd::Position(p));
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn event_normalisation_and_extrapolation() {
        let mut np = NowPlaying::default();
        apply_event(
            &mut np,
            &json!({"player_id": "yard", "state": "playing", "current_media": {"uri": "file://a.flac", "title": "A", "duration": 180.0, "elapsed_time": 10.0, "elapsed_time_last_updated": 1000.0}}),
            None,
        );
        assert_eq!(np.uri.as_deref(), Some("file://a.flac"));
        assert_eq!(np.position_ms(1002.5), Some(12_500.0));
        apply_event(
            &mut np,
            &json!({"player_id": "other", "state": "paused"}),
            Some("yard"),
        );
        assert_eq!(np.state.as_deref(), Some("playing"));
    }
}
