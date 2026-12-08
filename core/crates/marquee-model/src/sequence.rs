use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{ModelError, Result, Rgb};

/// Format version written into every `.mqseq`.
pub const MQSEQ_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimingMark {
    pub start_ms: u32,
    #[serde(default)]
    pub end_ms: Option<u32>,
    #[serde(default)]
    pub label: String,
}

/// Beats, bars, sections, words, phonemes…
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimingTrack {
    pub name: String,
    /// `beats`, `bars`, `sections`, `words`, `phonemes`, `onsets:<stem>`, `user`.
    pub kind: String,
    pub marks: Vec<TimingMark>,
}

/// A value curve point: `x` in 0..=1 across the effect's span, `y` in param units.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CurvePoint {
    pub x: f32,
    pub y: f32,
}

/// Piecewise-linear value curve over an effect's lifetime.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValueCurve {
    pub points: Vec<CurvePoint>,
}

impl ValueCurve {
    pub fn constant(y: f32) -> Self {
        Self {
            points: vec![CurvePoint { x: 0.0, y }, CurvePoint { x: 1.0, y }],
        }
    }

    pub fn ramp(a: f32, b: f32) -> Self {
        Self {
            points: vec![CurvePoint { x: 0.0, y: a }, CurvePoint { x: 1.0, y: b }],
        }
    }

