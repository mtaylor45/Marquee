//! Show mode: Marquee owns the song and the timeline.
//!
//! 1. Render the sequence for every device (before any audio plays).
//! 2. Serve the song at a one-off link and tell Music Assistant to play it
//!    on the chosen player.
//! 3. When MA reports the player is playing *our* link, start the lights at
//!    `MA position − player latency` (latency from the A/V calibration).
//! 4. Follow MA: position reports correct drift (small errors are slewed,
//!    jumps are seeks), pause/resume hold and continue the lights, a
//!    different track or a stopped player ends the show.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinHandle;

use crate::engine::{Cmd, Engine};
use crate::ma::{unix_now, MaClient, PlayerState};
use crate::media::{base_url, host_of, url_encode, MediaKeys};
use crate::project::Project;

/// How long to wait for the player to start before giving up.
const START_TIMEOUT: Duration = Duration::from_secs(25);

/// The running follow task and the player it follows.
type ActiveShow = (JoinHandle<()>, String);

/// The Music Assistant connection, replaced when Settings change.
#[derive(Default)]
struct Conn {
    client: Option<MaClient>,
    url: String,
    /// (url, token) the client was made with.
    key: Option<(String, String)>,
}

#[derive(Clone)]
pub struct ShowMode {
    pub project: Project,
    pub engine: Engine,
    pub media: MediaKeys,
    pub port: u16,
    conn: Arc<Mutex<Conn>>,
    active: Arc<Mutex<Option<ActiveShow>>>,
    /// Why the last show with music ended early, until someone reads it.
    failure: Arc<Mutex<Option<String>>>,
}

/// Is this player state about the link we asked it to play?
pub fn is_ours(st: &PlayerState, key: &str) -> bool {
    st.uri.as_deref().map(|u| u.contains(key)).unwrap_or(true)
}

/// Timeline position (ms) the lights should be at, given an MA report.
pub fn timeline_ms(st: &PlayerState, now: f64, latency_ms: f64) -> Option<f64> {
    st.position_ms(now).map(|p| p - latency_ms)
}

impl ShowMode {
    pub fn new(
        project: Project,
        engine: Engine,
        ma: Option<MaClient>,
        ma_url: String,
        port: u16,
    ) -> Self {
        Self {
            project,
            engine,
            media: MediaKeys::default(),
            port,
            conn: Arc::new(Mutex::new(Conn {
                client: ma,
                url: ma_url,
                key: None,
            })),
            active: Default::default(),
            failure: Default::default(),
        }
    }

    /// The Music Assistant client, if one is set up.
    pub fn ma(&self) -> Option<MaClient> {
        self.conn.lock().unwrap().client.clone()
    }

    fn ma_url(&self) -> String {
        self.conn.lock().unwrap().url.clone()
    }

    /// Apply the Music Assistant settings: reconnect if the address or token
    /// changed, and pick up the default speaker. No restart needed.
    pub fn configure(&self, cfg: Option<&crate::project::MaSettings>) {
        let mut c = self.conn.lock().unwrap();
        let key = cfg.map(|m| (m.url.clone(), m.token.clone()));
        if key == c.key && c.client.is_some() == cfg.is_some() {
            if let (Some(client), Some(m)) = (&c.client, cfg) {
                client.set_default_player(m.player_id.clone().filter(|p| !p.is_empty()));
            }
            return;
        }
        if let Some(old) = c.client.take() {
            old.close();
        }
        c.client = cfg.map(|m| {
            MaClient::spawn(
                m.url.clone(),
                m.token.clone(),
                m.player_id.clone().filter(|p| !p.is_empty()),
            )
        });
        c.url = cfg.map(|m| m.url.clone()).unwrap_or_default();
        c.key = key;
        tracing::info!(
            configured = cfg.is_some(),
            "Music Assistant connection updated"
        );
    }

    fn client(&self) -> Result<MaClient> {
        self.ma()
            .ok_or_else(|| anyhow!("Music Assistant isn't set up; add its address in Settings"))
    }

    /// Why the last show with music stopped early (taken once).
    pub fn take_failure(&self) -> Option<String> {
        self.failure.lock().unwrap().take()
    }

    pub fn active_player(&self) -> Option<String> {
        self.active.lock().unwrap().as_ref().map(|(_, p)| p.clone())
    }

