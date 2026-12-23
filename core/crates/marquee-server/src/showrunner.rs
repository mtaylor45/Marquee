//! Scheduled shows. While a time slot is on, play its playlist one sequence
//! after another and stop when the slot ends. A sequence with a song plays
//! it on a Music Assistant speaker (the slot's own, else the default speaker
//! from Settings) with the lights following; without a speaker or a song,
//! the lights play on their own.
//!
//! Failures never stop the show for the night: a speaker that won't play
//! falls back to lights only (music is retried after a few minutes), a
//! sequence that can't be prepared is skipped, and the reason is kept for
//! the show page (`GET /api/schedule/status`).
//!
//! The same runner plays a playlist started by hand from the Show page
//! ("Play now"): it acts as a time slot of its own that outranks the
//! schedule and ends when the playlist has played through (or on Stop).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, NaiveDateTime, Offset, Utc};
use serde::Serialize;

use marquee_model::schedule::PlaylistItem;
use marquee_model::Schedule;

use crate::api::{start_sequence, PlayReq};
use crate::calendar::{current, Site};
use crate::engine::Engine;
use crate::project::{Project, Settings};
use crate::showmode::ShowMode;

const TICK: Duration = Duration::from_secs(2);
/// After a speaker fails, play lights only for this long before trying music again.
const MUSIC_BACKOFF: Duration = Duration::from_secs(10 * 60);
/// After a sequence or playlist problem, wait this long before the next try.
const RETRY: Duration = Duration::from_secs(10);
/// A just-started show may not show up as playing yet.
const STARTING: Duration = Duration::from_secs(4);
/// The pretend time-slot id of a playlist started by hand.
pub const NOW_ID: &str = "now";
/// `paused` value meaning "hold whatever time slot is on" (Stop pressed
/// during a playlist started by hand).
const HOLD_ANY: &str = "*";

/// What the scheduler started and is waiting on.
#[derive(Debug, Clone, Serialize)]
pub struct Running {
    pub schedule: String,
    pub playlist: String,
    pub sequence: String,
    /// Speaker playing the song, or `None` for lights only.
    pub player: Option<String>,
    /// Song number in the playlist (1-based) and how many there are.
    pub position: usize,
    pub total: usize,
    #[serde(skip)]
    key: String,
    #[serde(skip)]
    index: usize,
    #[serde(skip)]
    started: Instant,
    #[serde(skip)]
    seen_playing: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Problem {
    /// Unix time, ms.
    pub at_ms: i64,
    pub message: String,
}

#[derive(Default)]
struct Inner {
    /// Next position per playlist (into `order`).
    cursor: HashMap<String, usize>,
    /// Play order per playlist (shuffled or not).
    order: HashMap<String, Vec<usize>>,
    running: Option<Running>,
    /// Time slot stopped by hand; nothing more plays until it ends.
    paused: Option<String>,
    problem: Option<Problem>,
    retry_at: Option<Instant>,
    music_off_until: Option<Instant>,
    /// A playlist started by hand: (playlist id, speaker; "" = lights only).
    manual: Option<(String, String)>,
}

impl Inner {
    fn report(&mut self, message: String) {
        tracing::warn!(%message, "schedule");
        self.problem = Some(Problem {
            at_ms: chrono::Utc::now().timestamp_millis(),
            message,
        });
    }
}

/// Shared scheduler state: the runner writes it, the API reads it.
#[derive(Clone, Default)]
pub struct Scheduler {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    pub running: Option<Running>,
    pub paused: Option<String>,
    pub problem: Option<Problem>,
}

impl Scheduler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Stop was pressed. If a scheduled show was on, hold the schedule until
    /// its time slot ends (otherwise the next song would start right away).
    /// A playlist started by hand ends, and any time slot on now is held too.
    pub fn stopped_by_hand(&self) {
        let mut g = self.inner.lock().unwrap();
        let manual = g.manual.take().is_some();
        if let Some(r) = g.running.take() {
            tracing::info!(schedule = %r.schedule, "show stopped by hand; holding the schedule until the slot ends");
            g.paused = Some(if r.schedule == NOW_ID {
                HOLD_ANY.into()
            } else {
                r.schedule
            });
        } else if manual {
            g.paused = Some(HOLD_ANY.into());
        }
    }

