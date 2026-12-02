//! Playback engine: a dedicated thread owns the scheduler's [`Executor`] and
//! the driver host, so output timing never waits on the async runtime.

use std::collections::BTreeMap;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;

use marquee_model::{Device, Rgb};
use marquee_render::RenderedShow;
use marquee_sched::{Executor, OutputCommand, Sink, TimelineClock};

pub type SinkFactory = Arc<dyn Fn(&[Device]) -> Box<dyn Sink> + Send + Sync>;

pub enum Cmd {
    Play {
        name: String,
        show: RenderedShow,
        devices: Vec<Device>,
        from_ms: f64,
        audio_latency_ms: f64,
        bridge_rates: std::collections::HashMap<String, f64>,
    },
    Stop,
    Seek(f64),
    /// External position report (Music Assistant elapsed time), in ms.
    Position(f64),
    /// Freeze the timeline (audio paused); lights hold their last state.
    Pause,
    /// Continue from this timeline position.
    Resume(f64),
    /// Label the current show (`lights` or `show`, and the audio player).
    Mode {
        mode: String,
        player: Option<String>,
    },
    Blackout,
    /// Send one command immediately (calibration step, test pattern).
    Direct {
        devices: Vec<Device>,
        device: String,
        cmd: OutputCommand,
        reply: Sender<Result<f64, String>>,
    },
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Status {
    pub state: String,
    pub sequence: Option<String>,
    pub position_ms: f64,
    pub duration_ms: f64,
    pub sent: u64,
    /// `lights` (timeline only) or `show` (synced to a Music Assistant player).
    pub mode: Option<String>,
    pub player: Option<String>,
    pub paused: bool,
    pub errors: Vec<(String, String)>,
    /// Last colour(s) sent per device — feeds the live preview.
    pub live: BTreeMap<String, Vec<Rgb>>,
}

#[derive(Clone)]
pub struct Engine {
    tx: Sender<Cmd>,
    pub status: Arc<Mutex<Status>>,
    pub epoch: Instant,
}

/// Wraps the real sink to mirror output into the live preview.
struct Tap<'a> {
    inner: &'a mut dyn Sink,
    live: &'a mut BTreeMap<String, Vec<Rgb>>,
}

impl Sink for Tap<'_> {
    fn send(&mut self, device: &str, cmd: &OutputCommand) -> Result<(), String> {
        let cells = match cmd {
            OutputCommand::Frame { cells } | OutputCommand::Keyframe { cells, .. } => cells.clone(),
            OutputCommand::Cue { level, color, .. } => vec![color.scale(*level as f32 / 100.0)],
            OutputCommand::Blackout => vec![Rgb::BLACK],
        };
        self.live.insert(device.to_string(), cells);
        self.inner.send(device, cmd)
    }
}

