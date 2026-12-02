use serde::{Deserialize, Serialize};

use crate::{Tier, TimingProfile};

pub type DeviceId = String;

/// What a device can physically do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Capability {
    Onoff,
    Dimmer,
    Rgb,
    Cct {
        min_k: u32,
        max_k: u32,
    },
    Segments {
        n: u32,
    },
    Pixels {
        n: u32,
        order: String,
    },
    Dmx {
        channels: u32,
        fixture_ref: Option<String>,
    },
    Presets {
        n: u32,
    },
    Relay {
        n: u32,
    },
    AudioSink {
        protocol: String,
    },
}

/// A physical (or bridged) output device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub id: DeviceId,
    pub name: String,
    /// Driver key, e.g. `govee`, `lifx`, `hue-entertainment`, `ddp`, `plugin:lumitunes`.
    pub driver: String,
    /// Driver-specific address (`192.168.1.20`, `192.168.1.30:4048`, `hue:<area>/<channel>` …).
    pub address: String,
    pub capabilities: Vec<Capability>,
    pub tier: Tier,
    #[serde(default)]
    pub timing: TimingProfile,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub enabled: bool,
    /// Free-form driver config (keys, entertainment area ids, universe numbers…).
    #[serde(default)]
    pub config: serde_json::Value,
}

impl Device {
    /// Number of independently addressable colour cells this device has.
    pub fn cells(&self) -> u32 {
        for c in &self.capabilities {
            match c {
                Capability::Pixels { n, .. } => return *n,
                Capability::Segments { n } => return *n,
                _ => {}
            }
        }
        1
    }

    pub fn has(&self, pred: impl Fn(&Capability) -> bool) -> bool {
        self.capabilities.iter().any(pred)
    }

    pub fn is_color(&self) -> bool {
        self.has(|c| {
            matches!(
                c,
                Capability::Rgb | Capability::Pixels { .. } | Capability::Segments { .. }
            )
        })
    }

    pub fn preset_count(&self) -> Option<u32> {
        self.capabilities.iter().find_map(|c| match c {
            Capability::Presets { n } => Some(*n),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn serde_shape() {
        let d = Device {
            id: "roof".into(),
            name: "Roofline".into(),
            driver: "govee".into(),
            address: "10.0.0.5".into(),
            capabilities: vec![Capability::Rgb, Capability::Segments { n: 15 }],
            tier: Tier::T1,
            timing: TimingProfile::default(),
            model: Some("H705A".into()),
            enabled: true,
            config: serde_json::Value::Null,
        };
        let j = serde_json::to_string(&d).unwrap();
        assert!(j.contains("\"kind\":\"segments\""));
        let back: Device = serde_json::from_str(&j).unwrap();
        assert_eq!(back.cells(), 15);
        assert!(back.is_color());
    }
}