    /// Sample at x in 0..=1.
    pub fn sample(&self, x: f32) -> f32 {
        let p = &self.points;
        match p.len() {
            0 => 0.0,
            1 => p[0].y,
            _ => {
                if x <= p[0].x {
                    return p[0].y;
                }
                for w in p.windows(2) {
                    if x <= w[1].x {
                        let span = (w[1].x - w[0].x).max(1e-6);
                        let t = (x - w[0].x) / span;
                        return w[0].y + (w[1].y - w[0].y) * t;
                    }
                }
                p[p.len() - 1].y
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Palette {
    pub colors: Vec<Rgb>,
}

impl Palette {
    pub fn get(&self, i: usize) -> Rgb {
        if self.colors.is_empty() {
            Rgb::WHITE
        } else {
            self.colors[i % self.colors.len()]
        }
    }

    /// Smoothly sample the palette as a cyclic gradient, t in 0..=1.
    pub fn gradient(&self, t: f32) -> Rgb {
        let n = self.colors.len();
        if n == 0 {
            return Rgb::WHITE;
        }
        if n == 1 {
            return self.colors[0];
        }
        let pos = t.rem_euclid(1.0) * n as f32;
        let i = pos.floor() as usize % n;
        self.colors[i].lerp(self.colors[(i + 1) % n], pos.fract())
    }
}

/// Effect parameter: a scalar, a curve, a string or a bool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Param {
    Num(f32),
    Bool(bool),
    Curve(ValueCurve),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectInstance {
    pub id: String,
    /// Effect type, e.g. `on`, `color_wash`, `chase`, `twinkle`, `bars`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Fixture or group id.
    pub target: String,
    pub start_ms: u32,
    pub end_ms: u32,
    #[serde(default)]
    pub params: BTreeMap<String, Param>,
    #[serde(default)]
    pub palette: Palette,
    /// Human-touched effects are locked: regeneration never overwrites them.
    #[serde(default)]
    pub locked: bool,
    /// `None` for human-authored; `Some("marquee-auto/0.1")` etc. for generated.
    #[serde(default)]
    pub generated_by: Option<String>,
    /// Which theme scene produced this effect, if any. Informational only:
    /// the colours and parameters above are what renders.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene: Option<crate::theme::SceneRef>,
}

impl EffectInstance {
    pub fn duration_ms(&self) -> u32 {
        self.end_ms.saturating_sub(self.start_ms)
    }

    /// Progress 0..=1 within the effect at time t (ms).
    pub fn progress(&self, t_ms: u32) -> f32 {
        let d = self.duration_ms().max(1) as f32;
        ((t_ms.saturating_sub(self.start_ms)) as f32 / d).clamp(0.0, 1.0)
    }

    pub fn active_at(&self, t_ms: u32) -> bool {
        t_ms >= self.start_ms && t_ms < self.end_ms
    }

    /// Numeric parameter at progress `x`; curves are sampled, scalars returned.
    pub fn num(&self, key: &str, x: f32, default: f32) -> f32 {
        match self.params.get(key) {
            Some(Param::Num(v)) => *v,
            Some(Param::Curve(c)) => c.sample(x),
            Some(Param::Bool(b)) => *b as u8 as f32,
            _ => default,
        }
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        match self.params.get(key) {
            Some(Param::Text(s)) => Some(s),
            _ => None,
        }
    }

    pub fn flag(&self, key: &str) -> bool {
        matches!(self.params.get(key), Some(Param::Bool(true)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    #[default]
    Normal,
    Add,
    Max,
    Multiply,
    Mask,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    #[serde(default)]
    pub blend: BlendMode,
    #[serde(default = "one")]
    pub opacity: f32,
    pub effects: Vec<EffectInstance>,
    /// Generated layers ("AI") are kept separate from human layers.
    #[serde(default)]
    pub generated: bool,
}

fn one() -> f32 {
    1.0
}

/// A `.mqseq` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sequence {
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub audio: Option<String>,
    #[serde(default)]
    pub audio_hash: Option<String>,
    pub duration_ms: u32,
    /// Frame period; 25 ms = 40 fps, 50 ms = 20 fps (FSEQ convention).
    pub frame_ms: u32,
    #[serde(default)]
    pub timing_tracks: Vec<TimingTrack>,
    pub layers: Vec<Layer>,
    /// Master brightness curve over the whole sequence (0..=1).
    #[serde(default)]
    pub master: Option<ValueCurve>,
    #[serde(default)]
    pub generated_by: Option<String>,
}

impl Sequence {
    pub fn new(name: &str, duration_ms: u32, frame_ms: u32) -> Self {
        Self {
            version: MQSEQ_VERSION,
            name: name.into(),
            audio: None,
            audio_hash: None,
            duration_ms,
            frame_ms,
            timing_tracks: vec![],
            layers: vec![],
            master: None,
            generated_by: None,
        }
    }

    pub fn frame_count(&self) -> u32 {
        self.duration_ms.div_ceil(self.frame_ms.max(1))
    }

    pub fn track(&self, kind: &str) -> Option<&TimingTrack> {
        self.timing_tracks.iter().find(|t| t.kind == kind)
    }

    pub fn validate(&self) -> Result<()> {
        if self.frame_ms == 0 || self.frame_ms > 1000 {
            return Err(ModelError::Invalid {
                what: "frame_ms",
                why: format!("{} not in 1..=1000", self.frame_ms),
            });
        }
        if self.version > MQSEQ_VERSION {
            return Err(ModelError::Invalid {
                what: "version",
                why: format!("{} is newer than supported {}", self.version, MQSEQ_VERSION),
            });
        }
        let mut ids = std::collections::HashSet::new();
        for l in &self.layers {
            for e in &l.effects {
                if e.end_ms <= e.start_ms {
                    return Err(ModelError::Invalid {
                        what: "effect",
                        why: format!("{} has end <= start", e.id),
                    });
                }
                if !ids.insert(e.id.as_str()) {
                    return Err(ModelError::Invalid {
                        what: "effect",
                        why: format!("duplicate id {}", e.id),
                    });
                }
            }
        }
        Ok(())
    }

    pub fn from_json(s: &str) -> Result<Self> {
        let seq: Sequence = serde_json::from_str(s)?;
        seq.validate()?;
        Ok(seq)
    }

    pub fn to_json(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    pub fn effects(&self) -> impl Iterator<Item = &EffectInstance> {
        self.layers.iter().flat_map(|l| l.effects.iter())
    }

    /// Merge freshly generated layers into this sequence, keeping every
    /// locked effect and every human layer untouched ("human edits are
    /// sacred", made per-effect).
    pub fn merge_generated(&mut self, generated: Vec<Layer>) {
        let mut locked: Vec<(String, EffectInstance)> = Vec::new();
        self.layers.retain(|l| {
            if l.generated {
                for e in &l.effects {
                    if e.locked {
                        locked.push((l.name.clone(), e.clone()));
                    }
                }
                false
            } else {
                true
            }
        });
        let mut new_layers = generated;
        for l in new_layers.iter_mut() {
            l.generated = true;
            // Drop generated effects that overlap a locked one on the same target.
            l.effects.retain(|e| {
                !locked.iter().any(|(_, k)| {
                    k.target == e.target && e.start_ms < k.end_ms && k.start_ms < e.end_ms
                })
            });
        }
        for (layer_name, e) in locked {
            match new_layers.iter_mut().find(|l| l.name == layer_name) {
                Some(l) => l.effects.push(e),
                None => new_layers.push(Layer {
                    name: layer_name,
                    blend: BlendMode::Normal,
                    opacity: 1.0,
                    effects: vec![e],
                    generated: true,
                }),
            }
        }
        for l in new_layers.iter_mut() {
            l.effects.sort_by_key(|e| e.start_ms);
        }
        self.layers.extend(new_layers);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fx(id: &str, target: &str, s: u32, e: u32) -> EffectInstance {
        EffectInstance {
            id: id.into(),
            kind: "on".into(),
            target: target.into(),
            start_ms: s,
            end_ms: e,
            params: Default::default(),
            palette: Default::default(),
            locked: false,
            generated_by: Some("t".into()),
            scene: None,
        }
    }

    #[test]
    fn curve_sampling() {
        let c = ValueCurve {
            points: vec![
                CurvePoint { x: 0.0, y: 0.0 },
                CurvePoint { x: 0.5, y: 10.0 },
                CurvePoint { x: 1.0, y: 0.0 },
            ],
        };
        assert_eq!(c.sample(0.25), 5.0);
        assert_eq!(c.sample(0.5), 10.0);
        assert_eq!(c.sample(2.0), 0.0);
    }

    #[test]
    fn json_roundtrip_and_validate() {
        let mut s = Sequence::new("t", 1000, 25);
        s.layers.push(Layer {
            name: "L".into(),
            blend: BlendMode::Normal,
            opacity: 1.0,
            effects: vec![fx("a", "roof", 0, 500)],
            generated: false,
        });
        let j = s.to_json().unwrap();
        assert_eq!(Sequence::from_json(&j).unwrap(), s);
        assert_eq!(s.frame_count(), 40);
        s.layers[0].effects.push(fx("a", "roof", 10, 20));
        assert!(s.validate().is_err());
    }

    #[test]
    fn merge_keeps_locked_and_human() {
        let mut s = Sequence::new("t", 10_000, 25);
        s.layers.push(Layer {
            name: "human".into(),
            blend: BlendMode::Normal,
            opacity: 1.0,
            effects: vec![fx("h1", "roof", 0, 1000)],
            generated: false,
        });
        let mut locked = fx("g1", "roof", 2000, 3000);
        locked.locked = true;
        s.layers.push(Layer {
            name: "AI".into(),
            blend: BlendMode::Normal,
            opacity: 1.0,
            effects: vec![locked, fx("g2", "roof", 4000, 5000)],
            generated: true,
        });

        let regen = vec![Layer {
            name: "AI".into(),
            blend: BlendMode::Normal,
            opacity: 1.0,
            effects: vec![fx("n1", "roof", 2500, 3500), fx("n2", "roof", 6000, 7000)],
            generated: true,
        }];
        s.merge_generated(regen);
        let ids: Vec<_> = s.effects().map(|e| e.id.as_str()).collect();
        assert!(ids.contains(&"h1"));
        assert!(ids.contains(&"g1"));
        assert!(ids.contains(&"n2"));
        assert!(!ids.contains(&"n1"), "overlaps locked effect");
        assert!(!ids.contains(&"g2"), "unlocked generated effect replaced");
    }
}