impl Engine {
    pub fn start(factory: SinkFactory) -> Self {
        let (tx, rx) = channel();
        let status = Arc::new(Mutex::new(Status {
            state: "idle".into(),
            ..Default::default()
        }));
        let epoch = Instant::now();
        let st = status.clone();
        thread::Builder::new()
            .name("marquee-output".into())
            .spawn(move || run(rx, st, factory, epoch))
            .expect("spawn output thread");
        Self { tx, status, epoch }
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    pub fn snapshot(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    /// Server monotonic time in ms (shared with the calibration clock sync).
    pub fn now_ms(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64() * 1000.0
    }
}

struct Playing {
    name: String,
    ex: Executor,
    sink: Box<dyn Sink>,
    clock: TimelineClock,
    duration_ms: f64,
}

fn run(rx: Receiver<Cmd>, status: Arc<Mutex<Status>>, factory: SinkFactory, epoch: Instant) {
    let mut playing: Option<Playing> = None;
    let mut live = BTreeMap::new();
    let mut sent_total = 0u64;
    loop {
        let wait = match &playing {
            None => Duration::from_millis(250),
            Some(p) => {
                let pos = p.clock.position_ms();
                let due = p.ex.next_due_ms().unwrap_or(pos + 50.0);
                Duration::from_secs_f64(((due - pos).clamp(0.0, 20.0)) / 1000.0)
            }
        };
        match rx.recv_timeout(wait) {
            Ok(Cmd::Play {
                name,
                show,
                devices,
                from_ms,
                audio_latency_ms,
                bridge_rates,
            }) => {
                if let Some(mut p) = playing.take() {
                    p.ex.blackout(p.sink.as_mut());
                }
                let mut ex = Executor::new(&devices, &show.programs, &bridge_rates);
                ex.set_logging(false);
                let mut clock = TimelineClock::new();
                clock.start(
                    Instant::now(),
                    Duration::from_secs_f64(audio_latency_ms.max(0.0) / 1000.0),
                    from_ms,
                );
                // Devices with large latency need sends *before* timeline 0;
                // anything already late is collapsed by latest-wins.
                ex.seek(from_ms - 5_000.0);
                let duration_ms = show.frame_count as f64 * show.frame_ms as f64;
                playing = Some(Playing {
                    name,
                    ex,
                    sink: factory(&devices),
                    clock,
                    duration_ms,
                });
            }
            Ok(Cmd::Stop) => {
                if let Some(mut p) = playing.take() {
                    p.ex.blackout(&mut Tap {
                        inner: p.sink.as_mut(),
                        live: &mut live,
                    });
                }
            }
            Ok(Cmd::Blackout) => {
                if let Some(mut p) = playing.take() {
                    p.ex.blackout(&mut Tap {
                        inner: p.sink.as_mut(),
                        live: &mut live,
                    });
                }
                for v in live.values_mut() {
                    *v = vec![Rgb::BLACK];
                }
            }
            Ok(Cmd::Seek(ms)) => {
                if let Some(p) = playing.as_mut() {
                    p.clock.seek(ms);
                    p.ex.seek(ms);
                }
            }
            Ok(Cmd::Pause) => {
                if let Some(p) = playing.as_mut() {
                    p.clock.pause();
                }
            }
            Ok(Cmd::Resume(ms)) => {
                if let Some(p) = playing.as_mut() {
                    p.clock.start(Instant::now(), Duration::ZERO, ms);
                    p.ex.seek(ms);
                }
            }
            Ok(Cmd::Mode { mode, player }) => {
                let mut st = status.lock().unwrap();
                st.mode = Some(mode);
                st.player = player;
            }
            Ok(Cmd::Position(ms)) => {
                if let Some(p) = playing.as_mut() {
                    let before = p.clock.position_ms();
                    p.clock.report_position(ms, 750.0);
                    if (ms - before).abs() > 750.0 {
                        p.ex.seek(ms);
                    }
                }
            }
            Ok(Cmd::Direct {
                devices,
                device,
                cmd,
                reply,
            }) => {
                let mut sink = factory(&devices);
                let r = sink.send(&device, &cmd);
                let t = epoch.elapsed().as_secs_f64() * 1000.0;
                let _ = reply.send(r.map(|_| t));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let mut st = status.lock().unwrap();
        if let Some(p) = playing.as_mut() {
            let pos = p.clock.position_ms();
            let n = p.ex.tick(
                pos,
                &mut Tap {
                    inner: p.sink.as_mut(),
                    live: &mut live,
                },
            );
            sent_total += n as u64;
            st.state = "playing".into();
            st.paused = !p.clock.is_playing();
            st.sequence = Some(p.name.clone());
            st.position_ms = pos;
            st.duration_ms = p.duration_ms;
            if !p.ex.errors.is_empty() {
                st.errors.append(&mut p.ex.errors);
                let len = st.errors.len();
                if len > 50 {
                    st.errors.drain(..len - 50);
                }
            }
            if p.ex.finished() && pos > p.duration_ms {
                playing = None;
                st.state = "idle".into();
            }
        } else {
            st.state = "idle".into();
            st.paused = false;
            st.mode = None;
            st.player = None;
        }
        st.sent = sent_total;
        st.live = live.clone();
    }
}