    /// Stop (the red button) was pressed: like `stopped_by_hand`, and also
    /// hold any time slot that is on even when no song is playing right now
    /// (between songs, or a show that hadn't started yet), so the schedule
    /// doesn't bring the lights straight back. Undone by `resume` or when
    /// the time slot ends.
    pub fn stopped_all(&self) {
        self.stopped_by_hand();
        let mut g = self.inner.lock().unwrap();
        if g.paused.is_none() {
            g.paused = Some(HOLD_ANY.into());
        }
    }

    /// Whether Stop is holding the schedule (resolved to a time slot at the
    /// next tick, or cleared if none is on).
    pub fn holding(&self) -> bool {
        self.inner.lock().unwrap().paused.is_some()
    }

    /// Play a playlist now, from the top, on `player` ("" = lights only).
    /// The caller stops whatever is playing; the runner starts the first song.
    pub fn play_playlist(&self, playlist: &str, player: &str) {
        let mut g = self.inner.lock().unwrap();
        let key = format!("{NOW_ID}/{playlist}");
        g.cursor.remove(&key);
        g.order.remove(&key);
        g.manual = Some((playlist.to_string(), player.to_string()));
        g.running = None; // being replaced on purpose, not a failure
        g.paused = None;
        g.retry_at = None;
        tracing::info!(%playlist, %player, "playlist started by hand");
    }

    /// Something else was played by hand: a playlist started by hand ends.
    pub fn cancel_manual(&self) {
        let mut g = self.inner.lock().unwrap();
        if g.manual.take().is_some() && g.running.as_ref().is_some_and(|r| r.schedule == NOW_ID) {
            g.running = None;
        }
    }

    /// Skip to the next song of whatever playlist is playing. The caller
    /// stops the current song; the runner starts the next one.
    pub fn skip(&self) -> bool {
        let mut g = self.inner.lock().unwrap();
        g.retry_at = None;
        g.running.take().is_some()
    }

    /// Undo `stopped_by_hand`: the schedule carries on at its next tick.
    pub fn resume(&self) {
        let mut g = self.inner.lock().unwrap();
        g.paused = None;
        g.retry_at = None;
        g.music_off_until = None;
    }

