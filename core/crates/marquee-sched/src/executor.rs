use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use marquee_model::{Device, Rgb};
use marquee_render::DeviceProgram;

use crate::bucket::TokenBucket;

/// What a driver is asked to do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OutputCommand {
    Frame {
        cells: Vec<Rgb>,
    },
    Keyframe {
        cells: Vec<Rgb>,
        transition_ms: u32,
    },
    Cue {
        level: u8,
        preset: Option<u32>,
        color: Rgb,
    },
    Blackout,
}

/// A command with its ideal send time and the timeline time it represents.
#[derive(Debug, Clone, PartialEq)]
pub struct PlannedSend {
    pub device: String,
    /// Timeline time the light should *show* this.
    pub show_ms: f64,
    /// Timeline time at which to send (show − latency − transition).
    pub send_ms: f64,
    pub cmd: OutputCommand,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SendRecord {
    pub device: String,
    pub show_ms: f64,
    pub planned_ms: f64,
    pub actual_ms: f64,
    /// Number of older commands this one replaced (latest-wins).
    pub replaced: u32,
}

/// Driver-facing output. Implementations must not block for long: UDP
/// drivers send immediately, slow transports hand off to their own task.
pub trait Sink: Send {
    fn send(&mut self, device: &str, cmd: &OutputCommand) -> Result<(), String>;
}

struct DeviceQueue {
    events: Vec<PlannedSend>,
    next: usize,
    /// Due but not yet sent (rate-limited); latest-wins slot.
    pending: Option<PlannedSend>,
    replaced: u32,
    bucket: TokenBucket,
    bridge: Option<String>,
}

/// Deterministic, step-driven executor. A runtime loop calls [`Executor::tick`]
/// with the current timeline position; tests call it with simulated time.
pub struct Executor {
    queues: BTreeMap<String, DeviceQueue>,
    bridges: HashMap<String, TokenBucket>,
    pub log: Vec<SendRecord>,
    pub errors: Vec<(String, String)>,
    keep_log: bool,
}

/// Build the send plan for one device.
pub fn plan_device(d: &Device, program: &DeviceProgram) -> Vec<PlannedSend> {
    let latency = d.timing.total_latency_ms() as f64;
    let mut out: Vec<PlannedSend> = match program {
        DeviceProgram::Frames { frames } => frames
            .iter()
            .map(|(t, c)| PlannedSend {
                device: d.id.clone(),
                show_ms: *t as f64,
                send_ms: *t as f64 - latency,
                cmd: OutputCommand::Frame { cells: c.clone() },
            })
            .collect(),
        DeviceProgram::Keyframes { keyframes } => keyframes
            .iter()
            .map(|k| PlannedSend {
                device: d.id.clone(),
                show_ms: k.t_ms as f64,
                // The native fade *ends* on the keyframe time.
                send_ms: k.t_ms as f64 - k.transition_ms as f64 - latency,
                cmd: OutputCommand::Keyframe {
                    cells: k.cells.clone(),
                    transition_ms: k.transition_ms,
                },
            })
            .collect(),
        DeviceProgram::Cues { cues } => cues
            .iter()
            .map(|c| PlannedSend {
                device: d.id.clone(),
                show_ms: c.t_ms as f64,
                send_ms: c.t_ms as f64 - latency,
                cmd: OutputCommand::Cue {
                    level: c.level,
                    preset: c.preset,
                    color: c.color,
                },
            })
            .collect(),
    };
    out.sort_by(|a, b| a.send_ms.partial_cmp(&b.send_ms).unwrap());
    out
}

impl Executor {
    /// `bridge_rates`: shared budgets, e.g. `{"hue-bridge-1": 10.0}`.
    pub fn new(
        devices: &[Device],
        programs: &BTreeMap<String, DeviceProgram>,
        bridge_rates: &HashMap<String, f64>,
    ) -> Self {
        let mut queues = BTreeMap::new();
        for d in devices.iter().filter(|d| d.enabled) {
            let Some(p) = programs.get(&d.id) else {
                continue;
            };
            queues.insert(
                d.id.clone(),
                DeviceQueue {
                    events: plan_device(d, p),
                    next: 0,
                    pending: None,
                    replaced: 0,
                    bucket: TokenBucket::new(d.timing.max_rate_hz as f64, 1.0),
                    bridge: d.timing.bridge_id.clone(),
                },
            );
        }
        let bridges = bridge_rates
            .iter()
            .map(|(k, r)| (k.clone(), TokenBucket::new(*r, 1.0)))
            .collect();
        Self {
            queues,
            bridges,
            log: vec![],
            errors: vec![],
            keep_log: true,
        }
    }

