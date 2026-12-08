//! Scenes → ordinary effects. The single place that turns a theme scene
//! into Marquee effects, shared by the editor (`POST /api/themes/apply`),
//! MCP (`apply_scene`) and generation (the worker receives [`WorkerStyle`],
//! built here, instead of re-deriving looks).
//!
//! Translation rules:
//! * **Sections** pick the look: `calm` for intro/verse/bridge/outro, `lift`
//!   for buildup/chorus/drop. Brightness follows the song (intro reveal,
//!   buildup ramp, outro fade) within the scene's level, so a quiet scene
//!   stays quiet in a loud chorus and colours never leave the scene.
//! * **Tiers**: pixel/segment lights (T0/T1) get the scene's own effects;
//!   paced bulbs (T2) washes or gentle pulses; keyframe lights (T3) slow
//!   washes; scene devices (T4) a level. On/off-only devices get `on`
//!   (no colour); non-lights get nothing.
//! * **Motion** (0..=1) becomes cycles, speed, rate or decay of supported
//!   effects. It is never a strobe rate: scene looks may not use flashing
//!   effects at all.
//! * **Roles**: a mapped role uses its palette and brightness; pathways and
//!   entrance lanterns stay restrained. Unmapped fixtures use the primary
//!   palette and default brightness.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use marquee_model::sequence::{BlendMode, Layer, Param};
use marquee_model::theme::{LookSpec, Scene, ThemeCollection, RESTRAINED_ROLES};
use marquee_model::{
    CurvePoint, Device, EffectInstance, Layout, Rgb, SceneRef, Sequence, Tier, ValueCurve,
};

use crate::effects::{EFFECTS, FLASHING};

/// Section labels the analysis produces. Anything else is treated as `verse`.
pub const LABELS: &[&str] = &[
    "intro", "verse", "bridge", "buildup", "chorus", "drop", "outro",
];

/// A parameter name with its valid range.
pub type ParamRange = (&'static str, f32, f32);

/// Parameters a scene look may set, with their valid ranges. Brightness is
/// not here: it comes from the scene's brightness levels.
pub const PARAMS: &[(&str, &[ParamRange])] = &[
    ("on", &[]),
    ("color_wash", &[("cycles", 0.05, 16.0)]),
    ("fade", &[("from", 0.0, 1.0), ("to", 0.0, 1.0)]),
    (
        "chase",
        &[
            ("width", 0.01, 1.0),
            ("cycles", 0.1, 64.0),
            ("reverse", 0.0, 1.0),
        ],
    ),
    ("twinkle", &[("density", 0.0, 1.0), ("rate", 0.05, 6.0)]),
    ("bars", &[("bands", 1.0, 32.0), ("speed", -4.0, 4.0)]),
    ("pulse", &[("decay", 0.5, 12.0), ("bpm", 20.0, 300.0)]),
    ("wave", &[("wavelength", 0.05, 4.0), ("speed", -4.0, 4.0)]),
    ("meteor", &[("tail", 0.01, 1.0), ("cycles", 0.1, 64.0)]),
];

const BOOL_PARAMS: &[&str] = &["reverse"];

/// Effects that use only the first palette colour (or step through it one
/// colour at a time) get the palette without `unlit` colours.
const SINGLE_COLOUR: &[&str] = &["on", "fade", "pulse", "meteor"];

fn check_look(sid: &str, slot: &str, l: &LookSpec) -> Vec<String> {
    let mut p = vec![];
    let at = format!("{sid} look {slot}");
    if !EFFECTS.contains(&l.kind.as_str()) {
        p.push(format!("{at}: unsupported effect {}", l.kind));
        return p;
    }
    if FLASHING.contains(&l.kind.as_str()) {
        p.push(format!(
            "{at}: {} flashes; scenes may not use flashing effects",
            l.kind
        ));
        return p;
    }
    let Some((_, allowed)) = PARAMS.iter().find(|(k, _)| *k == l.kind) else {
        p.push(format!(
            "{at}: {} cannot be used in a scene (it ignores the palette)",
            l.kind
        ));
        return p;
    };
    for (k, v) in &l.params {
        let Some((_, lo, hi)) = allowed.iter().find(|(n, ..)| n == k) else {
            p.push(format!("{at}: {} has no parameter {k}", l.kind));
            continue;
        };
        let ok = match v {
            Param::Num(x) => {
                !BOOL_PARAMS.contains(&k.as_str()) && x.is_finite() && (*lo..=*hi).contains(x)
            }
            Param::Bool(_) => BOOL_PARAMS.contains(&k.as_str()),
            Param::Curve(c) => {
                !c.points.is_empty()
                    && c.points
                        .iter()
                        .all(|q| (*lo..=*hi).contains(&q.y) && (0.0..=1.0).contains(&q.x))
            }
            Param::Text(_) => false,
        };
        if !ok {
            p.push(format!("{at}: {k} must be within {lo}..={hi}"));
        }
    }
    p
}

/// Every problem with a collection: structure (`ThemeCollection::check`)
/// plus effect types and parameter ranges.
pub fn check(t: &ThemeCollection) -> Vec<String> {
    let mut p = t.check();
    for s in &t.scenes {
        let sid = format!("{}:{}", t.id, s.id);
        p.extend(check_look(&sid, "calm", &s.looks.calm));
        p.extend(check_look(&sid, "lift", &s.looks.lift));
        if let Some(sp) = &s.looks.sparkle {
            p.extend(check_look(&sid, "sparkle", sp));
        }
    }
    p
}

/// How much a fixture can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    /// T0/T1 pixels or segments.
    Rich,
    /// T2 paced bulbs and strips.
    Paced,
    /// T3 keyframe devices.
    Key,
    /// T4 scene devices.
    Scene,
    /// On/off only: brightness, no colour.
    None,
}

pub const CLASSES: &[Class] = &[
    Class::Rich,
    Class::Paced,
    Class::Key,
    Class::Scene,
    Class::None,
];

impl Class {
    pub fn of(tier: Tier, color: bool) -> Self {
        if !color {
            return Class::None;
        }
        match tier {
            Tier::T0 | Tier::T1 => Class::Rich,
            Tier::T2 => Class::Paced,
            Tier::T3 => Class::Key,
            Tier::T4 => Class::Scene,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Class::Rich => "rich",
            Class::Paced => "paced",
            Class::Key => "key",
            Class::Scene => "scene",
            Class::None => "none",
        }
    }
}

/// What a fixture (or group) is, as far as scenes care.
#[derive(Debug, Clone, PartialEq)]
pub struct TargetInfo {
    pub class: Class,
    pub role: Option<String>,
}

fn is_light(d: &Device) -> bool {
    let audio_kind = d.config.get("kind").and_then(|k| k.as_str()) == Some("audio");
    d.enabled
        && !audio_kind
        && d.capabilities
            .iter()
            .any(|c| !matches!(c, marquee_model::Capability::AudioSink { .. }))
}

