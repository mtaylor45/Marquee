use std::collections::{BTreeMap, HashMap};

use marquee_model::layout::BufferStyle;
use marquee_model::sequence::BlendMode;
use marquee_model::{EffectInstance, Layout, Rgb, Sequence};

use crate::effects::{self, EffectCtx};

/// A pixel with coverage; `a == 0` is transparent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Px {
    pub c: Rgb,
    pub a: f32,
}

impl Px {
    pub const CLEAR: Px = Px {
        c: Rgb::BLACK,
        a: 0.0,
    };
    pub fn solid(c: Rgb) -> Px {
        Px { c, a: 1.0 }
    }
}

/// Rendered colours per fixture id, one entry per node.
pub type FixtureFrame = BTreeMap<String, Vec<Rgb>>;

struct Target {
    /// (fixture id, node index, canvas position 0..=1)
    nodes: Vec<(usize, usize, f32)>,
}

/// Renders a sequence against a layout, frame by frame.
pub struct Renderer<'a> {
    layout: &'a Layout,
    seq: &'a Sequence,
    targets: HashMap<String, Target>,
    beats: Vec<u32>,
}

impl<'a> Renderer<'a> {
    pub fn new(layout: &'a Layout, seq: &'a Sequence) -> Self {
        let mut targets = HashMap::new();
        for e in seq.effects() {
            if !targets.contains_key(&e.target) {
                targets.insert(e.target.clone(), Self::build_target(layout, &e.target));
            }
        }
        let beats = seq
            .track("beats")
            .map(|t| t.marks.iter().map(|m| m.start_ms).collect())
            .unwrap_or_default();
        Self {
            layout,
            seq,
            targets,
            beats,
        }
    }

    fn build_target(layout: &Layout, target: &str) -> Target {
        let ids = layout.resolve(target);
        let canvas = layout
            .group(target)
            .map(|g| g.buffer_style == BufferStyle::AsOneCanvas)
            .unwrap_or(false);
        let mut nodes = Vec::new();
        if canvas {
            // One canvas spanning the members' x extent: chases flow across props.
            let mut pts = Vec::new();
            for id in &ids {
                let fi = layout.fixtures.iter().position(|f| &f.id == id).unwrap();
                for (ni, p) in layout.fixtures[fi].nodes.iter().enumerate() {
                    pts.push((fi, ni, p.x));
                }
            }
            let (lo, hi) = pts.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| {
                (lo.min(p.2), hi.max(p.2))
            });
            let span = (hi - lo).max(1e-6);
            for (fi, ni, x) in pts {
                nodes.push((fi, ni, if hi > lo { (x - lo) / span } else { 0.0 }));
            }
        } else {
            for id in &ids {
                let fi = layout.fixtures.iter().position(|f| &f.id == id).unwrap();
                let n = layout.fixtures[fi].nodes.len();
                for ni in 0..n {
                    nodes.push((
                        fi,
                        ni,
                        if n <= 1 {
                            0.0
                        } else {
                            ni as f32 / (n - 1) as f32
                        },
                    ));
                }
            }
        }
        Target { nodes }
    }

    /// Render the frame at `t_ms`.
    pub fn render(&self, t_ms: u32) -> FixtureFrame {
        let mut bufs: Vec<Vec<Rgb>> = self
            .layout
            .fixtures
            .iter()
            .map(|f| vec![Rgb::BLACK; f.nodes.len()])
            .collect();
        for layer in &self.seq.layers {
            // Layer 0 is the bottom; later layers composite over earlier ones.
            let mut over: Vec<Vec<Px>> = self
                .layout
                .fixtures
                .iter()
                .map(|f| vec![Px::CLEAR; f.nodes.len()])
                .collect();
            let mut any = false;
            for e in layer.effects.iter().filter(|e| e.active_at(t_ms)) {
                any = true;
                self.render_effect(e, t_ms, &mut over);
            }
            if !any {
                continue;
            }
            for (fi, buf) in bufs.iter_mut().enumerate() {
                for (ni, base) in buf.iter_mut().enumerate() {
                    *base = blend(*base, over[fi][ni], layer.blend, layer.opacity);
                }
            }
        }
        if let Some(m) = &self.seq.master {
            let k = m.sample(t_ms as f32 / self.seq.duration_ms.max(1) as f32);
            for b in bufs.iter_mut() {
                for c in b.iter_mut() {
                    *c = c.scale(k);
                }
            }
        }
        self.layout
            .fixtures
            .iter()
            .zip(bufs)
            .map(|(f, b)| (f.id.clone(), b))
            .collect()
    }

    fn render_effect(&self, e: &EffectInstance, t_ms: u32, out: &mut [Vec<Px>]) {
        let Some(target) = self.targets.get(&e.target) else {
            return;
        };
        let ctx = EffectCtx::new(e, t_ms, &self.beats, target.nodes.len());
        for (i, &(fi, ni, u)) in target.nodes.iter().enumerate() {
            let px = effects::eval(&ctx, u, i);
            if px.a > 0.0 {
                // Within a layer, later effects win where they draw.
                out[fi][ni] = px;
            }
        }
    }
}