    /// The song the running playlist plays next, if it's known: `None` at
    /// the end of a playlist that doesn't repeat (or reshuffles).
    pub fn peek_next(&self, playlists: &[marquee_model::Playlist]) -> Option<String> {
        let g = self.inner.lock().unwrap();
        let r = g.running.as_ref()?;
        let pl = playlists.iter().find(|p| p.id == r.playlist)?;
        let items: Vec<&str> = pl
            .items
            .iter()
            .filter_map(|i| match i {
                PlaylistItem::Sequence { name } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        let order = g.order.get(&r.key)?;
        if order.len() != items.len() {
            return None;
        }
        let mut pos = *g.cursor.get(&r.key)?;
        if pos >= items.len() {
            if !pl.repeat || pl.shuffle {
                return None;
            }
            pos = 0;
        }
        items.get(*order.get(pos)?).map(|s| s.to_string())
    }

    pub fn snapshot(&self) -> Snapshot {
        let g = self.inner.lock().unwrap();
        Snapshot {
            running: g.running.clone(),
            paused: g.paused.clone(),
            problem: g.problem.clone(),
        }
    }
}

/// The time zone set in Settings, if it names a real one.
pub fn configured_zone(st: &Settings) -> Option<chrono_tz::Tz> {
    st.time_zone
        .as_deref()
        .map(str::trim)
        .filter(|z| !z.is_empty())
        .and_then(|z| z.parse().ok())
}

/// Local wall-clock time and the site for schedule maths.
pub fn local_now(st: &Settings) -> (NaiveDateTime, Site) {
    local_at(st, Utc::now())
}

/// [`local_now`] for a given instant.
pub fn local_at(st: &Settings, utc: DateTime<Utc>) -> (NaiveDateTime, Site) {
    let (naive, offset) = if let Some(tz) = configured_zone(st) {
        let t = utc.with_timezone(&tz);
        (t.naive_local(), t.offset().fix().local_minus_utc() / 60)
    } else if st.use_local_tz {
        let t = utc.with_timezone(&Local);
        (t.naive_local(), t.offset().fix().local_minus_utc() / 60)
    } else {
        let off = st.utc_offset_min;
        (utc.naive_utc() + chrono::Duration::minutes(off as i64), off)
    };
    (
        naive,
        Site {
            lat: st.latitude,
            lon: st.longitude,
            utc_offset_min: offset,
        },
    )
}

/// The time zone schedules run in, for display: the one set in Settings,
/// else the server's.
pub fn time_zone_name(st: &Settings) -> Option<String> {
    configured_zone(st)
        .map(|z| z.name().to_string())
        .or_else(host_time_zone)
}

/// True when the server runs on UTC, which is rarely what a show wants.
pub fn host_is_utc() -> bool {
    Local::now().offset().fix().local_minus_utc() == 0
}

/// The server's own time zone name ("Etc/UTC", "America/New_York").
pub fn host_time_zone() -> Option<String> {
    if let Ok(tz) = std::env::var("TZ") {
        let tz = tz.trim_start_matches(':').to_string();
        if !tz.is_empty() {
            return Some(tz);
        }
    }
    if let Ok(s) = std::fs::read_to_string("/etc/timezone") {
        let s = s.trim().to_string();
        if !s.is_empty() {
            return Some(s);
        }
    }
    std::fs::read_link("/etc/localtime").ok().and_then(|p| {
        let s = p.to_string_lossy().to_string();
        s.split("zoneinfo/").nth(1).map(String::from)
    })
}

/// The speaker for a time slot: its own choice, else the default speaker.
/// `""` on the slot means lights only.
pub fn slot_player(s: &Schedule, st: &Settings) -> Option<String> {
    match s.player.as_deref() {
        Some("") => None,
        Some(p) => Some(p.to_string()),
        None => st
            .music_assistant
            .as_ref()
            .and_then(|m| m.player_id.clone())
            .filter(|p| !p.is_empty()),
    }
}

fn shuffled(n: usize) -> Vec<usize> {
    let mut v: Vec<usize> = (0..n).collect();
    let mut x = (chrono::Utc::now().timestamp_nanos_opt().unwrap_or(1) as u64) | 1;
    for i in (1..n).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.swap(i, (x % (i as u64 + 1)) as usize);
    }
    v
}

pub async fn run(project: Project, engine: Engine, show: ShowMode, sched: Scheduler) {
    let mut tick = tokio::time::interval(TICK);
    loop {
        tick.tick().await;
        step(&project, &engine, &show, &sched).await;
    }
}

/// Stop what's playing, wait for the lights to stop, then let the runner
/// start the next thing right away (Play now on a playlist, Skip).
pub async fn stop_then_step(
    project: &Project,
    engine: &Engine,
    show: &ShowMode,
    sched: &Scheduler,
) {
    show.stop().await;
    for _ in 0..50 {
        if engine.snapshot().state == "idle" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    step(project, engine, show, sched).await;
}

enum Next {
    Nothing,
    Stop,
    Play {
        schedule: String,
        playlist: String,
        key: String,
        index: usize,
        total: usize,
        sequence: String,
        player: Option<String>,
    },
}

/// One scheduler decision. Public for tests.
pub async fn step(project: &Project, engine: &Engine, show: &ShowMode, sched: &Scheduler) {
    let next = decide(project, engine, show, sched);
    match next {
        Next::Nothing => {}
        Next::Stop => show.stop().await,
        Next::Play {
            schedule,
            playlist,
            key,
            index,
            total,
            sequence,
            player,
        } => {
            let mut used_player = None;
            if let Some(p) = player {
                match show.start(&sequence, &p, 0.0).await {
                    Ok(()) => used_player = Some(p),
                    Err(e) => {
                        let mut g = sched.inner.lock().unwrap();
                        g.report(format!(
                            "Couldn't play “{sequence}” on {p}: {e}. Playing the lights without music for now."
                        ));
                        g.music_off_until = Some(Instant::now() + MUSIC_BACKOFF);
                    }
                }
            }
            if used_player.is_none() {
                let r = PlayReq {
                    sequence: sequence.clone(),
                    from_ms: 0.0,
                    player: None,
                };
                let (p, e) = (project.clone(), engine.clone());
                let res = tokio::task::spawn_blocking(move || start_sequence(&p, &e, &r)).await;
                let err = match res {
                    Ok(Ok(())) => None,
                    Ok(Err(e)) => Some(e.to_string()),
                    Err(e) => Some(e.to_string()),
                };
                if let Some(err) = err {
                    let mut g = sched.inner.lock().unwrap();
                    g.report(format!("Skipped “{sequence}”: {err}"));
                    g.cursor.insert(key, index + 1);
                    g.retry_at = Some(Instant::now() + RETRY);
                    return;
                }
            }
            tracing::info!(%schedule, %playlist, %sequence, player = ?used_player, "scheduled show: playing");
            let mut g = sched.inner.lock().unwrap();
            g.cursor.insert(key.clone(), index + 1);
            g.running = Some(Running {
                schedule,
                playlist,
                sequence,
                player: used_player,
                position: index + 1,
                total,
                key,
                index,
                started: Instant::now(),
                seen_playing: false,
            });
        }
    }
}

fn decide(project: &Project, engine: &Engine, show: &ShowMode, sched: &Scheduler) -> Next {
    let mut g = sched.inner.lock().unwrap();
    let (st, scheds, playlists) =
        match (project.settings(), project.schedules(), project.playlists()) {
            (Ok(a), Ok(b), Ok(c)) => (a, b, c),
            (a, b, c) => {
                let e = [a.err(), b.err(), c.err()].into_iter().flatten().next();
                let msg = format!(
                    "Couldn't read the schedule: {}",
                    e.map(|e| e.to_string()).unwrap_or_default()
                );
                if g.problem.as_ref().map(|p| p.message != msg).unwrap_or(true) {
                    g.report(msg);
                }
                return Next::Nothing;
            }
        };
    let (now, site) = local_now(&st);
    let scheduled = current(&scheds, now, site).cloned();
    // Stop during a playlist started by hand holds the slot that's on now.
    if g.paused.as_deref() == Some(HOLD_ANY) {
        match &scheduled {
            Some(s) => g.paused = Some(s.id.clone()),
            None => g.paused = None,
        }
    }
    // A playlist started by hand outranks the schedule.
    let slot = match &g.manual {
        Some((pl, player)) => Some(Schedule {
            id: NOW_ID.into(),
            playlist: pl.clone(),
            rrule: String::new(),
            start: marquee_model::schedule::TimeAnchor::Clock {
                hhmm: "00:00".into(),
            },
            end: marquee_model::schedule::TimeAnchor::Clock {
                hhmm: "00:00".into(),
            },
            priority: i32::MAX,
            curfew: None,
            enabled: true,
            player: Some(player.clone()),
        }),
        None => scheduled,
    };
    let eng = engine.snapshot();

    // Follow what we started.
    if let Some(r) = g.running.as_mut() {
        if eng.state == "playing" && eng.sequence.as_deref() == Some(r.sequence.as_str()) {
            r.seen_playing = true;
        }
    }
    let starting = g
        .running
        .as_ref()
        .map(|r| !r.seen_playing && r.started.elapsed() < STARTING)
        .unwrap_or(false);
    let busy = eng.state != "idle" || show.active_player().is_some() || starting;

    let Some(slot) = slot else {
        g.paused = None;
        if g.running.take().is_some() && busy {
            tracing::info!("time slot over; stopping the show");
            return Next::Stop;
        }
        return Next::Nothing;
    };

    if g.paused.as_deref() == Some(slot.id.as_str()) {
        return Next::Nothing;
    }
    g.paused = None;

    // A higher-priority slot took over from the one we were playing.
    if let Some(r) = &g.running {
        if r.schedule != slot.id && busy {
            g.running = None;
            return Next::Stop;
        }
    }
    if busy {
        return Next::Nothing; // our song, or someone playing by hand
    }

    // The last thing we started has ended. If it never got going, say why.
    if let Some(r) = g.running.take() {
        if r.seen_playing {
            g.problem = None;
        } else if let Some(p) = &r.player {
            let why = show
                .take_failure()
                .unwrap_or_else(|| "it didn't start".into());
            g.report(format!(
                "“{}” didn't play on {p}: {why}. Playing the lights without music for now.",
                r.sequence
            ));
            g.music_off_until = Some(Instant::now() + MUSIC_BACKOFF);
            g.cursor.insert(r.key.clone(), r.index); // same song again, lights only
        } else {
            g.report(format!("“{}” stopped before it started.", r.sequence));
            g.retry_at = Some(Instant::now() + RETRY);
        }
    }
    if g.retry_at.map(|t| Instant::now() < t).unwrap_or(false) {
        return Next::Nothing;
    }
    g.retry_at = None;

    let manual = slot.id == NOW_ID;
    let Some(pl) = playlists.iter().find(|p| p.id == slot.playlist) else {
        g.report(format!(
            "A time slot plays a playlist that no longer exists ({}).",
            slot.playlist
        ));
        if manual {
            g.manual = None;
        } else {
            g.retry_at = Some(Instant::now() + Duration::from_secs(60));
        }
        return Next::Nothing;
    };
    let items: Vec<&str> = pl
        .items
        .iter()
        .filter_map(|i| match i {
            PlaylistItem::Sequence { name } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    if items.is_empty() {
        g.report(format!(
            "The playlist “{}” has no sequences in it.",
            pl.name
        ));
        if manual {
            g.manual = None;
        } else {
            g.retry_at = Some(Instant::now() + Duration::from_secs(60));
        }
        return Next::Nothing;
    }
    // Each time slot (and Play now) keeps its own place in a playlist.
    let key = format!("{}/{}", slot.id, pl.id);

    let order_ok = g
        .order
        .get(&key)
        .map(|o| o.len() == items.len())
        .unwrap_or(false);
    if !order_ok {
        let o = if pl.shuffle {
            shuffled(items.len())
        } else {
            (0..items.len()).collect()
        };
        g.order.insert(key.clone(), o);
        g.cursor.insert(key.clone(), 0);
    }
    let mut pos = *g.cursor.get(&key).unwrap_or(&0);
    if pos >= items.len() {
        if !pl.repeat {
            if manual {
                tracing::info!(playlist = %pl.id, "playlist played through");
                g.manual = None;
                g.cursor.remove(&key);
            }
            return Next::Nothing; // played through once; wait for the slot to end
        }
        pos = 0;
        if pl.shuffle {
            g.order.insert(key.clone(), shuffled(items.len()));
        }
    }
    let sequence = items[g.order[&key][pos]].to_string();

    let music_ok = g
        .music_off_until
        .map(|t| Instant::now() >= t)
        .unwrap_or(true);
    if music_ok {
        g.music_off_until = None;
    }
    let player = slot_player(&slot, &st)
        .filter(|_| music_ok && show.ma().is_some())
        .filter(|_| {
            project
                .sequence(&sequence)
                .map(|s| s.audio.is_some())
                .unwrap_or(false)
        });

    Next::Play {
        schedule: slot.id.clone(),
        playlist: pl.id.clone(),
        key,
        index: pos,
        total: items.len(),
        sequence,
        player,
    }
}

#[cfg(test)]
mod tz_tests {
    use super::*;
    use crate::calendar::{active, anchor_minutes};
    use chrono::TimeZone;
    use marquee_model::schedule::TimeAnchor;

    fn settings(zone: Option<&str>) -> Settings {
        Settings {
            latitude: 39.1323,
            longitude: -77.708,
            time_zone: zone.map(String::from),
            ..Settings::default()
        }
    }

    #[test]
    fn stop_holds_the_schedule_even_between_songs() {
        let s = Scheduler::new();
        // Nothing running (between songs): stopped_by_hand alone wouldn't hold.
        s.stopped_by_hand();
        assert!(!s.holding());
        s.stopped_all();
        assert!(s.holding());
        s.resume();
        assert!(!s.holding());
    }

    #[test]
    fn configured_zone_wins_and_follows_daylight_saving() {
        let st = settings(Some("America/New_York"));
        // 23:00 UTC in December is 18:00 Eastern Standard Time.
        let (t, site) = local_at(&st, Utc.with_ymd_and_hms(2026, 12, 11, 23, 0, 0).unwrap());
        assert_eq!(t.format("%Y-%m-%d %H:%M").to_string(), "2026-12-11 18:00");
        assert_eq!(site.utc_offset_min, -300);
        // 22:00 UTC in July is 18:00 Eastern Daylight Time.
        let (t, site) = local_at(&st, Utc.with_ymd_and_hms(2026, 7, 4, 22, 0, 0).unwrap());
        assert_eq!(t.format("%H:%M").to_string(), "18:00");
        assert_eq!(site.utc_offset_min, -240);
        assert_eq!(time_zone_name(&st).as_deref(), Some("America/New_York"));
    }

    #[test]
    fn unknown_or_blank_zone_falls_back() {
        assert!(configured_zone(&settings(Some("Mars/Olympus"))).is_none());
        assert!(configured_zone(&settings(Some("  "))).is_none());
        let mut st = settings(None);
        st.use_local_tz = false;
        st.utc_offset_min = -300;
        let (t, _) = local_at(&st, Utc.with_ymd_and_hms(2026, 12, 11, 23, 0, 0).unwrap());
        assert_eq!(t.format("%H:%M").to_string(), "18:00");
    }

    #[test]
    fn evening_show_runs_at_eastern_clock_time() {
        let st = settings(Some("America/New_York"));
        let sched = Schedule {
            id: "s".into(),
            playlist: "p".into(),
            rrule: "FREQ=DAILY".into(),
            start: TimeAnchor::Clock {
                hhmm: "18:00".into(),
            },
            end: TimeAnchor::Clock {
                hhmm: "22:00".into(),
            },
            priority: 0,
            curfew: None,
            enabled: true,
            player: None,
        };
        // 18:30 Eastern (23:30 UTC): on. 18:30 UTC (13:30 Eastern): off.
        let (t, site) = local_at(&st, Utc.with_ymd_and_hms(2026, 12, 11, 23, 30, 0).unwrap());
        assert!(active(&sched, t, site));
        let (t, site) = local_at(&st, Utc.with_ymd_and_hms(2026, 12, 11, 18, 30, 0).unwrap());
        assert!(!active(&sched, t, site));
        // Sunset at 39.13 N, 77.71 W in mid-December is about 16:45 Eastern.
        let sunset = anchor_minutes(&TimeAnchor::Sunset { offset_min: 0 }, t.date(), site).unwrap();
        assert!(
            (16.0 * 60.0..17.25 * 60.0).contains(&sunset),
            "sunset {sunset}"
        );
    }
}