/// Light fixtures with their class and role. Fixtures mapped only to
/// speakers or disabled devices are left out entirely.
pub fn fixture_info(layout: &Layout, devices: &[Device]) -> BTreeMap<String, TargetInfo> {
    let roles = layout.fixture_roles();
    let mut out = BTreeMap::new();
    for f in &layout.fixtures {
        let ds: Vec<&Device> = f
            .map
            .iter()
            .filter_map(|m| devices.iter().find(|d| d.id == m.device))
            .filter(|d| is_light(d))
            .collect();
        if ds.is_empty() {
            continue;
        }
        let tier = ds.iter().map(|d| d.tier).max().unwrap_or(Tier::T3);
        let color = ds.iter().any(|d| d.is_color());
        out.insert(
            f.id.clone(),
            TargetInfo {
                class: Class::of(tier, color),
                role: roles.get(&f.id).cloned(),
            },
        );
    }
    out
}

/// A group (or fixture) id's class (the least capable member) and role
/// (only when every member shares it).
pub fn target_info(
    layout: &Layout,
    fx: &BTreeMap<String, TargetInfo>,
    target: &str,
) -> Option<TargetInfo> {
    let members: Vec<&TargetInfo> = layout
        .resolve(target)
        .iter()
        .filter_map(|f| fx.get(f))
        .collect();
    let first = members.first()?;
    let class = members.iter().map(|m| m.class).max().unwrap_or(first.class);
    let role = if members.iter().all(|m| m.role == first.role) {
        first.role.clone()
    } else {
        None
    };
    Some(TargetInfo { class, role })
}

/// One resolved effect: type, parameters (brightness included), bar-scaled
/// parameters and the exact colours to use.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Look {
    #[serde(rename = "type")]
    pub kind: String,
    pub params: BTreeMap<String, Param>,
    /// Parameter = round(bars in the span × value), at least 1.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub per_bar: BTreeMap<String, f32>,
    pub colors: Vec<Rgb>,
}

/// The base look for a section plus an optional sparkle accent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LookPair {
    pub base: Look,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sparkle: Option<Look>,
}

fn r3(x: f32) -> f32 {
    (x * 1000.0).round() / 1000.0
}

fn num(x: f32) -> Param {
    Param::Num(r3(x))
}

fn ramp(a: f32, b: f32) -> Param {
    Param::Curve(ValueCurve {
        points: vec![
            CurvePoint { x: 0.0, y: r3(a) },
            CurvePoint { x: 1.0, y: r3(b) },
        ],
    })
}

fn normalize_label(label: &str) -> &'static str {
    LABELS
        .iter()
        .copied()
        .find(|l| *l == label)
        .unwrap_or("verse")
}

fn is_lift(label: &str) -> bool {
    matches!(label, "buildup" | "chorus" | "drop")
}

/// Brightness over a section: reveal, settle and ramp within the level.
fn section_brightness(label: &str, level: f32, restrained: bool) -> Param {
    match label {
        "intro" => ramp(level * 0.25, level),
        "outro" => ramp(level, 0.0),
        _ if restrained => num(level),
        "verse" => num(level * 0.85),
        "bridge" => num(level * 0.75),
        "buildup" => ramp(level * 0.7, level),
        _ => num(level),
    }
}

fn without_unlit(theme: &ThemeCollection, scene: &Scene, colors: Vec<Rgb>) -> Vec<Rgb> {
    let unlit: Vec<Rgb> = scene.unlit.iter().filter_map(|c| theme.color(c)).collect();
    let kept: Vec<Rgb> = colors
        .iter()
        .copied()
        .filter(|c| !unlit.contains(c))
        .collect();
    if kept.is_empty() {
        colors
    } else {
        kept
    }
}

/// Colours for an effect type on a fixture class: the role palette (or the
/// primary palette), minus unlit colours unless the effect is a pixel
/// pattern that can show them as dark gaps.
pub fn palette_for(
    theme: &ThemeCollection,
    scene: &Scene,
    role: Option<&str>,
    class: Class,
    kind: &str,
) -> Vec<Rgb> {
    let p = theme.role_palette(scene, role);
    if class == Class::Rich && !SINGLE_COLOUR.contains(&kind) {
        p
    } else {
        without_unlit(theme, scene, p)
    }
}

/// A parameter name and value.
type ParamValue = (&'static str, f32);

/// Motion-derived defaults for the parameters a look did not set: plain
/// values, and values given per bar.
fn motion_defaults(kind: &str, m: f32, lift: bool) -> (Vec<ParamValue>, Vec<ParamValue>) {
    let k = if lift { 1.25 } else { 1.0 };
    match kind {
        "color_wash" => (
            vec![("cycles", (0.25 + 1.0 * m) * if lift { 1.5 } else { 1.0 })],
            vec![],
        ),
        "wave" => (
            vec![("speed", (0.1 + 0.8 * m) * k), ("wavelength", 0.6)],
            vec![],
        ),
        "chase" => (
            vec![("width", 0.2)],
            vec![("cycles", (0.25 + 0.75 * m) * k)],
        ),
        "meteor" => (vec![("tail", 0.3)], vec![("cycles", (0.25 + 0.75 * m) * k)]),
        "bars" => (vec![("speed", (0.1 + 0.5 * m) * k), ("bands", 4.0)], vec![]),
        "twinkle" => (vec![("rate", 0.3 + 1.2 * m), ("density", 0.2)], vec![]),
        "pulse" => (vec![("decay", 2.0 + 4.0 * m)], vec![]),
        _ => (vec![], vec![]),
    }
}

fn from_spec(
    theme: &ThemeCollection,
    scene: &Scene,
    spec: &LookSpec,
    role: Option<&str>,
    lift: bool,
) -> Look {
    let (defaults, per_bar) = motion_defaults(&spec.kind, scene.motion, lift);
    let mut params: BTreeMap<String, Param> = spec.params.clone();
    for (k, v) in defaults {
        params.entry(k.into()).or_insert(num(v));
    }
    let per_bar: BTreeMap<String, f32> = per_bar
        .into_iter()
        .filter(|(k, _)| !spec.params.contains_key(*k))
        .map(|(k, v)| (k.to_string(), r3(v)))
        .collect();
    let colors = if spec.colors.is_empty() {
        palette_for(theme, scene, role, Class::Rich, &spec.kind)
    } else {
        theme.colors_for(&spec.colors)
    };
    Look {
        kind: spec.kind.clone(),
        params,
        per_bar,
        colors,
    }
}

fn simple(kind: &str, params: Vec<(&str, Param)>, colors: Vec<Rgb>) -> Look {
    Look {
        kind: kind.into(),
        params: params
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
        per_bar: BTreeMap::new(),
        colors,
    }
}

/// The look for one fixture class and role in one section.
pub fn look(
    theme: &ThemeCollection,
    scene: &Scene,
    role: Option<&str>,
    label: &str,
    class: Class,
) -> LookPair {
    let label = normalize_label(label);
    let m = scene.motion;
    let level = scene.level(role);
    let restrained = role.is_some_and(|r| RESTRAINED_ROLES.contains(&r));
    let lift = is_lift(label) && !restrained;
    let bri = section_brightness(label, level, restrained);
    let pal = |kind: &str| palette_for(theme, scene, role, class, kind);
    let wash = |cycles: f32| {
        simple(
            "color_wash",
            vec![("cycles", num(cycles)), ("brightness", bri.clone())],
            pal("color_wash"),
        )
    };

    let base = match class {
        Class::None | Class::Scene => simple("on", vec![("brightness", bri.clone())], pal("on")),
        Class::Key => wash((0.25 + 0.25 * m).min(0.5)),
        _ if restrained => wash(0.25),
        Class::Paced => {
            if lift && m >= 0.5 {
                simple(
                    "pulse",
                    vec![("decay", num(2.0 + 3.0 * m)), ("brightness", bri.clone())],
                    pal("pulse"),
                )
            } else {
                wash((0.25 + 0.75 * m) * if lift { 1.5 } else { 1.0 })
            }
        }
        Class::Rich => {
            let spec = if lift {
                &scene.looks.lift
            } else {
                &scene.looks.calm
            };
            let mut l = from_spec(theme, scene, spec, role, lift);
            l.params.insert("brightness".into(), bri.clone());
            l
        }
    };
    let sparkle = match (&scene.looks.sparkle, class) {
        (Some(sp), Class::Rich) if !restrained && !matches!(label, "intro" | "outro") => {
            let mut l = from_spec(theme, scene, sp, role, lift);
            if !lift {
                if let Some(Param::Num(d)) = l.params.get("density").cloned() {
                    l.params.insert("density".into(), num(d * 0.6));
                }
            }
            l.params.insert("brightness".into(), num(level));
            Some(l)
        }
        _ => None,
    };
    LookPair { base, sparkle }
}

/// Everything the Python auto-sequencer needs to generate a sequence in a
/// scene's style, resolved here so the worker never re-derives looks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerStyle {
    pub scene: SceneRef,
    /// Fixture id → role, for mapped fixtures.
    pub roles: BTreeMap<String, String>,
    /// Fixtures that are on/off only (class `none`).
    pub colorless: Vec<String>,
    /// role (or `default`) → section label → class → looks.
    pub looks: BTreeMap<String, BTreeMap<String, BTreeMap<String, LookPair>>>,
    /// Drum/onset accents fit energetic scenes only.
    pub motifs: bool,
}