fn blend(base: Rgb, over: Px, mode: BlendMode, opacity: f32) -> Rgb {
    let a = (over.a * opacity).clamp(0.0, 1.0);
    if a <= 0.0 {
        return base;
    }
    let o = over.c;
    let mixed = match mode {
        BlendMode::Normal => o,
        BlendMode::Add => Rgb::new(
            base.r.saturating_add(o.r),
            base.g.saturating_add(o.g),
            base.b.saturating_add(o.b),
        ),
        BlendMode::Max => Rgb::new(base.r.max(o.r), base.g.max(o.g), base.b.max(o.b)),
        BlendMode::Multiply => Rgb::new(
            ((base.r as u16 * o.r as u16) / 255) as u8,
            ((base.g as u16 * o.g as u16) / 255) as u8,
            ((base.b as u16 * o.b as u16) / 255) as u8,
        ),
        // Mask: where the layer draws, punch the base out to black.
        BlendMode::Mask => Rgb::BLACK.lerp(base, 1.0 - o.luma()),
    };
    base.lerp(mixed, a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use marquee_model::layout::Group;
    use marquee_model::sequence::{Layer, Param};
    use marquee_model::{Fixture, Palette, Point3};

    fn layout() -> Layout {
        Layout {
            fixtures: vec![
                Fixture::line(
                    "left",
                    "L",
                    4,
                    Point3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    Point3 {
                        x: 3.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    "d1",
                ),
                Fixture::line(
                    "right",
                    "R",
                    4,
                    Point3 {
                        x: 4.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    Point3 {
                        x: 7.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    "d2",
                ),
            ],
            groups: vec![Group {
                id: "all".into(),
                name: "All".into(),
                members: vec!["left".into(), "right".into()],
                buffer_style: BufferStyle::AsOneCanvas,
            }],
            background: None,
            roles: Default::default(),
        }
    }

    fn fx(kind: &str, target: &str, s: u32, e: u32, color: Rgb) -> EffectInstance {
        EffectInstance {
            id: format!("{kind}{s}"),
            kind: kind.into(),
            target: target.into(),
            start_ms: s,
            end_ms: e,
            params: Default::default(),
            palette: Palette {
                colors: vec![color],
            },
            locked: false,
            generated_by: None,
            scene: None,
        }
    }

    #[test]
    fn solid_and_layers() {
        let l = layout();
        let mut s = Sequence::new("t", 1000, 25);
        s.layers.push(Layer {
            name: "base".into(),
            blend: BlendMode::Normal,
            opacity: 1.0,
            effects: vec![fx("on", "all", 0, 1000, Rgb::new(255, 0, 0))],
            generated: false,
        });
        s.layers.push(Layer {
            name: "top".into(),
            blend: BlendMode::Add,
            opacity: 1.0,
            effects: vec![fx("on", "right", 500, 1000, Rgb::new(0, 0, 255))],
            generated: false,
        });
        let r = Renderer::new(&l, &s);
        let f = r.render(100);
        assert_eq!(f["left"][0], Rgb::new(255, 0, 0));
        assert_eq!(f["right"][3], Rgb::new(255, 0, 0));
        let f = r.render(600);
        assert_eq!(f["right"][0], Rgb::new(255, 0, 255));
        assert_eq!(f["left"][0], Rgb::new(255, 0, 0));
        let f = r.render(1000);
        assert_eq!(f["left"][0], Rgb::BLACK);
    }

    #[test]
    fn chase_flows_across_canvas() {
        let l = layout();
        let mut s = Sequence::new("t", 1000, 25);
        let mut e = fx("chase", "all", 0, 1000, Rgb::WHITE);
        e.params.insert("width".into(), Param::Num(0.2));
        e.params.insert("cycles".into(), Param::Num(1.0));
        s.layers.push(Layer {
            name: "c".into(),
            blend: BlendMode::Normal,
            opacity: 1.0,
            effects: vec![e],
            generated: false,
        });
        let r = Renderer::new(&l, &s);
        let early = r.render(50);
        let late = r.render(900);
        let lit = |f: &FixtureFrame, id: &str| f[id].iter().filter(|c| c.max_channel() > 0).count();
        assert!(lit(&early, "left") > 0 && lit(&early, "right") == 0);
        assert!(lit(&late, "right") > 0 && lit(&late, "left") == 0);
    }

    #[test]
    fn master_curve_dims() {
        let l = layout();
        let mut s = Sequence::new("t", 1000, 25);
        s.master = Some(marquee_model::ValueCurve::constant(0.5));
        s.layers.push(Layer {
            name: "b".into(),
            blend: BlendMode::Normal,
            opacity: 1.0,
            effects: vec![fx("on", "left", 0, 1000, Rgb::new(200, 0, 0))],
            generated: false,
        });
        assert_eq!(
            Renderer::new(&l, &s).render(0)["left"][0],
            Rgb::new(100, 0, 0)
        );
    }
}