    /// Public link for a file in the project, valid for this show.
    pub fn link_for(&self, path: std::path::PathBuf) -> Result<String> {
        let file = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| anyhow!("bad audio file name"))?
            .to_string();
        let key = self.media.issue(path);
        let st = self.project.settings()?;
        Ok(format!(
            "{}/media/{key}/{}",
            base_url(
                st.public_url.as_deref(),
                &host_of(&self.ma_url()),
                self.port
            ),
            url_encode(&file)
        ))
    }

    /// Start a sequence with its song on `player`.
    pub async fn start(&self, sequence: &str, player: &str, from_ms: f64) -> Result<()> {
        let ma = self.client()?;
        self.failure.lock().unwrap().take();
        let (p, name) = (self.project.clone(), sequence.to_string());
        let prepared =
            tokio::task::spawn_blocking(move || crate::api::prepare(&p, &name)).await??;
        let audio = prepared
            .audio
            .clone()
            .ok_or_else(|| anyhow!("{sequence} has no song; set its audio file first"))?;
        let path = crate::library::resolve(&self.project.root, &audio)?;
        let url = self.link_for(path)?;
        let key = url
            .split("/media/")
            .nth(1)
            .and_then(|r| r.split('/').next())
            .unwrap_or_default()
            .to_string();
        let latency = self
            .project
            .settings()?
            .audio_latency_ms
            .get(player)
            .copied()
            .unwrap_or(0.0);

        self.stop_task();
        let mut rx = ma.subscribe();
        ma.call(
            "player_queues/play_media",
            json!({"queue_id": player, "media": [url], "option": "replace"}),
        )
        .await
        .context("Music Assistant refused to play the song")?;
        if from_ms > 0.0 {
            // Seeking before playback begins is ignored by some players; try once it's playing (below).
            tracing::debug!(from_ms, "will seek after start");
        }

        let me = self.clone();
        let player_id = player.to_string();
        let seq_name = sequence.to_string();
        let task = tokio::spawn(async move {
            if let Err(e) = me
                .follow(
                    &ma, &mut rx, &player_id, &key, latency, prepared, &seq_name, from_ms,
                )
                .await
            {
                tracing::warn!(error = %e, "show mode ended");
                *me.failure.lock().unwrap() = Some(e.to_string());
                me.engine.send(Cmd::Stop);
            }
            me.active.lock().unwrap().take();
        });
        *self.active.lock().unwrap() = Some((task, player.to_string()));
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn follow(
        &self,
        ma: &MaClient,
        rx: &mut tokio::sync::broadcast::Receiver<PlayerState>,
        player: &str,
        key: &str,
        latency: f64,
        prepared: crate::api::Prepared,
        name: &str,
        from_ms: f64,
    ) -> Result<()> {
        // Wait for our link to start playing.
        let deadline = tokio::time::Instant::now() + START_TIMEOUT;
        let first = loop {
            let ev = tokio::time::timeout_at(deadline, recv(rx))
                .await
                .map_err(|_| {
                    anyhow!(
                        "{player} didn't start playing within {}s",
                        START_TIMEOUT.as_secs()
                    )
                })??;
            if ev.player_id == player && ev.playing() && is_ours(&ev, key) && ev.elapsed_s.is_some()
            {
                break ev;
            }
        };
        if from_ms > 0.0 {
            ma.call(
                "player_queues/seek",
                json!({"queue_id": player, "position": (from_ms / 1000.0).round() as i64}),
            )
            .await
            .ok();
        }
        let start = timeline_ms(&first, unix_now(), latency).unwrap_or(0.0);
        self.engine.send(Cmd::Play {
            name: name.to_string(),
            show: prepared.show,
            devices: prepared.devices,
            from_ms: start,
            audio_latency_ms: 0.0,
            bridge_rates: prepared.bridge_rates,
        });
        self.engine.send(Cmd::Mode {
            mode: "show".into(),
            player: Some(player.to_string()),
        });
        tracing::info!(player, start_ms = start, latency, "show mode anchored");

        let mut paused = false;
        // The engine starts asynchronously: only treat "idle" as the end
        // once it has been seen playing this show.
        let mut seen_playing = false;
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        loop {
            tokio::select! {
                ev = recv(rx) => {
                    let ev = ev?;
                    if ev.player_id != player {
                        continue;
                    }
                    if !is_ours(&ev, key) {
                        bail!("{player} moved on to another track");
                    }
                    match ev.state.as_deref() {
                        Some("playing") => {
                            let Some(t) = timeline_ms(&ev, unix_now(), latency) else { continue };
                            if paused {
                                self.engine.send(Cmd::Resume(t));
                                paused = false;
                            } else {
                                self.engine.send(Cmd::Position(t));
                            }
                        }
                        Some("paused") => {
                            if !paused {
                                self.engine.send(Cmd::Pause);
                                paused = true;
                            }
                        }
                        Some("idle") | Some("off") | Some("stopped") => bail!("{player} stopped"),
                        _ => {}
                    }
                }
                _ = tick.tick() => {
                    let st = self.engine.snapshot();
                    if st.state == "playing" && st.sequence.as_deref() == Some(name) {
                        seen_playing = true;
                    } else if seen_playing && st.state == "idle" {
                        return Ok(()); // finished, or stopped from Marquee
                    }
                }
            }
        }
    }

    fn stop_task(&self) {
        if let Some((t, _)) = self.active.lock().unwrap().take() {
            t.abort();
        }
    }

    /// Stop the lights and, in show mode, the music.
    pub async fn stop(&self) {
        let player = self.active_player();
        self.stop_task();
        self.engine.send(Cmd::Stop);
        if let (Some(p), Some(ma)) = (player, self.ma()) {
            if let Err(e) = ma.call("player_queues/stop", json!({"queue_id": p})).await {
                tracing::warn!(error = %e, "couldn't stop the player");
            }
        }
    }

    /// Seek: in show mode, seek the player (lights follow its report).
    pub async fn seek(&self, ms: f64) -> Result<()> {
        match (self.active_player(), self.ma()) {
            (Some(p), Some(ma)) => {
                ma.call(
                    "player_queues/seek",
                    json!({"queue_id": p, "position": (ms / 1000.0).round() as i64}),
                )
                .await?;
            }
            _ => self.engine.send(Cmd::Seek(ms)),
        }
        Ok(())
    }
}

async fn recv(rx: &mut tokio::sync::broadcast::Receiver<PlayerState>) -> Result<PlayerState> {
    loop {
        match rx.recv().await {
            Ok(v) => return Ok(v),
            Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => bail!("Music Assistant connection closed"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchoring_math() {
        let st = PlayerState {
            player_id: "p".into(),
            state: Some("playing".into()),
            uri: Some("http://h/media/abc/s.mp3".into()),
            elapsed_s: Some(2.0),
            elapsed_updated: Some(100.0),
            received: 100.1,
            ..Default::default()
        };
        assert!(is_ours(&st, "abc"));
        assert!(!is_ours(&st, "zzz"));
        assert_eq!(timeline_ms(&st, 100.5, 120.0), Some(2380.0));
    }
}