pub fn worker_style(
    theme: &ThemeCollection,
    scene: &Scene,
    layout: &Layout,
    devices: &[Device],
) -> WorkerStyle {
    let fx = fixture_info(layout, devices);
    let roles: BTreeMap<String, String> = fx
        .iter()
        .filter_map(|(f, i)| i.role.clone().map(|r| (f.clone(), r)))
        .collect();
    let used: BTreeSet<Option<String>> = std::iter::once(None)
        .chain(roles.values().cloned().map(Some))
        .collect();
    let mut looks = BTreeMap::new();
    for role in used {
        let mut by_label = BTreeMap::new();
        for label in LABELS {
            let by_class: BTreeMap<String, LookPair> = CLASSES
                .iter()
                .map(|c| {
                    (
                        c.key().to_string(),
                        look(theme, scene, role.as_deref(), label, *c),
                    )
                })
                .collect();
            by_label.insert(label.to_string(), by_class);
        }
        looks.insert(role.unwrap_or_else(|| "default".into()), by_label);
    }
    WorkerStyle {
        scene: theme.scene_ref(scene),
        roles,
        colorless: fx
            .iter()
            .filter(|(_, i)| i.class == Class::None)
            .map(|(f, _)| f.clone())
            .collect(),
        looks,
        motifs: scene.motion >= 0.3,
    }
}

// ---------------------------------------------------------------------------
// Applying a scene to an existing sequence
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Replace palettes only; types, parameters, targets and timing stay.
    Palette,
    /// Palette plus the scene's effects, brightness and motion.
    Full,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Scope {
    Effect {
        effect: String,
    },
    /// An analysed section, by index into [`sections`].
    Section {
        index: usize,
    },
    Range {
        start_ms: u32,
        end_ms: u32,
    },
    Sequence,
}

/// Who is applying: the editor (a person) or an MCP client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    #[default]
    Editor,
    Mcp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyOpts {
    pub mode: Mode,
    pub scope: Scope,
    /// Fixture or group ids; `None` = every light.
    #[serde(default)]
    pub targets: Option<Vec<String>>,
    /// Also overwrite locked (hand-edited) effects. Never honoured for MCP.
    #[serde(default)]
    pub replace_locked: bool,
    #[serde(default)]
    pub origin: Origin,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// Effects whose palette was replaced.
    pub recolored: usize,
    /// Effects restyled in place (full scene on one effect).
    pub restyled: usize,
    /// Effects removed because the scene replaced them.
    pub removed: usize,
    /// Effects shortened (or split) because they cross the range edge.
    pub clipped: usize,
    /// New effects the scene added.
    pub added: usize,
    /// Locked effects left untouched.
    pub kept_locked: usize,
    /// Effects left alone, with the reason.
    pub skipped: Vec<String>,
}

pub const SCENE_LAYER: &str = "Scene";
pub const SPARKLE_LAYER: &str = "Scene sparkle";
const MCP_LAYER: &str = "AI scene (mcp)";
const MCP_SPARKLE_LAYER: &str = "AI scene sparkle (mcp)";
const MIN_SPAN_MS: u32 = 100;

/// Sections as `(start, end, label)`, from the `sections` timing track, or
/// the whole sequence as one verse.
pub fn sections(seq: &Sequence) -> Vec<(u32, u32, String)> {
    let Some(t) = seq.track("sections") else {
        return vec![(0, seq.duration_ms, "verse".into())];
    };
    let mut marks = t.marks.clone();
    marks.sort_by_key(|m| m.start_ms);
    let mut out = vec![];
    for (i, m) in marks.iter().enumerate() {
        let next = marks
            .get(i + 1)
            .map(|n| n.start_ms)
            .unwrap_or(seq.duration_ms);
        let end = m.end_ms.unwrap_or(next).min(seq.duration_ms);
        if end > m.start_ms {
            out.push((m.start_ms, end, m.label.clone()));
        }
    }
    if out.is_empty() {
        out.push((0, seq.duration_ms, "verse".into()));
    }
    out
}

fn bars_in(seq: &Sequence, s: u32, e: u32) -> f32 {
    match seq.track("bars") {
        Some(t) if !t.marks.is_empty() => t
            .marks
            .iter()
            .filter(|m| m.start_ms >= s && m.start_ms < e)
            .count() as f32,
        _ => (e - s) as f32 / 2000.0,
    }
}

fn materialize(
    look: &Look,
    seq: &Sequence,
    s: u32,
    e: u32,
    rotate: usize,
) -> (String, BTreeMap<String, Param>, Vec<Rgb>) {
    let mut params = look.params.clone();
    let bars = bars_in(seq, s, e);
    for (k, v) in &look.per_bar {
        params.insert(k.clone(), num((bars * v).round().max(1.0)));
    }
    let mut colors = look.colors.clone();
    if !colors.is_empty() {
        let r = rotate % colors.len();
        colors.rotate_left(r);
    }
    (look.kind.clone(), params, colors)
}

