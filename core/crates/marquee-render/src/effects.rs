//! Core effect library (phase 1: 13 effects).
//!
//! Every effect is a pure function of (effect, time, node position) so frames
//! can be rendered in any order, in parallel, or ahead of time.

use marquee_model::{EffectInstance, Hsv, Rgb};

use crate::renderer::Px;

pub const EFFECTS: &[&str] = &[
    "off",
    "on",
    "color_wash",
    "fade",
    "chase",
    "twinkle",
    "strobe",
    "bars",
    "rainbow",
    "pulse",
    "shimmer",
    "wave",
    "meteor",
];

/// Effects that flash and are therefore subject to the strobe policy.
pub const FLASHING: &[&str] = &["strobe", "shimmer"];

pub struct EffectCtx<'a> {
    pub e: &'a EffectInstance,
    pub t_ms: u32,
    /// Progress through the effect 0..=1.
    pub x: f32,
    /// Seconds since effect start.
    pub local_s: f32,
    pub node_count: usize,
    /// Beat phase 0..1 (time since last beat / beat length), if beats known.
    pub beat_phase: Option<f32>,
    pub beat_index: u32,
}

impl<'a> EffectCtx<'a> {
    pub fn new(e: &'a EffectInstance, t_ms: u32, beats: &[u32], node_count: usize) -> Self {
        let x = e.progress(t_ms);
        let local_s = t_ms.saturating_sub(e.start_ms) as f32 / 1000.0;
        let (beat_phase, beat_index) = beat_phase(beats, t_ms);
        Self {
            e,
            t_ms,
            x,
            local_s,
            node_count,
            beat_phase,
            beat_index,
        }
    }

    fn brightness(&self) -> f32 {
        self.e.num("brightness", self.x, 1.0).clamp(0.0, 1.0)
    }
}

fn beat_phase(beats: &[u32], t: u32) -> (Option<f32>, u32) {
    if beats.len() < 2 {
        return (None, 0);
    }
    let i = beats.partition_point(|&b| b <= t);
    if i == 0 {
        return (None, 0);
    }
    let prev = beats[i - 1];
    let len = if i < beats.len() {
        beats[i] - prev
    } else {
        beats[i - 1] - beats[i - 2]
    };
    (
        Some(((t - prev) as f32 / len.max(1) as f32).clamp(0.0, 1.0)),
        (i - 1) as u32,
    )
}

/// Deterministic 0..1 hash noise for twinkle/shimmer.
fn hash01(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B9) ^ b.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^= h >> 16;
    (h & 0xFFFF) as f32 / 65535.0
}