    pub fn set_logging(&mut self, on: bool) {
        self.keep_log = on;
    }

    /// Skip everything before `pos_ms` (seek / late start).
    pub fn seek(&mut self, pos_ms: f64) {
        for q in self.queues.values_mut() {
            q.next = q.events.partition_point(|e| e.send_ms < pos_ms);
            // Re-establish state: the last event before the seek point becomes pending.
            q.pending = q.next.checked_sub(1).map(|i| q.events[i].clone());
        }
    }

    /// Earliest timeline time at which something may need doing.
    pub fn next_due_ms(&self) -> Option<f64> {
        self.queues
            .values()
            .filter_map(|q| {
                if q.pending.is_some() {
                    Some(f64::MIN)
                } else {
                    q.events.get(q.next).map(|e| e.send_ms)
                }
            })
            .min_by(|a, b| a.partial_cmp(b).unwrap())
    }

    pub fn finished(&self) -> bool {
        self.queues
            .values()
            .all(|q| q.pending.is_none() && q.next >= q.events.len())
    }

    /// Advance to timeline position `now_ms`, sending whatever is due and allowed.
    pub fn tick(&mut self, now_ms: f64, sink: &mut dyn Sink) -> usize {
        let mut sent = 0;
        for (id, q) in self.queues.iter_mut() {
            // Latest-wins: collapse all due events into the pending slot.
            while let Some(e) = q.events.get(q.next) {
                if e.send_ms > now_ms {
                    break;
                }
                if q.pending.is_some() {
                    q.replaced += 1;
                }
                q.pending = Some(e.clone());
                q.next += 1;
            }
            let Some(p) = &q.pending else { continue };
            if !q.bucket.ready(now_ms) {
                continue;
            }
            if let Some(b) = &q.bridge {
                if let Some(bb) = self.bridges.get_mut(b) {
                    if !bb.take(now_ms) {
                        continue;
                    }
                }
            }
            q.bucket.take(now_ms);
            if let Err(err) = sink.send(id, &p.cmd) {
                self.errors.push((id.clone(), err));
            }
            if self.keep_log {
                self.log.push(SendRecord {
                    device: id.clone(),
                    show_ms: p.show_ms,
                    planned_ms: p.send_ms,
                    actual_ms: now_ms,
                    replaced: q.replaced,
                });
            }
            q.replaced = 0;
            q.pending = None;
            sent += 1;
        }
        sent
    }