fn unique_id(taken: &mut BTreeSet<String>, prefix: &str) -> String {
    let mut n = taken.len() + 1;
    loop {
        let id = format!("{prefix}-{n}");
        if taken.insert(id.clone()) {
            return id;
        }
        n += 1;
    }
}

/// Subtract `blocked` intervals from `[s, e)`.
fn subtract(s: u32, e: u32, blocked: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let mut out = vec![(s, e)];
    for &(bs, be) in blocked {
        out = out
            .into_iter()
            .flat_map(|(a, b)| {
                if be <= a || bs >= b {
                    vec![(a, b)]
                } else {
                    let mut v = vec![];
                    if bs > a {
                        v.push((a, bs));
                    }
                    if be < b {
                        v.push((be, b));
                    }
                    v
                }
            })
            .collect();
    }
    out.into_iter()
        .filter(|(a, b)| b - a >= MIN_SPAN_MS)
        .collect()
}

/// Apply a scene to `seq` in place. On error `seq` is unchanged.
pub fn apply(
    seq: &mut Sequence,
    layout: &Layout,
    devices: &[Device],
    theme: &ThemeCollection,
    scene: &Scene,
    opts: &ApplyOpts,
) -> Result<Summary, String> {
    let mut work = seq.clone();
    let summary = apply_inner(&mut work, layout, devices, theme, scene, opts)?;
    work.validate().map_err(|e| e.to_string())?;
    *seq = work;
    Ok(summary)
}

fn apply_inner(
    seq: &mut Sequence,
    layout: &Layout,
    devices: &[Device],
    theme: &ThemeCollection,
    scene: &Scene,
    opts: &ApplyOpts,
) -> Result<Summary, String> {
    let fx = fixture_info(layout, devices);
    let provenance = theme.scene_ref(scene);
    let mcp = opts.origin == Origin::Mcp;
    let replace_locked = opts.replace_locked && !mcp;
    let mut sum = Summary::default();

    // Which fixtures are in scope.
    let scope_fixtures: BTreeSet<String> = match &opts.targets {
        None => fx.keys().cloned().collect(),
        Some(ts) => {
            let mut set = BTreeSet::new();
            for t in ts {
                let r = layout.resolve(t);
                if r.is_empty() {
                    return Err(format!("unknown fixture or group {t}"));
                }
                set.extend(r.into_iter().filter(|f| fx.contains_key(f)));
            }
            set
        }
    };
    if scope_fixtures.is_empty() {
        return Err("no lights in scope".into());
    }
    let in_scope = |target: &str| {
        let r = layout.resolve(target);
        !r.is_empty()
            && r.iter()
                .all(|f| scope_fixtures.contains(f) || !fx.contains_key(f))
            && r.iter().any(|f| scope_fixtures.contains(f))
    };

    // One effect.
    if let Scope::Effect { effect } = &opts.scope {
        let e = seq
            .effects()
            .find(|e| &e.id == effect)
            .ok_or_else(|| format!("no effect {effect}"))?
            .clone();
        if e.locked && mcp {
            return Err(format!(
                "{effect} is locked (hand-edited); MCP clients cannot change it"
            ));
        }
        let info = target_info(layout, &fx, &e.target)
            .ok_or_else(|| format!("{} is not a light", e.target))?;
        let mut new = e.clone();
        match opts.mode {
            Mode::Palette => {
                if info.class == Class::None {
                    return Err(format!("{} is on/off only and has no colour", e.target));
                }
                new.palette.colors =
                    palette_for(theme, scene, info.role.as_deref(), info.class, &e.kind);
                sum.recolored = 1;
            }
            Mode::Full => {
                let label = section_label_at(seq, e.start_ms);
                let pair = look(theme, scene, info.role.as_deref(), &label, info.class);
                let (kind, params, colors) = materialize(&pair.base, seq, e.start_ms, e.end_ms, 0);
                new.kind = kind;
                new.params = params;
                new.palette.colors = colors;
                sum.restyled = 1;
            }
        }
        new.scene = Some(provenance);
        if mcp {
            new.generated_by = Some("mcp".into());
        }
        if let Some(slot) = seq
            .layers
            .iter_mut()
            .flat_map(|l| l.effects.iter_mut())
            .find(|x| &x.id == effect)
        {
            *slot = new;
        }
        return Ok(sum);
    }

    let (rs, re) = match opts.scope {
        Scope::Range { start_ms, end_ms } => (start_ms, end_ms),
        Scope::Section { index } => {
            let secs = sections(seq);
            let (s, e, _) = secs
                .get(index)
                .ok_or_else(|| format!("section {index} out of range (0..{})", secs.len()))?;
            (*s, *e)
        }
        _ => (0, seq.duration_ms),
    };
    if re <= rs || re > seq.duration_ms {
        return Err(format!(
            "range {rs}..{re} ms is outside the sequence (0..{} ms)",
            seq.duration_ms
        ));
    }

    if opts.mode == Mode::Palette {
        for l in seq.layers.iter_mut() {
            for e in l.effects.iter_mut() {
                if !in_scope(&e.target) || e.end_ms <= rs || e.start_ms >= re {
                    continue;
                }
                if e.start_ms < rs || e.end_ms > re {
                    sum.skipped
                        .push(format!("{}: crosses the edge of the range", e.id));
                    continue;
                }
                if e.locked && !replace_locked {
                    sum.kept_locked += 1;
                    continue;
                }
                let Some(info) = target_info(layout, &fx, &e.target) else {
                    continue;
                };
                if info.class == Class::None {
                    sum.skipped
                        .push(format!("{}: on/off only, no colour", e.id));
                    continue;
                }
                e.palette.colors =
                    palette_for(theme, scene, info.role.as_deref(), info.class, &e.kind);
                e.scene = Some(provenance.clone());
                if mcp {
                    e.generated_by = Some("mcp".into());
                }
                sum.recolored += 1;
            }
        }
        return Ok(sum);
    }

    // Full scene over a range: clear the range on scoped targets (keeping
    // locked effects unless told otherwise), then lay the scene down.
    let mut taken: BTreeSet<String> = seq.effects().map(|e| e.id.clone()).collect();
    let mut blocked: BTreeMap<String, Vec<(u32, u32)>> = BTreeMap::new();
    for l in seq.layers.iter_mut() {
        let mut keep: Vec<EffectInstance> = Vec::with_capacity(l.effects.len());
        for e in l.effects.drain(..) {
            if !in_scope(&e.target) || e.end_ms <= rs || e.start_ms >= re {
                keep.push(e);
                continue;
            }
            if e.locked && !replace_locked {
                sum.kept_locked += 1;
                for f in layout.resolve(&e.target) {
                    blocked.entry(f).or_default().push((e.start_ms, e.end_ms));
                }
                keep.push(e);
                continue;
            }
            let before = e.start_ms < rs;
            let after = e.end_ms > re;
            if !before && !after {
                sum.removed += 1;
                continue;
            }
            sum.clipped += 1;
            if before {
                let mut a = e.clone();
                a.end_ms = rs;
                keep.push(a);
            }
            if after {
                let mut b = e.clone();
                b.start_ms = re;
                if before {
                    b.id = unique_id(&mut taken, &e.id);
                }
                keep.push(b);
            }
        }
        l.effects = keep;
    }

    let secs: Vec<(u32, u32, String)> = sections(seq)
        .into_iter()
        .filter_map(|(s, e, lab)| {
            let (a, b) = (s.max(rs), e.min(re));
            (b > a).then_some((a, b, lab))
        })
        .collect();
    let (layer_name, sparkle_name) = if mcp {
        (MCP_LAYER, MCP_SPARKLE_LAYER)
    } else {
        (SCENE_LAYER, SPARKLE_LAYER)
    };
    let mut base_fx = vec![];
    let mut sparkle_fx = vec![];
    let new_fx =
        |id: String,
         f: &str,
         s: u32,
         e: u32,
         (kind, params, colors): (String, BTreeMap<String, Param>, Vec<Rgb>)| {
            EffectInstance {
                id,
                kind,
                target: f.into(),
                start_ms: s,
                end_ms: e,
                params,
                palette: marquee_model::Palette { colors },
                locked: !mcp,
                generated_by: mcp.then(|| "mcp".into()),
                scene: Some(provenance.clone()),
            }
        };
    for (si, (s, e, label)) in secs.iter().enumerate() {
        for f in &scope_fixtures {
            let info = &fx[f];
            let pair = look(theme, scene, info.role.as_deref(), label, info.class);
            for (a, b) in subtract(*s, *e, blocked.get(f).map(|v| v.as_slice()).unwrap_or(&[])) {
                let id = unique_id(&mut taken, "scene");
                base_fx.push(new_fx(id, f, a, b, materialize(&pair.base, seq, a, b, si)));
                if let Some(sp) = &pair.sparkle {
                    let id = unique_id(&mut taken, "scene");
                    sparkle_fx.push(new_fx(id, f, a, b, materialize(sp, seq, a, b, 0)));
                }
            }
        }
    }
    sum.added = base_fx.len() + sparkle_fx.len();
    let generated = mcp;
    for (name, effects, blend, opacity) in [
        (layer_name, base_fx, BlendMode::Normal, 1.0),
        (sparkle_name, sparkle_fx, BlendMode::Add, 0.7),
    ] {
        if effects.is_empty() {
            continue;
        }
        match seq.layers.iter_mut().find(|l| l.name == name) {
            Some(l) => {
                l.effects.extend(effects);
                l.effects.sort_by_key(|e| e.start_ms);
            }
            None => seq.layers.push(Layer {
                name: name.into(),
                blend,
                opacity,
                effects,
                generated,
            }),
        }
    }
    Ok(sum)
}

