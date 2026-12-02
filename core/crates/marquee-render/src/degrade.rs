//! Degradation compiler: compiles a device's rendered cell series into what
//! its tier can actually do.
//!
//! * T0/T1 — full frames (T1 resampled to `max_rate_hz` if slower than the sequence)
//! * T2    — frames resampled to `max_rate_hz` with **peak preservation**
//! * T3    — keyframes (Ramer–Douglas–Peucker on RGB curves) emitted as native
//!   transitions, rate-limited and snapped to beats
//! * T4    — one decision per section (level / preset), from section energy

use serde::{Deserialize, Serialize};

use marquee_model::{Device, Rgb, Tier};

use crate::safety::StrobePolicy;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    pub t_ms: u32,
    /// One colour per cell.
    pub cells: Vec<Rgb>,
    /// Native transition into this keyframe.
    pub transition_ms: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneCue {
    pub t_ms: u32,
    /// Dimmer level 0..=100.
    pub level: u8,
    /// Preset index (1-based) for preset devices.
    pub preset: Option<u32>,
    pub color: Rgb,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeviceProgram {
    /// Timestamped frames (T0–T2).
    Frames {
        frames: Vec<(u32, Vec<Rgb>)>,
    },
    Keyframes {
        keyframes: Vec<Keyframe>,
    },
    Cues {
        cues: Vec<SceneCue>,
    },
}

impl DeviceProgram {
    pub fn len(&self) -> usize {
        match self {
            DeviceProgram::Frames { frames } => frames.len(),
            DeviceProgram::Keyframes { keyframes } => keyframes.len(),
            DeviceProgram::Cues { cues } => cues.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Flatten to (t, cells) events regardless of kind — used for preview lanes.
    pub fn events(&self) -> Vec<(u32, Vec<Rgb>)> {
        match self {
            DeviceProgram::Frames { frames } => frames.clone(),
            DeviceProgram::Keyframes { keyframes } => keyframes
                .iter()
                .map(|k| (k.t_ms, k.cells.clone()))
                .collect(),
            DeviceProgram::Cues { cues } => cues
                .iter()
                .map(|c| (c.t_ms, vec![c.color.scale(c.level as f32 / 100.0)]))
                .collect(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DegradeOptions {
    /// RDP tolerance in 8-bit colour units for T3.
    pub rdp_epsilon: f32,
    /// Keyframes within this many ms of a beat are snapped to it.
    pub beat_snap_ms: u32,
    /// T4 fallback section length when no `sections` track exists.
    pub t4_window_ms: u32,
    pub strobe: StrobePolicy,
}

impl Default for DegradeOptions {
    fn default() -> Self {
        Self {
            rdp_epsilon: 24.0,
            beat_snap_ms: 80,
            t4_window_ms: 8000,
            strobe: StrobePolicy::default(),
        }
    }
}

pub fn compile_device(
    d: &Device,
    series: &[Vec<Rgb>],
    frame_ms: u32,
    beats: &[u32],
    sections: &[u32],
    opts: &DegradeOptions,
) -> DeviceProgram {
    let seq_rate = 1000.0 / frame_ms.max(1) as f32;
    let rate = d.timing.max_rate_hz.max(0.01);
    let program = match d.tier {
        Tier::T0 | Tier::T1 if rate >= seq_rate => DeviceProgram::Frames {
            frames: dedupe(full(series, frame_ms)),
        },
        Tier::T0 | Tier::T1 | Tier::T2 => DeviceProgram::Frames {
            frames: dedupe(resample_peak(series, frame_ms, rate)),
        },
        Tier::T3 => DeviceProgram::Keyframes {
            keyframes: keyframes(d, series, frame_ms, beats, opts),
        },
        Tier::T4 => DeviceProgram::Cues {
            cues: cues(d, series, frame_ms, sections, opts),
        },
    };
    opts.strobe.apply(program)
}

fn full(series: &[Vec<Rgb>], frame_ms: u32) -> Vec<(u32, Vec<Rgb>)> {
    series
        .iter()
        .enumerate()
        .map(|(i, c)| (i as u32 * frame_ms, c.clone()))
        .collect()
}

/// Drop frames identical to the previous one (the scheduler keeps state).
fn dedupe(frames: Vec<(u32, Vec<Rgb>)>) -> Vec<(u32, Vec<Rgb>)> {
    let mut out: Vec<(u32, Vec<Rgb>)> = Vec::with_capacity(frames.len());
    for f in frames {
        if out.last().map(|l| l.1 != f.1).unwrap_or(true) {
            out.push(f);
        }
    }
    out
}

fn mean_luma(c: &[Rgb]) -> f32 {
    if c.is_empty() {
        0.0
    } else {
        c.iter().map(|x| x.luma()).sum::<f32>() / c.len() as f32
    }
}

/// Resample to `rate_hz`, picking in each output window the source frame that
/// departs most from the previous output (so a 1-frame flash on a beat
/// survives instead of being averaged away).
pub fn resample_peak(series: &[Vec<Rgb>], frame_ms: u32, rate_hz: f32) -> Vec<(u32, Vec<Rgb>)> {
    let step = (1000.0 / rate_hz).max(frame_ms as f32);
    let total = series.len() as f32 * frame_ms as f32;
    let mut out = Vec::new();
    let mut prev_luma: Option<f32> = None;
    let mut t = 0.0f32;
    while t < total {
        let lo = (t / frame_ms as f32) as usize;
        let hi = (((t + step) / frame_ms as f32).ceil() as usize).min(series.len());
        let window = &series[lo..hi.max(lo + 1).min(series.len())];
        let pick = match prev_luma {
            None => &window[0],
            Some(p) => window
                .iter()
                .max_by(|a, b| {
                    (mean_luma(a) - p)
                        .abs()
                        .partial_cmp(&(mean_luma(b) - p).abs())
                        .unwrap()
                })
                .unwrap(),
        };
        prev_luma = Some(mean_luma(pick));
        out.push((t.round() as u32, pick.clone()));
        t += step;
    }
    out
}

/// Ramer–Douglas–Peucker over (time, colour) points; returns kept indices.
fn rdp(points: &[(f32, [f32; 3])], eps: f32) -> Vec<usize> {
    fn rec(p: &[(f32, [f32; 3])], lo: usize, hi: usize, eps: f32, keep: &mut Vec<usize>) {
        if hi <= lo + 1 {
            return;
        }
        let (t0, c0) = p[lo];
        let (t1, c1) = p[hi];
        let mut worst = (0.0f32, lo);
        for (i, &(t, c)) in p.iter().enumerate().take(hi).skip(lo + 1) {
            let k = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
            let d = (0..3)
                .map(|j| {
                    let e = c0[j] + (c1[j] - c0[j]) * k;
                    (c[j] - e).powi(2)
                })
                .sum::<f32>()
                .sqrt();
            if d > worst.0 {
                worst = (d, i);
            }
        }
        if worst.0 > eps {
            rec(p, lo, worst.1, eps, keep);
            keep.push(worst.1);
            rec(p, worst.1, hi, eps, keep);
        }
    }
    if points.is_empty() {
        return vec![];
    }
    let mut keep = vec![0];
    rec(points, 0, points.len() - 1, eps, &mut keep);
    keep.push(points.len() - 1);
    keep.sort_unstable();
    keep.dedup();
    keep
}

fn keyframes(
    d: &Device,
    series: &[Vec<Rgb>],
    frame_ms: u32,
    beats: &[u32],
    opts: &DegradeOptions,
) -> Vec<Keyframe> {
    if series.is_empty() {
        return vec![];
    }
    let cells = series[0].len().max(1);
    // Union of significant points across all cells.
    let mut kept: Vec<usize> = Vec::new();
    for c in 0..cells {
        let pts: Vec<(f32, [f32; 3])> = series
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let x = f.get(c).copied().unwrap_or_default();
                (
                    i as f32 * frame_ms as f32,
                    [x.r as f32, x.g as f32, x.b as f32],
                )
            })
            .collect();
        kept.extend(rdp(&pts, opts.rdp_epsilon));
    }
    kept.sort_unstable();
    kept.dedup();

    // Enforce the device's minimum command spacing: within a window keep the
    // keyframe with the biggest change from the last emitted one.
    let min_gap = d.timing.min_interval_ms().max(frame_ms as f32);
    let mut chosen: Vec<usize> = Vec::new();
    for i in kept {
        match chosen.last() {
            None => chosen.push(i),
            Some(&last) if (i - last) as f32 * frame_ms as f32 >= min_gap => chosen.push(i),
            Some(_) => {
                let n = chosen.len();
                let base = if n >= 2 {
                    &series[chosen[n - 2]]
                } else {
                    &series[0]
                };
                let cur = &series[chosen[n - 1]];
                if (mean_luma(&series[i]) - mean_luma(base)).abs()
                    > (mean_luma(cur) - mean_luma(base)).abs()
                    && n >= 2
                {
                    chosen[n - 1] = i;
                }
            }
        }
    }

    let tr = &d.timing.native_transition;
    let mut out: Vec<Keyframe> = Vec::new();
    let mut prev_t = 0u32;
    for (n, i) in chosen.into_iter().enumerate() {
        let mut t = i as u32 * frame_ms;
        if let Some(&b) = nearest(beats, t) {
            if b.abs_diff(t) <= opts.beat_snap_ms && (n == 0 || b > prev_t) {
                t = b;
            }
        }
        let gap = t.saturating_sub(prev_t);
        let transition = if tr.supported && n > 0 {
            gap.clamp(tr.min_ms, tr.max_ms.max(tr.min_ms))
        } else {
            0
        };
        // The keyframe is sent at (t - transition) so the fade *ends* on t.
        let mut k = Keyframe {
            t_ms: t,
            cells: series[i].clone(),
            transition_ms: transition,
        };
        if k.cells.is_empty() {
            k.cells.push(Rgb::BLACK);
        }
        if out.last().map(|l| l.cells != k.cells).unwrap_or(true) {
            out.push(k);
        }
        prev_t = t;
    }
    out
}

fn nearest(sorted: &[u32], t: u32) -> Option<&u32> {
    let i = sorted.partition_point(|&b| b < t);
    let a = i.checked_sub(1).and_then(|j| sorted.get(j));
    let b = sorted.get(i);
    match (a, b) {
        (Some(x), Some(y)) => Some(if t - x <= y - t { x } else { y }),
        (x, y) => x.or(y),
    }
}

fn cues(
    d: &Device,
    series: &[Vec<Rgb>],
    frame_ms: u32,
    sections: &[u32],
    opts: &DegradeOptions,
) -> Vec<SceneCue> {
    let total = series.len() as u32 * frame_ms;
    let mut bounds: Vec<u32> = if sections.is_empty() {
        (0..total)
            .step_by(opts.t4_window_ms.max(frame_ms) as usize)
            .collect()
    } else {
        let mut b = vec![0];
        b.extend(sections.iter().copied().filter(|&s| s > 0 && s < total));
        b
    };
    bounds.dedup();
    let presets = d.preset_count();
    let mut out: Vec<SceneCue> = Vec::new();
    for (k, &start) in bounds.iter().enumerate() {
        let end = bounds.get(k + 1).copied().unwrap_or(total);
        let (lo, hi) = (
            (start / frame_ms) as usize,
            ((end / frame_ms) as usize).min(series.len()),
        );
        if lo >= hi {
            continue;
        }
        let window = &series[lo..hi];
        let energy = window.iter().map(|f| mean_luma(f)).sum::<f32>() / window.len() as f32;
        // Dominant colour: mean of the brightest frames.
        let mut sorted: Vec<&Vec<Rgb>> = window.iter().collect();
        sorted.sort_by(|a, b| mean_luma(b).partial_cmp(&mean_luma(a)).unwrap());
        let top = &sorted[..sorted.len().div_ceil(4)];
        let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
        for f in top {
            for c in f.iter() {
                r += c.r as u32;
                g += c.g as u32;
                b += c.b as u32;
                n += 1;
            }
        }
        let color = r
            .checked_div(n)
            .map(|r| Rgb::new(r as u8, (g / n) as u8, (b / n) as u8))
            .unwrap_or(Rgb::BLACK);
        let level = (energy.sqrt() * 100.0).round().clamp(0.0, 100.0) as u8;
        let preset = presets.map(|p| {
            if level == 0 {
                0
            } else {
                1 + ((level as u32 * p.saturating_sub(1)) / 100).min(p - 1)
            }
        });
        let cue = SceneCue {
            t_ms: start,
            level,
            preset,
            color,
        };
        if out
            .last()
            .map(|l| l.level != cue.level || l.preset != cue.preset)
            .unwrap_or(true)
        {
            out.push(cue);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use marquee_model::{Capability, TimingProfile};

    fn dev(tier: Tier, rate: f32, caps: Vec<Capability>) -> Device {
        Device {
            id: "d".into(),
            name: "d".into(),
            driver: "sim".into(),
            address: "".into(),
            capabilities: caps,
            tier,
            timing: TimingProfile::estimate(rate, 50.0).with_transition(0, 10_000),
            model: None,
            enabled: true,
            config: serde_json::Value::Null,
        }
    }

    /// 4 s at 40 fps: dark with a single-frame flash on every 500 ms beat.
    fn flashy() -> Vec<Vec<Rgb>> {
        (0..160)
            .map(|i| vec![if i % 20 == 0 { Rgb::WHITE } else { Rgb::BLACK }])
            .collect()
    }

    #[test]
    fn t2_peak_preservation_keeps_flashes() {
        let out = resample_peak(&flashy(), 25, 10.0);
        let flashes = out.iter().filter(|(_, c)| c[0] == Rgb::WHITE).count();
        assert_eq!(flashes, 8, "every beat flash survives 40→10 fps");
        assert!(out.len() <= 41);
    }

    #[test]
    fn t3_ramp_becomes_one_transition() {
        // 2 s linear ramp black→red, then hold.
        let s: Vec<Vec<Rgb>> = (0..120)
            .map(|i| vec![Rgb::new((i.min(80) * 255 / 80) as u8, 0, 0)])
            .collect();
        let opts = DegradeOptions {
            strobe: StrobePolicy::disabled(),
            ..Default::default()
        };
        let p = compile_device(
            &dev(Tier::T3, 2.0, vec![Capability::Rgb]),
            &s,
            25,
            &[],
            &[],
            &opts,
        );
        let DeviceProgram::Keyframes { keyframes } = p else {
            panic!()
        };
        assert!(keyframes.len() <= 3, "{keyframes:?}");
        let last = keyframes.iter().find(|k| k.cells[0].r == 255).unwrap();
        assert!(last.transition_ms >= 1500);
    }

    #[test]
    fn t3_respects_rate_and_snaps_to_beats() {
        let s = flashy();
        let beats: Vec<u32> = (0..8).map(|i| i * 500 + 10).collect();
        let opts = DegradeOptions {
            strobe: StrobePolicy::disabled(),
            ..Default::default()
        };
        let p = compile_device(
            &dev(Tier::T3, 1.0, vec![Capability::Rgb]),
            &s,
            25,
            &beats,
            &[],
            &opts,
        );
        let DeviceProgram::Keyframes { keyframes } = p else {
            panic!()
        };
        for w in keyframes.windows(2) {
            assert!(w[1].t_ms - w[0].t_ms >= 900, "{:?}", keyframes);
        }
        assert!(keyframes.iter().skip(1).all(|k| beats.contains(&k.t_ms)));
    }

    #[test]
    fn t4_one_cue_per_section_with_presets() {
        let s: Vec<Vec<Rgb>> = (0..400)
            .map(|i| {
                vec![if i < 200 {
                    Rgb::new(30, 30, 30)
                } else {
                    Rgb::WHITE
                }]
            })
            .collect();
        let p = compile_device(
            &dev(Tier::T4, 0.5, vec![Capability::Presets { n: 10 }]),
            &s,
            25,
            &[],
            &[5000],
            &DegradeOptions::default(),
        );
        let DeviceProgram::Cues { cues } = p else {
            panic!()
        };
        assert_eq!(cues.len(), 2);
        assert!(cues[0].level < cues[1].level);
        assert_eq!(cues[1].preset, Some(10));
        assert_eq!(cues[1].t_ms, 5000);
    }

    #[test]
    fn t0_full_frames_deduped() {
        let s: Vec<Vec<Rgb>> = (0..10).map(|_| vec![Rgb::WHITE; 3]).collect();
        let p = compile_device(
            &dev(
                Tier::T0,
                40.0,
                vec![Capability::Pixels {
                    n: 3,
                    order: "RGB".into(),
                }],
            ),
            &s,
            25,
            &[],
            &[],
            &DegradeOptions::default(),
        );
        assert_eq!(p.len(), 1);
    }
}