    /// Blackout every device (emergency stop).
    pub fn blackout(&mut self, sink: &mut dyn Sink) {
        for (id, q) in self.queues.iter_mut() {
            q.pending = None;
            q.next = q.events.len();
            let _ = sink.send(id, &OutputCommand::Blackout);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use marquee_model::{Capability, Tier, TimingProfile};
    use marquee_render::Keyframe;

    #[derive(Default)]
    struct Rec(Vec<(String, OutputCommand)>);
    impl Sink for Rec {
        fn send(&mut self, d: &str, c: &OutputCommand) -> Result<(), String> {
            self.0.push((d.into(), c.clone()));
            Ok(())
        }
    }

    fn dev(id: &str, rate: f32, latency: f32, bridge: Option<&str>) -> Device {
        let mut t = TimingProfile::estimate(rate, latency);
        t.bridge_id = bridge.map(Into::into);
        Device {
            id: id.into(),
            name: id.into(),
            driver: "sim".into(),
            address: "".into(),
            capabilities: vec![Capability::Rgb],
            tier: Tier::T2,
            timing: t,
            model: None,
            enabled: true,
            config: serde_json::Value::Null,
        }
    }

    fn frames(n: u32, step: u32) -> DeviceProgram {
        DeviceProgram::Frames {
            frames: (0..n)
                .map(|i| (i * step, vec![Rgb::new(i as u8, 0, 0)]))
                .collect(),
        }
    }

    fn run(ex: &mut Executor, until: f64, sink: &mut Rec) {
        let mut t = -3000.0;
        while t <= until {
            ex.tick(t, sink);
            t += 1.0;
        }
    }

    #[test]
    fn sends_early_by_latency() {
        let devices = vec![
            dev("slow", 50.0, 1500.0, None),
            dev("fast", 50.0, 10.0, None),
        ];
        let mut progs = BTreeMap::new();
        progs.insert("slow".into(), frames(5, 100));
        progs.insert("fast".into(), frames(5, 100));
        let mut ex = Executor::new(&devices, &progs, &HashMap::new());
        let mut s = Rec::default();
        run(&mut ex, 500.0, &mut s);
        let slow: Vec<_> = ex.log.iter().filter(|r| r.device == "slow").collect();
        assert_eq!(slow[1].actual_ms, 100.0 - 1500.0);
        let fast: Vec<_> = ex.log.iter().filter(|r| r.device == "fast").collect();
        assert_eq!(fast[1].actual_ms, 90.0);
    }

    #[test]
    fn latest_wins_under_rate_limit() {
        // 40 fps program to a 10 Hz device: never more than ~10 sends/s,
        // never sends a stale frame when a newer one is due.
        let devices = vec![dev("bulb", 10.0, 0.0, None)];
        let mut progs = BTreeMap::new();
        progs.insert("bulb".into(), frames(40, 25));
        let mut ex = Executor::new(&devices, &progs, &HashMap::new());
        let mut s = Rec::default();
        run(&mut ex, 1000.0, &mut s);
        assert!(s.0.len() <= 11, "{}", s.0.len());
        assert!(ex.log.iter().skip(1).all(|r| r.replaced >= 1));
        // Final state is the last frame.
        assert_eq!(
            s.0.last().unwrap().1,
            OutputCommand::Frame {
                cells: vec![Rgb::new(39, 0, 0)]
            }
        );
    }

    #[test]
    fn shared_bridge_budget() {
        let devices: Vec<_> = (0..4)
            .map(|i| dev(&format!("hue{i}"), 10.0, 0.0, Some("bridge")))
            .collect();
        let mut progs = BTreeMap::new();
        for d in &devices {
            progs.insert(d.id.clone(), frames(20, 50));
        }
        let mut rates = HashMap::new();
        rates.insert("bridge".to_string(), 10.0);
        let mut ex = Executor::new(&devices, &progs, &rates);
        let mut s = Rec::default();
        run(&mut ex, 1000.0, &mut s);
        assert!(s.0.len() <= 12, "bridge budget exceeded: {}", s.0.len());
    }

    #[test]
    fn keyframe_send_includes_transition() {
        let devices = [dev("z", 2.0, 100.0, None)];
        let mut progs: BTreeMap<String, DeviceProgram> = BTreeMap::new();
        progs.insert(
            "z".into(),
            DeviceProgram::Keyframes {
                keyframes: vec![Keyframe {
                    t_ms: 2000,
                    cells: vec![Rgb::WHITE],
                    transition_ms: 1000,
                }],
            },
        );
        let plan = plan_device(&devices[0], &progs["z"]);
        assert_eq!(plan[0].send_ms, 900.0);
    }

    #[test]
    fn seek_restores_state() {
        let devices = vec![dev("d", 50.0, 0.0, None)];
        let mut progs = BTreeMap::new();
        progs.insert("d".into(), frames(10, 100));
        let mut ex = Executor::new(&devices, &progs, &HashMap::new());
        ex.seek(550.0);
        let mut s = Rec::default();
        ex.tick(550.0, &mut s);
        assert_eq!(
            s.0[0].1,
            OutputCommand::Frame {
                cells: vec![Rgb::new(5, 0, 0)]
            }
        );
    }
}
