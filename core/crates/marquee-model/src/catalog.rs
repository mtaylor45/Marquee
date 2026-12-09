//! Device catalog: ecosystems and models as data, plus instantiation of a
//! catalog model into a [`Device`] and a placed [`Fixture`].
//!
//! Nothing about a specific product is hard-coded in Marquee: the bundled
//! JSON under `/catalog` is compiled in as a default and can be extended or
//! overridden per project (`<project>/catalog/`).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::layout::NodeMap;
use crate::{
    Capability, Device, Fixture, FixtureType, ModelError, Point3, Result, Tier, TimingProfile,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub key: String,
    pub label: String,
    /// `text` or `secret` (never echoed back by the API).
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub placeholder: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ecosystem {
    pub id: String,
    pub name: String,
    /// `available` or `planned`.
    pub status: String,
    pub driver: String,
    #[serde(default)]
    pub discovery: bool,
    #[serde(default)]
    pub help: String,
    #[serde(default)]
    pub fields: Vec<Field>,
    /// `link_button`, `button`, or absent.
    #[serde(default)]
    pub pairing: Option<String>,
}

impl Ecosystem {
    pub fn available(&self) -> bool {
        self.status == "available"
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModeSpec {
    pub mode: String,
    pub tier: Tier,
    #[serde(default)]
    pub max_rate_hz: Option<f32>,
    #[serde(default)]
    pub latency_ms: Option<f32>,
    /// Must be confirmed on the real device (e.g. Govee razer support varies).
    #[serde(default)]
    pub needs_probe: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CellSpec {
    pub default: u32,
    #[serde(default = "one")]
    pub min: u32,
    #[serde(default = "big")]
    pub max: u32,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub configurable: bool,
}

fn one() -> u32 {
    1
}
fn big() -> u32 {
    u32::MAX
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlacementDefaults {
    pub fixture: String,
    /// `point`, `line` or `polyline`.
    pub geometry: String,
    #[serde(default)]
    pub length_m: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Support {
    /// `official`, `community` or `unverified`.
    pub level: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelSpec {
    pub id: String,
    pub ecosystem: String,
    #[serde(default)]
    pub make: String,
    #[serde(default)]
    pub model: String,
    pub name: String,
    /// What discovery reports for this model (Govee `sku`, LEAP device type, HA domain:mode…).
    #[serde(default, rename = "match")]
    pub matches: Vec<String>,
    pub kind: String,
    pub modes: Vec<ModeSpec>,
    pub capabilities: Vec<Capability>,
    pub cells: CellSpec,
    pub placement: PlacementDefaults,
    #[serde(default)]
    pub support: Support,
    /// `<ecosystem>/<model id>` entries that reach the same product another way.
    #[serde(default)]
    pub alternatives: Vec<String>,
}

impl ModelSpec {
    pub fn mode(&self, mode: Option<&str>) -> Option<&ModeSpec> {
        match mode {
            Some(m) => self.modes.iter().find(|x| x.mode == m),
            None => self.modes.first(),
        }
    }
}

/// Where a device goes in the yard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "geometry", rename_all = "snake_case")]
pub enum Placement {
    Point { at: Point3 },
    Line { from: Point3, to: Point3 },
    Polyline { points: Vec<Point3> },
}

impl Placement {
    /// `n` points spread evenly along the shape.
    pub fn nodes(&self, n: u32) -> Vec<Point3> {
        let pts: Vec<Point3> = match self {
            Placement::Point { at } => return vec![*at; n.max(1) as usize],
            Placement::Line { from, to } => vec![*from, *to],
            Placement::Polyline { points } => points.clone(),
        };
        if pts.len() < 2 {
            return vec![pts.first().copied().unwrap_or_default(); n.max(1) as usize];
        }
        let seg: Vec<f32> = pts.windows(2).map(|w| dist(w[0], w[1])).collect();
        let total: f32 = seg.iter().sum::<f32>().max(1e-6);
        (0..n.max(1))
            .map(|i| {
                let mut d = if n <= 1 {
                    0.0
                } else {
                    total * i as f32 / (n - 1) as f32
                };
                for (k, len) in seg.iter().enumerate() {
                    if d <= *len || k == seg.len() - 1 {
                        let t = if *len > 0.0 {
                            (d / len).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let (a, b) = (pts[k], pts[k + 1]);
                        return Point3 {
                            x: a.x + (b.x - a.x) * t,
                            y: a.y + (b.y - a.y) * t,
                            z: a.z + (b.z - a.z) * t,
                        };
                    }
                    d -= len;
                }
                pts[pts.len() - 1]
            })
            .collect()
    }
}

fn dist(a: Point3, b: Point3) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt()
}

/// One "add a device" request: what, how it's reached, where it goes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceRequest {
    pub id: String,
    pub name: String,
    /// Catalog model id.
    pub model: String,
    /// Driver mode; defaults to the model's first (best) mode.
    #[serde(default)]
    pub mode: Option<String>,
    /// IP, entity id, `zone/3`, `relay:2`… (`discover` = fill in later).
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub cells: Option<u32>,
    /// Rendering nodes; defaults to `cells`.
    #[serde(default)]
    pub nodes: Option<u32>,
    pub placement: Placement,
    /// Extra driver config (MAC, universe, colour order…).
    #[serde(default)]
    pub config: serde_json::Map<String, serde_json::Value>,
}

/// Driver key for an ecosystem + mode.
pub fn driver_for(eco: &Ecosystem, mode: &str) -> String {
    match mode {
        "ddp" => "ddp".into(),
        "sacn" => "sacn".into(),
        "realtime" => "wled".into(),
        _ => eco.driver.clone(),
    }
}

fn fixture_type(name: &str) -> FixtureType {
    match name {
        "single" => FixtureType::Single,
        "roofline" => FixtureType::Roofline,
        "arch" => FixtureType::Arch,
        "candy_cane" => FixtureType::CandyCane,
        "tree" => FixtureType::Tree,
        "line" => FixtureType::Line,
        _ => FixtureType::Custom,
    }
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub ecosystems: Vec<Ecosystem>,
    pub models: Vec<ModelSpec>,
}

const BUNDLED_ECOSYSTEMS: &str = include_str!("../../../../catalog/ecosystems.json");
const BUNDLED_MODELS: &[&str] = &[
    include_str!("../../../../catalog/models/govee.json"),
    include_str!("../../../../catalog/models/hue.json"),
    include_str!("../../../../catalog/models/lifx.json"),
    include_str!("../../../../catalog/models/wled.json"),
    include_str!("../../../../catalog/models/pixel-controller.json"),
    include_str!("../../../../catalog/models/lutron-caseta.json"),
    include_str!("../../../../catalog/models/home-assistant.json"),
    include_str!("../../../../catalog/models/lumitunes.json"),
];

impl Catalog {
    pub fn bundled() -> Self {
        let mut c = Catalog {
            ecosystems: serde_json::from_str(BUNDLED_ECOSYSTEMS).expect("bundled ecosystems.json"),
            models: vec![],
        };
        for m in BUNDLED_MODELS {
            c.models
                .extend(serde_json::from_str::<Vec<ModelSpec>>(m).expect("bundled model file"));
        }
        c
    }

    /// Overlay `dir/ecosystems.json` and `dir/models/*.json` (same id replaces).
    pub fn overlay_dir(&mut self, dir: &Path) -> Result<()> {
        let eco = dir.join("ecosystems.json");
        if eco.exists() {
            let list: Vec<Ecosystem> =
                serde_json::from_str(&std::fs::read_to_string(&eco).map_err(io)?)?;
            for e in list {
                self.ecosystems.retain(|x| x.id != e.id);
                self.ecosystems.push(e);
            }
        }
        let models = dir.join("models");
        if models.is_dir() {
            let mut files: Vec<_> = std::fs::read_dir(&models)
                .map_err(io)?
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .collect();
            files.sort();
            for f in files {
                let list: Vec<ModelSpec> =
                    serde_json::from_str(&std::fs::read_to_string(&f).map_err(io)?)?;
                for m in list {
                    self.models.retain(|x| x.id != m.id);
                    self.models.push(m);
                }
            }
        }
        Ok(())
    }

    pub fn ecosystem(&self, id: &str) -> Option<&Ecosystem> {
        self.ecosystems.iter().find(|e| e.id == id)
    }

    pub fn model(&self, id: &str) -> Option<&ModelSpec> {
        self.models.iter().find(|m| m.id == id)
    }

    pub fn models_for(&self, eco: &str) -> Vec<&ModelSpec> {
        self.models.iter().filter(|m| m.ecosystem == eco).collect()
    }

    /// Best catalog model for something discovery reported (exact match first).
    pub fn match_model(&self, eco: &str, reported: &str) -> Option<&ModelSpec> {
        let r = reported.to_ascii_uppercase();
        self.models_for(eco)
            .into_iter()
            .find(|m| m.matches.iter().any(|x| x.to_ascii_uppercase() == r))
    }

    /// Validate every model's ecosystem and modes.
    pub fn check(&self) -> Vec<String> {
        let mut p = vec![];
        let mut ids = BTreeMap::new();
        for m in &self.models {
            if ids.insert(m.id.clone(), ()).is_some() {
                p.push(format!("duplicate model id {}", m.id));
            }
            if self.ecosystem(&m.ecosystem).is_none() {
                p.push(format!("{}: unknown ecosystem {}", m.id, m.ecosystem));
            }
            if m.modes.is_empty() {
                p.push(format!("{}: no modes", m.id));
            }
            if m.cells.default < m.cells.min || m.cells.default > m.cells.max {
                p.push(format!("{}: default cells outside min/max", m.id));
            }
        }
        p
    }

    /// Build the device and its placed fixture.
    pub fn instantiate(&self, req: &DeviceRequest) -> Result<(Device, Fixture)> {
        let m = self
            .model(&req.model)
            .ok_or_else(|| invalid("model", format!("unknown model {}", req.model)))?;
        let eco = self
            .ecosystem(&m.ecosystem)
            .ok_or_else(|| invalid("ecosystem", m.ecosystem.clone()))?;
        if !eco.available() {
            return Err(invalid(
                "ecosystem",
                format!("{} is planned, not available yet", eco.name),
            ));
        }
        let mode = m
            .mode(req.mode.as_deref())
            .ok_or_else(|| invalid("mode", format!("{} has no mode {:?}", m.id, req.mode)))?;
        let cells = req.cells.unwrap_or(m.cells.default);
        if cells < m.cells.min
            || cells > m.cells.max
            || (!m.cells.configurable && cells != m.cells.default)
        {
            return Err(invalid(
                "cells",
                format!("{cells} not allowed for {}", m.name),
            ));
        }
        if req.id.is_empty()
            || !req
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(invalid("id", "use letters, digits, - and _".into()));
        }
        // Cell count lives in the capability list so drivers see it.
        let mut caps: Vec<Capability> = m
            .capabilities
            .iter()
            .filter(|c| !matches!(c, Capability::Segments { .. } | Capability::Pixels { .. }))
            .cloned()
            .collect();
        let order = m.capabilities.iter().find_map(|c| match c {
            Capability::Pixels { order, .. } => Some(order.clone()),
            _ => None,
        });
        match (order, m.kind.as_str()) {
            (Some(o), _) => caps.push(Capability::Pixels {
                n: cells,
                order: req
                    .config
                    .get("order")
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .unwrap_or(o),
            }),
            (None, _) if cells > 1 => caps.push(Capability::Segments { n: cells }),
            _ => {}
        }
        let rate = mode
            .max_rate_hz
            .unwrap_or_else(|| mode.tier.default_rate_hz());
        let latency = estimated_latency_ms(mode.tier, mode.latency_ms);
        let mut timing = TimingProfile::estimate(rate, latency);
        if matches!(mode.tier, Tier::T3 | Tier::T4)
            && caps
                .iter()
                .any(|c| matches!(c, Capability::Dimmer | Capability::Rgb))
        {
            timing = timing.with_transition(0, 60_000);
        }
        let mut config = req.config.clone();
        config.insert("mode".into(), mode.mode.clone().into());
        config.insert("connection".into(), eco.id.clone().into());
        config.insert("catalog_model".into(), m.id.clone().into());
        config.insert("kind".into(), m.kind.clone().into());
        let device = Device {
            id: req.id.clone(),
            name: req.name.clone(),
            driver: driver_for(eco, &mode.mode),
            address: req.address.clone(),
            capabilities: caps,
            tier: mode.tier,
            timing,
            model: Some(format!("{} {}", m.make, m.model).trim().to_string())
                .filter(|s| !s.is_empty()),
            enabled: true,
            config: serde_json::Value::Object(config),
        };
        let nodes = req.nodes.unwrap_or(cells).max(1);
        let fixture = Fixture {
            id: req.id.clone(),
            name: req.name.clone(),
            kind: fixture_type(&m.placement.fixture),
            nodes: req.placement.nodes(nodes),
            map: vec![NodeMap {
                device: req.id.clone(),
                node_start: 0,
                cell_start: 0,
                count: nodes,
                reverse: false,
            }],
            tier: Some(mode.tier),
        };
        Ok((device, fixture))
    }
}

fn invalid(what: &'static str, why: String) -> ModelError {
    ModelError::Invalid { what, why }
}

fn io(e: std::io::Error) -> ModelError {
    ModelError::Invalid {
        what: "catalog file",
        why: e.to_string(),
    }
}

/// Starting latency before calibration: the mode's figure, else a tier default.
pub fn estimated_latency_ms(tier: Tier, mode_latency: Option<f32>) -> f32 {
    mode_latency.unwrap_or(match tier {
        Tier::T0 => 5.0,
        Tier::T1 => 40.0,
        Tier::T2 => 50.0,
        Tier::T3 => 400.0,
        Tier::T4 => 1000.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f32, y: f32) -> Point3 {
        Point3 { x, y, z: 0.0 }
    }

    #[test]
    fn bundled_catalog_is_consistent() {
        let c = Catalog::bundled();
        assert_eq!(c.check(), Vec::<String>::new());
        assert!(c.ecosystem("matter").is_some_and(|e| !e.available()));
        assert_eq!(c.match_model("govee", "h706c").unwrap().id, "govee-h706c");
        assert!(c.match_model("govee", "H9999").is_none());
    }

    #[test]
    fn instantiate_strip_with_placement() {
        let c = Catalog::bundled();
        let req = DeviceRequest {
            id: "roof".into(),
            name: "Roof line".into(),
            model: "govee-h706c".into(),
            mode: None,
            address: "192.168.40.21".into(),
            cells: Some(30),
            nodes: Some(120),
            placement: Placement::Polyline {
                points: vec![p(0.0, 5.0), p(10.0, 7.0), p(20.0, 5.0)],
            },
            config: Default::default(),
        };
        let (d, f) = c.instantiate(&req).unwrap();
        assert_eq!(d.driver, "govee");
        assert_eq!(d.config["mode"], "razer");
        assert_eq!(d.tier, Tier::T1);
        assert_eq!(d.cells(), 30);
        assert_eq!(d.model.as_deref(), Some("Govee H706C"));
        assert_eq!(f.nodes.len(), 120);
        assert_eq!(f.nodes[0], p(0.0, 5.0));
        assert_eq!(f.nodes[119], p(20.0, 5.0));
        assert_eq!(f.kind, FixtureType::Roofline);
    }

    #[test]
    fn instantiate_rejects_bad_requests() {
        let c = Catalog::bundled();
        let base = DeviceRequest {
            id: "x".into(),
            name: "x".into(),
            model: "govee-h6004".into(),
            mode: None,
            address: String::new(),
            cells: Some(4),
            nodes: None,
            placement: Placement::Point { at: p(0.0, 0.0) },
            config: Default::default(),
        };
        assert!(c.instantiate(&base).is_err(), "bulb has exactly one cell");
        let ok = DeviceRequest {
            cells: None,
            ..base.clone()
        };
        let (d, _) = c.instantiate(&ok).unwrap();
        assert_eq!(d.cells(), 1);
        assert!(c
            .instantiate(&DeviceRequest {
                mode: Some("razer".into()),
                ..ok.clone()
            })
            .is_err());
        assert!(c
            .instantiate(&DeviceRequest {
                id: "../x".into(),
                ..ok
            })
            .is_err());
    }

    #[test]
    fn plug_is_on_off_t4_with_plugin_driver() {
        let c = Catalog::bundled();
        let req = DeviceRequest {
            id: "plug1".into(),
            name: "Porch string".into(),
            model: "caseta-outdoor-plug".into(),
            mode: None,
            address: "device/7".into(),
            cells: None,
            nodes: Some(25),
            placement: Placement::Line {
                from: p(0.0, 2.0),
                to: p(6.0, 2.0),
            },
            config: Default::default(),
        };
        let (d, f) = c.instantiate(&req).unwrap();
        assert_eq!(d.driver, "plugin:leap");
        assert_eq!(d.tier, Tier::T4);
        assert_eq!(d.capabilities, vec![Capability::Onoff]);
        assert!(!d.timing.native_transition.supported);
        assert_eq!(f.nodes.len(), 25);
    }

    #[test]
    fn overlay_overrides_by_id() {
        let dir = std::env::temp_dir().join(format!("mq-cat-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("models")).unwrap();
        std::fs::write(dir.join("models/mine.json"), r#"[{"id":"govee-h6004","ecosystem":"govee","name":"My bulb","kind":"bulb","modes":[{"mode":"colorwc","tier":"T2","max_rate_hz":5}],"capabilities":[{"kind":"rgb"}],"cells":{"default":1},"placement":{"fixture":"single","geometry":"point"}}]"#).unwrap();
        let mut c = Catalog::bundled();
        c.overlay_dir(&dir).unwrap();
        assert_eq!(c.model("govee-h6004").unwrap().name, "My bulb");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