/// Evaluate an effect for one node. `u` is the node's canvas position 0..=1.
pub fn eval(ctx: &EffectCtx, u: f32, i: usize) -> Px {
    let e = ctx.e;
    let pal = &e.palette;
    let bri = ctx.brightness();
    let x = ctx.x;
    let px = |c: Rgb| Px::solid(c.scale(bri));
    match e.kind.as_str() {
        "off" => Px::solid(Rgb::BLACK),
        "on" => px(pal.get(0)),
        // Cycle through the palette over the effect span (or `cycles` times).
        "color_wash" => {
            let cycles = e.num("cycles", x, 1.0);
            px(pal.gradient(x * cycles))
        }
        // Linear fade between `from` and `to` brightness.
        "fade" => {
            let from = e.num("from", x, 0.0);
            let to = e.num("to", x, 1.0);
            Px::solid(pal.get(0).scale((from + (to - from) * x) * bri))
        }
        // A block of `width` (fraction of canvas) moving `cycles` times.
        "chase" => {
            let width = e.num("width", x, 0.15).max(0.01);
            let cycles = e.num("cycles", x, 1.0);
            let reverse = e.flag("reverse");
            let mut head = (x * cycles).fract() * (1.0 + width);
            if reverse {
                head = 1.0 + width - head;
            }
            let d = head - u;
            if (0.0..width).contains(&d) {
                let seg = ((x * cycles).floor() as usize) % pal.colors.len().max(1);
                px(pal.get(seg))
            } else {
                Px::CLEAR
            }
        }
        // Random nodes fade in and out; `density` 0..1, `rate` twinkles per second.
        "twinkle" => {
            let density = e.num("density", x, 0.3);
            let rate = e.num("rate", x, 1.5).max(0.05);
            let period = 1.0 / rate;
            let offset = hash01(i as u32, 7) * period;
            let cycle = ((ctx.local_s + offset) / period).floor() as u32;
            if hash01(i as u32, cycle) > density {
                return Px::CLEAR;
            }
            let ph = ((ctx.local_s + offset) / period).fract();
            let level = (ph * std::f32::consts::PI).sin();
            Px {
                c: pal.get(i + cycle as usize).scale(bri * level),
                a: 1.0,
            }
        }
        // Full-canvas on/off at `hz` (capped later by the safety policy) or on beats.
        "strobe" => {
            let duty = e.num("duty", x, 0.3).clamp(0.05, 0.95);
            let on = if e.flag("on_beat") {
                ctx.beat_phase.map(|p| p < duty).unwrap_or(false)
            } else {
                let hz = e.num("hz", x, 4.0).max(0.1);
                (ctx.local_s * hz).fract() < duty
            };
            if on {
                px(pal.get(0))
            } else {
                Px::solid(Rgb::BLACK)
            }
        }
        // Palette bands scrolling along the canvas.
        "bars" => {
            let bands = e.num("bands", x, 4.0).max(1.0);
            let speed = e.num("speed", x, 0.5);
            let pos = (u * bands + ctx.local_s * speed * bands).floor() as i64;
            px(pal.get(pos.rem_euclid(pal.colors.len().max(1) as i64) as usize))
        }
        "rainbow" => {
            let speed = e.num("speed", x, 0.25);
            let spread = e.num("spread", x, 1.0);
            px(Hsv::new((u * spread + ctx.local_s * speed) * 360.0, 1.0, 1.0).to_rgb())
        }
        // Beat-locked pulse with exponential decay; falls back to `bpm`.
        "pulse" => {
            let decay = e.num("decay", x, 4.0);
            let (phase, idx) = match ctx.beat_phase {
                Some(p) => (p, ctx.beat_index),
                None => {
                    let bpm = e.num("bpm", x, 120.0).max(1.0);
                    let beats = ctx.local_s * bpm / 60.0;
                    (beats.fract(), beats as u32)
                }
            };
            let k = (-decay * phase).exp();
            Px::solid(pal.get(idx as usize).scale(bri * k))
        }
        // Sparkle: each node independently flashes briefly.
        "shimmer" => {
            let rate = e.num("rate", x, 12.0).max(1.0);
            let slot = (ctx.local_s * rate) as u32;
            if hash01(i as u32 ^ 0xA5A5, slot) < e.num("density", x, 0.2) {
                px(pal.get(0))
            } else {
                Px::CLEAR
            }
        }
        // Sine wave of brightness travelling along the canvas.
        "wave" => {
            let wl = e.num("wavelength", x, 0.5).max(0.01);
            let speed = e.num("speed", x, 1.0);
            let ph = (u / wl - ctx.local_s * speed) * std::f32::consts::TAU;
            let k = 0.5 + 0.5 * ph.sin();
            Px::solid(pal.gradient(u).scale(bri * k))
        }
        // A bright head with a decaying tail.
        "meteor" => {
            let tail = e.num("tail", x, 0.3).max(0.01);
            let cycles = e.num("cycles", x, 1.0);
            let head = (x * cycles).fract() * (1.0 + tail);
            let d = head - u;
            if (0.0..tail).contains(&d) {
                let k = 1.0 - d / tail;
                Px {
                    c: pal.get(0).scale(bri * k * k),
                    a: 1.0,
                }
            } else {
                Px::CLEAR
            }
        }
        _ => Px::CLEAR,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use marquee_model::sequence::Param;
    use marquee_model::Palette;

    fn e(kind: &str) -> EffectInstance {
        EffectInstance {
            id: "e".into(),
            kind: kind.into(),
            target: "t".into(),
            start_ms: 0,
            end_ms: 1000,
            params: Default::default(),
            palette: Palette {
                colors: vec![Rgb::new(255, 0, 0), Rgb::new(0, 0, 255)],
            },
            locked: false,
            generated_by: None,
            scene: None,
        }
    }

    #[test]
    fn every_listed_effect_renders() {
        for k in EFFECTS {
            let ef = e(k);
            let mut lit = false;
            for t in (0..1000).step_by(25) {
                let ctx = EffectCtx::new(&ef, t, &[], 10);
                for i in 0..10 {
                    let p = eval(&ctx, i as f32 / 9.0, i);
                    lit |= p.a > 0.0 && p.c.max_channel() > 0;
                }
            }
            assert!(lit || *k == "off", "{k} never lit");
        }
    }

    #[test]
    fn fade_and_pulse() {
        let mut f = e("fade");
        f.params.insert("from".into(), Param::Num(0.0));
        let a = eval(&EffectCtx::new(&f, 0, &[], 1), 0.0, 0);
        let b = eval(&EffectCtx::new(&f, 999, &[], 1), 0.0, 0);
        assert!(a.c.r < 5 && b.c.r > 250);

        let p = e("pulse");
        let beats = [0, 500, 1000];
        let on = eval(&EffectCtx::new(&p, 500, &beats, 1), 0.0, 0);
        let decayed = eval(&EffectCtx::new(&p, 900, &beats, 1), 0.0, 0);
        assert!(on.c.max_channel() > 200 && decayed.c.max_channel() < 60);
    }

    #[test]
    fn twinkle_is_deterministic() {
        let t = e("twinkle");
        let a: Vec<_> = (0..20)
            .map(|i| eval(&EffectCtx::new(&t, 333, &[], 20), 0.0, i))
            .collect();
        let b: Vec<_> = (0..20)
            .map(|i| eval(&EffectCtx::new(&t, 333, &[], 20), 0.0, i))
            .collect();
        assert_eq!(a, b);
    }
}