/// The section label at `t`.
pub fn section_label_at(seq: &Sequence, t: u32) -> String {
    sections(seq)
        .into_iter()
        .find(|(s, e, _)| *s <= t && t < *e)
        .map(|(_, _, l)| l)
        .unwrap_or_else(|| "verse".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use marquee_model::layout::{BufferStyle, Group};
    use marquee_model::sequence::{TimingMark, TimingTrack};
    use marquee_model::theme::ThemeLibrary;
    use marquee_model::{Capability, Fixture, Point3, TimingProfile};

    const T: &str = "christmas-at-hogwarts";

    fn lib() -> ThemeLibrary {
        ThemeLibrary::bundled()
    }

    fn dev(id: &str, tier: Tier, caps: Vec<Capability>, kind: &str) -> Device {
        Device {
            id: id.into(),
            name: id.into(),
            driver: "sim".into(),
            address: String::new(),
            capabilities: caps,
            tier,
            timing: TimingProfile::estimate(tier.default_rate_hz(), 50.0),
            model: None,
            enabled: true,
            config: serde_json::json!({ "kind": kind }),
        }
    }

    /// A small rig with every tier: pixel roofline, segmented path, paced
    /// sconce, keyframe spot, scene device, on/off plug and a speaker.
    fn rig() -> (Layout, Vec<Device>) {
        let p = |x| Point3 { x, y: 0.0, z: 0.0 };
        let layout = Layout {
            fixtures: vec![
                Fixture::line("roof", "Roof", 20, p(0.0), p(10.0), "roof"),
                Fixture::line("path", "Path", 10, p(0.0), p(5.0), "path"),
                Fixture::single("sconce", "Sconce", p(1.0), "sconce"),
                Fixture::single("spot", "Spot", p(2.0), "spot"),
                Fixture::single("scenelight", "Scene light", p(3.0), "scenelight"),
                Fixture::single("plug", "Plug", p(4.0), "plug"),
                Fixture::single("speaker", "Speaker", p(5.0), "speaker"),
            ],
            groups: vec![Group {
                id: "porch".into(),
                name: "Porch".into(),
                members: vec!["sconce".into(), "spot".into()],
                buffer_style: BufferStyle::PerModel,
            }],
            background: None,
            roles: Default::default(),
        };
        let rgb = || vec![Capability::Onoff, Capability::Dimmer, Capability::Rgb];
        let devices = vec![
            dev(
                "roof",
                Tier::T1,
                vec![
                    Capability::Rgb,
                    Capability::Pixels {
                        n: 20,
                        order: "rgb".into(),
                    },
                ],
                "pixel_strip",
            ),
            dev(
                "path",
                Tier::T1,
                vec![Capability::Rgb, Capability::Segments { n: 10 }],
                "ground_lights",
            ),
            dev("sconce", Tier::T2, rgb(), "bulb"),
            dev("spot", Tier::T3, rgb(), "spotlight"),
            dev("scenelight", Tier::T4, rgb(), "bulb"),
            dev("plug", Tier::T4, vec![Capability::Onoff], "plug"),
            dev(
                "speaker",
                Tier::T4,
                vec![Capability::AudioSink {
                    protocol: "dlna".into(),
                }],
                "audio",
            ),
        ];
        (layout, devices)
    }

    fn fx(id: &str, target: &str, s: u32, e: u32, generated: bool) -> EffectInstance {
        EffectInstance {
            id: id.into(),
            kind: "chase".into(),
            target: target.into(),
            start_ms: s,
            end_ms: e,
            params: [("width".to_string(), Param::Num(0.3))].into(),
            palette: marquee_model::Palette {
                colors: vec![Rgb::new(1, 2, 3)],
            },
            locked: false,
            generated_by: generated.then(|| "marquee-auto/0.1".into()),
            scene: None,
        }
    }

    /// 40 s: intro, verse, chorus, outro; bars every 2 s; an AI layer and a
    /// locked hand-made effect on the roof.
    fn song() -> Sequence {
        let mut s = Sequence::new("song", 40_000, 25);
        let mark = |a: u32, l: &str| TimingMark {
            start_ms: a,
            end_ms: None,
            label: l.into(),
        };
        s.timing_tracks.push(TimingTrack {
            name: "Sections".into(),
            kind: "sections".into(),
            marks: vec![
                mark(0, "intro"),
                mark(10_000, "verse"),
                mark(20_000, "chorus"),
                mark(30_000, "outro"),
            ],
        });
        s.timing_tracks.push(TimingTrack {
            name: "Bars".into(),
            kind: "bars".into(),
            marks: (0..20).map(|i| mark(i * 2000, "")).collect(),
        });
        s.layers.push(Layer {
            name: "AI base".into(),
            blend: BlendMode::Normal,
            opacity: 1.0,
            effects: vec![
                fx("a1", "roof", 0, 20_000, true),
                fx("a2", "roof", 20_000, 40_000, true),
                fx("a3", "sconce", 0, 40_000, true),
                fx("a4", "plug", 0, 40_000, true),
            ],
            generated: true,
        });
        let mut mine = fx("h1", "roof", 22_000, 24_000, false);
        mine.locked = true;
        s.layers.push(Layer {
            name: "Mine".into(),
            blend: BlendMode::Normal,
            opacity: 1.0,
            effects: vec![mine],
            generated: false,
        });
        s
    }

    fn opts(mode: Mode, scope: Scope) -> ApplyOpts {
        ApplyOpts {
            mode,
            scope,
            targets: None,
            replace_locked: false,
            origin: Origin::Editor,
        }
    }

    #[test]
    fn bundled_themes_pass_effect_checks() {
        for t in &lib().themes {
            assert!(check(t).is_empty(), "{:?}", check(t));
        }
    }

    #[test]
    fn unsupported_effects_and_params_are_rejected() {
        let mut t = lib().themes.remove(0);
        let s = &mut t.scenes[0].looks;
        s.calm.kind = "laser".into();
        s.lift.kind = "shimmer".into();
        s.sparkle = Some(LookSpec {
            kind: "rainbow".into(),
            params: Default::default(),
            colors: vec![],
        });
        let p = check(&t).join("\n");
        assert!(p.contains("unsupported effect laser"), "{p}");
        assert!(p.contains("shimmer flashes"), "{p}");
        assert!(p.contains("ignores the palette"), "{p}");

        let mut t = lib().themes.remove(0);
        let calm = &mut t.scenes[1].looks.calm; // wave
        calm.params.insert("wavelength".into(), Param::Num(9.0));
        calm.params.insert("hz".into(), Param::Num(4.0));
        calm.params.insert("brightness".into(), Param::Num(1.0));
        let p = check(&t).join("\n");
        assert!(p.contains("wavelength must be within"), "{p}");
        assert!(p.contains("wave has no parameter hz"), "{p}");
        assert!(p.contains("wave has no parameter brightness"), "{p}");
    }

    /// No scene, section, role or tier ever produces a flashing effect, and
    /// each tier only gets effects it can show.
    #[test]
    fn looks_respect_tiers_and_never_flash() {
        let l = lib();
        let t = l.theme(T).unwrap();
        for s in &t.scenes {
            for role in [
                None,
                Some("roofline"),
                Some("pathway"),
                Some("entrance_lantern"),
            ] {
                for label in LABELS.iter().chain(["mystery"].iter()) {
                    for c in CLASSES {
                        let pair = look(t, s, role, label, *c);
                        for lk in std::iter::once(&pair.base).chain(pair.sparkle.iter()) {
                            assert!(
                                !FLASHING.contains(&lk.kind.as_str()),
                                "{} {label} {c:?}",
                                s.id
                            );
                            assert!(!lk.colors.is_empty());
                        }
                        let k = pair.base.kind.as_str();
                        match c {
                            Class::Scene | Class::None => assert_eq!(k, "on"),
                            Class::Key => assert_eq!(k, "color_wash"),
                            Class::Paced => assert!(matches!(k, "color_wash" | "pulse"), "{k}"),
                            Class::Rich => {}
                        }
                        if *c != Class::Rich {
                            assert!(pair.sparkle.is_none());
                        }
                        if matches!(role, Some("pathway" | "entrance_lantern")) {
                            assert!(matches!(k, "color_wash" | "on"), "restrained {k}");
                            assert!(pair.sparkle.is_none());
                        }
                    }
                }
            }
        }
    }

    /// Scene identity holds in every section: colours come only from the
    /// collection colours the scene names.
    #[test]
    fn scene_colours_stay_in_family() {
        let l = lib();
        let t = l.theme(T).unwrap();
        for s in &t.scenes {
            let mut allowed: std::collections::HashSet<Rgb> = t.palette(s).into_iter().collect();
            for ids in s.roles.values() {
                allowed.extend(t.colors_for(ids));
            }
            for label in LABELS {
                for c in CLASSES {
                    for role in [None, Some("roofline")] {
                        let p = look(t, s, role, label, *c);
                        for col in p
                            .base
                            .colors
                            .iter()
                            .chain(p.sparkle.iter().flat_map(|x| x.colors.iter()))
                        {
                            assert!(allowed.contains(col), "{} {label}: {}", s.id, col.to_hex());
                        }
                    }
                }
            }
        }
        // A quiet scene stays quiet in the chorus.
        let eve = t.scene("christmas-eve-candlelight").unwrap();
        let chorus = look(t, eve, None, "chorus", Class::Rich).base;
        assert_eq!(chorus.kind, "color_wash");
        assert_eq!(chorus.params["brightness"], Param::Num(0.35));
        // Hufflepuff charcoal never becomes a single-colour fill.
        let h = t.scene("house-hufflepuff").unwrap();
        let charcoal = t.color("hufflepuff-charcoal").unwrap();
        for c in [Class::Paced, Class::Key, Class::Scene, Class::None] {
            assert!(!look(t, h, None, "verse", c).base.colors.contains(&charcoal));
        }
        assert!(
            look(t, h, None, "chorus", Class::Rich)
                .base
                .colors
                .contains(&charcoal),
            "dark gaps on pixels"
        );
    }

    #[test]
    fn palette_only_on_one_effect_preserves_everything_else() {
        let (layout, devices) = rig();
        let l = lib();
        let (t, s) = l.resolve(&format!("{T}:great-hall")).unwrap();
        let mut seq = song();
        let before = seq.clone();
        let sum = apply(
            &mut seq,
            &layout,
            &devices,
            t,
            s,
            &opts(
                Mode::Palette,
                Scope::Effect {
                    effect: "a1".into(),
                },
            ),
        )
        .unwrap();
        assert_eq!(sum.recolored, 1);
        let a = seq.effects().find(|e| e.id == "a1").unwrap();
        let b = before.effects().find(|e| e.id == "a1").unwrap();
        assert_eq!(
            (&a.kind, &a.target, a.start_ms, a.end_ms, &a.params),
            (&b.kind, &b.target, b.start_ms, b.end_ms, &b.params)
        );
        assert_eq!(a.palette.colors, t.palette(s), "exact ordered palette");
        assert_eq!(a.scene.as_ref().unwrap().key(), format!("{T}:great-hall"));
        // Nothing else changed.
        for (x, y) in seq
            .effects()
            .zip(before.effects())
            .filter(|(x, _)| x.id != "a1")
        {
            assert_eq!(x, y);
        }
        // On/off-only targets get no colour.
        let mut seq2 = song();
        assert!(apply(
            &mut seq2,
            &layout,
            &devices,
            t,
            s,
            &opts(
                Mode::Palette,
                Scope::Effect {
                    effect: "a4".into()
                }
            )
        )
        .is_err());
        assert_eq!(seq2, song(), "unchanged on error");
    }

    #[test]
    fn full_scene_on_one_effect_restyles_in_place() {
        let (layout, devices) = rig();
        let l = lib();
        let (t, s) = l.resolve(&format!("{T}:spellbound")).unwrap();
        let mut seq = song();
        apply(
            &mut seq,
            &layout,
            &devices,
            t,
            s,
            &opts(
                Mode::Full,
                Scope::Effect {
                    effect: "a2".into(),
                },
            ),
        )
        .unwrap();
        let e = seq.effects().find(|e| e.id == "a2").unwrap();
        assert_eq!(
            (e.start_ms, e.end_ms, e.target.as_str()),
            (20_000, 40_000, "roof")
        );
        assert_eq!(e.kind, "meteor", "chorus → lift look");
        assert_eq!(
            e.params["cycles"],
            Param::Num(12.0),
            "10 bars × (0.25 + 0.75 × 0.9) × 1.25 lift"
        );
    }

    #[test]
    fn full_scene_over_the_sequence_is_valid_and_keeps_locked_work() {
        let (layout, devices) = rig();
        let l = lib();
        let (t, s) = l.resolve(&format!("{T}:hedwigs-flight")).unwrap();
        let mut seq = song();
        let sum = apply(
            &mut seq,
            &layout,
            &devices,
            t,
            s,
            &opts(Mode::Full, Scope::Sequence),
        )
        .unwrap();
        seq.validate().unwrap();
        assert_eq!(sum.kept_locked, 1);
        assert_eq!(sum.removed, 4);
        let ids: Vec<&str> = seq.effects().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ids.len(),
            ids.iter().collect::<BTreeSet<_>>().len(),
            "unique ids"
        );
        assert!(ids.contains(&"h1"));
        let human = seq.effects().find(|e| e.id == "h1").unwrap().clone();
        for e in seq.effects().filter(|e| e.scene.is_some()) {
            assert!(e.end_ms <= seq.duration_ms && e.start_ms < e.end_ms);
            assert_ne!(e.target, "speaker", "non-lights get nothing");
            assert!(
                e.locked && e.generated_by.is_none(),
                "editor work is human-authored"
            );
            if e.target == "roof" {
                assert!(
                    e.end_ms <= human.start_ms || e.start_ms >= human.end_ms,
                    "{} overlaps the locked effect",
                    e.id
                );
            }
            if e.target == "plug" {
                assert_eq!(e.kind, "on");
            }
            if e.target == "spot" {
                assert_eq!(e.kind, "color_wash");
            }
        }
        let scene_layer = seq.layers.iter().find(|l| l.name == SCENE_LAYER).unwrap();
        assert!(!scene_layer.generated);
        assert!(seq.layers.iter().any(|l| l.name == SPARKLE_LAYER));

        // Provenance survives JSON, and rendering needs no catalog.
        let j = seq.to_json().unwrap();
        assert!(j.contains("\"theme\": \"christmas-at-hogwarts\""));
        let back = Sequence::from_json(&j).unwrap();
        assert_eq!(back, seq);

        // Regeneration keeps the human scene layer.
        let mut regen = back.clone();
        regen.merge_generated(vec![Layer {
            name: "AI base".into(),
            blend: BlendMode::Normal,
            opacity: 1.0,
            effects: vec![fx("n1", "roof", 0, 1000, true)],
            generated: true,
        }]);
        assert_eq!(
            regen.effects().filter(|e| e.scene.is_some()).count(),
            seq.effects().filter(|e| e.scene.is_some()).count()
        );

        // Through the normal pipeline for every tier.
        let show = crate::render_show(&layout, &devices, &seq, &crate::DegradeOptions::default());
        for d in &devices {
            assert!(show.programs.contains_key(&d.id), "{}", d.id);
        }
        assert!(!show.programs["roof"].events().is_empty());
    }

    #[test]
    fn range_scope_leaves_the_rest_alone() {
        let (layout, devices) = rig();
        let l = lib();
        let (t, s) = l.resolve(&format!("{T}:winter-at-hogwarts")).unwrap();
        let mut seq = song();
        let mut o = opts(
            Mode::Full,
            Scope::Range {
                start_ms: 10_000,
                end_ms: 20_000,
            },
        );
        o.targets = Some(vec!["roof".into()]);
        let sum = apply(&mut seq, &layout, &devices, t, s, &o).unwrap();
        assert_eq!(sum.clipped, 1);
        let a1 = seq.effects().find(|e| e.id == "a1").unwrap();
        assert_eq!(
            (a1.start_ms, a1.end_ms),
            (0, 10_000),
            "clipped to the range edge"
        );
        for id in ["a2", "a3", "a4", "h1"] {
            assert_eq!(
                seq.effects().find(|e| e.id == id),
                song().effects().find(|e| e.id == id)
            );
        }
        for e in seq.effects().filter(|e| e.scene.is_some()) {
            assert!(e.start_ms >= 10_000 && e.end_ms <= 20_000 && e.target == "roof");
        }
        // A straddling effect is split with a new unique id.
        let mut seq = song();
        o.scope = Scope::Range {
            start_ms: 5_000,
            end_ms: 6_000,
        };
        apply(&mut seq, &layout, &devices, t, s, &o).unwrap();
        let parts: Vec<_> = seq
            .effects()
            .filter(|e| e.id.starts_with("a1"))
            .map(|e| (e.start_ms, e.end_ms))
            .collect();
        assert_eq!(parts, vec![(0, 5000), (6000, 20_000)]);
        seq.validate().unwrap();
        // Bad bounds and targets are rejected.
        o.scope = Scope::Range {
            start_ms: 30_000,
            end_ms: 50_000,
        };
        assert!(apply(&mut song(), &layout, &devices, t, s, &o).is_err());
        o.scope = Scope::Sequence;
        o.targets = Some(vec!["garage".into()]);
        assert!(apply(&mut song(), &layout, &devices, t, s, &o).is_err());
    }

    #[test]
    fn section_scope_matches_the_sections_track() {
        let (layout, devices) = rig();
        let l = lib();
        let (t, s) = l.resolve(&format!("{T}:yule-ball")).unwrap();
        let mut a = song();
        let mut b = song();
        apply(
            &mut a,
            &layout,
            &devices,
            t,
            s,
            &opts(Mode::Full, Scope::Section { index: 2 }),
        )
        .unwrap();
        apply(
            &mut b,
            &layout,
            &devices,
            t,
            s,
            &opts(
                Mode::Full,
                Scope::Range {
                    start_ms: 20_000,
                    end_ms: 30_000,
                },
            ),
        )
        .unwrap();
        assert_eq!(a, b);
        assert!(apply(
            &mut song(),
            &layout,
            &devices,
            t,
            s,
            &opts(Mode::Full, Scope::Section { index: 9 })
        )
        .is_err());
    }

    #[test]
    fn palette_only_over_a_section() {
        let (layout, devices) = rig();
        let l = lib();
        let (t, s) = l.resolve(&format!("{T}:yule-ball")).unwrap();
        let mut seq = song();
        let sum = apply(
            &mut seq,
            &layout,
            &devices,
            t,
            s,
            &opts(
                Mode::Palette,
                Scope::Range {
                    start_ms: 20_000,
                    end_ms: 40_000,
                },
            ),
        )
        .unwrap();
        // a2 is inside; a3/a4 cross the edge; h1 is locked.
        assert_eq!(sum.recolored, 1);
        assert_eq!(sum.kept_locked, 1);
        assert_eq!(sum.skipped.len(), 2);
        assert_eq!(
            seq.effects().find(|e| e.id == "a2").unwrap().palette.colors,
            t.palette(s)
        );
        assert_eq!(
            seq.effects().find(|e| e.id == "h1").unwrap().palette.colors,
            vec![Rgb::new(1, 2, 3)]
        );
        let mut o = opts(
            Mode::Palette,
            Scope::Range {
                start_ms: 20_000,
                end_ms: 40_000,
            },
        );
        o.replace_locked = true;
        let mut seq = song();
        assert_eq!(
            apply(&mut seq, &layout, &devices, t, s, &o)
                .unwrap()
                .recolored,
            2
        );
    }

    #[test]
    fn mcp_never_touches_locked_effects() {
        let (layout, devices) = rig();
        let l = lib();
        let (t, s) = l.resolve(&format!("{T}:great-hall")).unwrap();
        let mut o = opts(
            Mode::Palette,
            Scope::Effect {
                effect: "h1".into(),
            },
        );
        o.origin = Origin::Mcp;
        assert!(apply(&mut song(), &layout, &devices, t, s, &o).is_err());
        o.mode = Mode::Full;
        o.scope = Scope::Sequence;
        o.replace_locked = true; // ignored for MCP
        let mut seq = song();
        let sum = apply(&mut seq, &layout, &devices, t, s, &o).unwrap();
        assert_eq!(sum.kept_locked, 1);
        assert_eq!(
            seq.effects().find(|e| e.id == "h1"),
            song().effects().find(|e| e.id == "h1")
        );
        let mcp = seq.layers.iter().find(|l| l.name == MCP_LAYER).unwrap();
        assert!(
            mcp.generated
                && mcp
                    .effects
                    .iter()
                    .all(|e| !e.locked && e.generated_by.as_deref() == Some("mcp"))
        );
    }

    #[test]
    fn role_palettes_only_with_a_mapping() {
        let (mut layout, devices) = rig();
        let l = lib();
        let (t, s) = l.resolve(&format!("{T}:great-hall")).unwrap();
        let roof_colors = |layout: &Layout| {
            let mut seq = song();
            apply(
                &mut seq,
                layout,
                &devices,
                t,
                s,
                &opts(
                    Mode::Palette,
                    Scope::Effect {
                        effect: "a1".into(),
                    },
                ),
            )
            .unwrap();
            let c = seq
                .effects()
                .find(|e| e.id == "a1")
                .unwrap()
                .palette
                .colors
                .clone();
            c
        };
        assert_eq!(
            roof_colors(&layout),
            t.palette(s),
            "no roles: primary palette"
        );
        layout.roles.insert("roofline".into(), vec!["roof".into()]);
        layout
            .roles
            .insert("entrance_lantern".into(), vec!["porch".into()]);
        assert_eq!(roof_colors(&layout), t.role_palette(s, Some("roofline")));
        let info = fixture_info(&layout, &devices);
        assert_eq!(info["sconce"].role.as_deref(), Some("entrance_lantern"));
        assert!(!info.contains_key("speaker"));
        assert_eq!(
            target_info(&layout, &info, "porch").unwrap().class,
            Class::Key,
            "least capable member"
        );
        let style = worker_style(t, s, &layout, &devices);
        assert!(style.looks.contains_key("default") && style.looks.contains_key("roofline"));
        assert_eq!(style.colorless, vec!["plug".to_string()]);
        let lantern = &style.looks["entrance_lantern"]["chorus"]["paced"].base;
        assert_eq!(lantern.colors, t.role_palette(s, Some("entrance_lantern")));
        assert_eq!(lantern.params["brightness"], Param::Num(0.55));
    }

    /// The Python worker's tests use styles resolved here. Fails when the
    /// committed fixture is stale; regenerate with `UPDATE_FIXTURES=1`.
    #[test]
    fn worker_style_fixture_is_current() {
        let l = lib();
        let t = l.theme(T).unwrap();
        let (layout, devices) = rig();
        let mut mapped = layout.clone();
        mapped.roles.insert("roofline".into(), vec!["roof".into()]);
        mapped
            .roles
            .insert("entrance_lantern".into(), vec!["sconce".into()]);
        let style = |id: &str, layout: &Layout| {
            serde_json::to_value(worker_style(t, t.scene(id).unwrap(), layout, &devices)).unwrap()
        };
        let fixture = serde_json::json!({
            "note": "Generated by marquee-render scene::tests::worker_style_fixture_is_current. Do not edit.",
            "layout": layout,
            "layout_with_roles": mapped,
            "devices": devices,
            "styles": {
                "great-hall-roles": style("great-hall", &mapped),
                "great-hall": style("great-hall", &layout),
                "spellbound": style("spellbound", &layout),
                "christmas-eve-candlelight": style("christmas-eve-candlelight", &layout),
            },
            "palettes": t.scenes.iter().map(|s| (s.id.clone(), serde_json::json!(s.palette.iter().map(|c| &t.colors[c].hex).collect::<Vec<_>>()))).collect::<serde_json::Map<_, _>>(),
        });
        let text = serde_json::to_string_pretty(&fixture).unwrap() + "\n";
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../worker/tests/fixtures/scene-styles.json");
        if std::env::var_os("UPDATE_FIXTURES").is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &text).unwrap();
        }
        let on_disk = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(on_disk == text, "worker/tests/fixtures/scene-styles.json is stale: run UPDATE_FIXTURES=1 cargo test -p marquee-render");
    }

    #[test]
    fn old_sequences_without_provenance_still_load() {
        let j = r#"{"version":1,"name":"old","duration_ms":1000,"frame_ms":25,"layers":[{"name":"L","effects":[{"id":"e","type":"on","target":"roof","start_ms":0,"end_ms":500}]}]}"#;
        let s = Sequence::from_json(j).unwrap();
        assert!(s.effects().next().unwrap().scene.is_none());
        assert!(
            !s.to_json().unwrap().contains("\"scene\""),
            "no new keys for old effects"
        );
    }
}
