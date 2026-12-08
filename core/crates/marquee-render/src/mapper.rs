use std::collections::BTreeMap;

use marquee_model::{Device, Layout, Rgb, Tier};

use crate::renderer::FixtureFrame;

/// Maps fixture node colours onto device cells via each fixture's node map.
pub struct DeviceMapper<'a> {
    layout: &'a Layout,
    cells: BTreeMap<String, usize>,
}

impl<'a> DeviceMapper<'a> {
    pub fn new(layout: &'a Layout, devices: &'a [Device]) -> Self {
        let cells = devices
            .iter()
            .map(|d| (d.id.clone(), d.cells() as usize))
            .collect();
        Self { layout, cells }
    }

    /// Returns `device id → cells`. When several nodes land on one cell
    /// (e.g. a 50-node roofline model on a 15-segment strip) the cell takes
    /// the average, so whole-light devices show the model's mean colour.
    pub fn map(&self, frame: &FixtureFrame) -> BTreeMap<String, Vec<Rgb>> {
        let mut acc: BTreeMap<&str, Vec<(u32, u32, u32, u32)>> = BTreeMap::new();
        for f in &self.layout.fixtures {
            let Some(colors) = frame.get(&f.id) else {
                continue;
            };
            for m in &f.map {
                let Some(&ncells) = self.cells.get(&m.device) else {
                    continue;
                };
                let slot = acc
                    .entry(m.device.as_str())
                    .or_insert_with(|| vec![(0, 0, 0, 0); ncells]);
                for k in 0..m.count {
                    let node = (m.node_start + k) as usize;
                    let Some(c) = colors.get(node) else { continue };
                    let rel = if m.reverse { m.count - 1 - k } else { k };
                    // Scale fixture nodes onto the device's cells.
                    let cell = if ncells as u32 >= m.cell_start + m.count {
                        (m.cell_start + rel) as usize
                    } else {
                        let avail = (ncells as u32).saturating_sub(m.cell_start).max(1);
                        (m.cell_start + rel * avail / m.count.max(1)) as usize
                    };
                    if let Some(s) = slot.get_mut(cell) {
                        s.0 += c.r as u32;
                        s.1 += c.g as u32;
                        s.2 += c.b as u32;
                        s.3 += 1;
                    }
                }
            }
        }
        acc.into_iter()
            .map(|(d, v)| {
                let cells = v
                    .into_iter()
                    .map(|(r, g, b, n)| {
                        r.checked_div(n)
                            .map(|r| Rgb::new(r as u8, (g / n) as u8, (b / n) as u8))
                            .unwrap_or(Rgb::BLACK)
                    })
                    .collect();
                (d.to_string(), cells)
            })
            .collect()
    }
}

/// Channel layout of T0 devices in one flat universe space for FSEQ export.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelMap {
    /// (device id, start channel, channel count)
    pub entries: Vec<(String, u32, u32)>,
    pub total: u32,
}

impl ChannelMap {
    /// Lay out devices in order; only T0/T1 devices with explicit
    /// `config.start_channel` honour that, others are packed sequentially.
    pub fn build(devices: &[Device]) -> Self {
        let mut entries = Vec::new();
        let mut next = 0u32;
        for d in devices.iter().filter(|d| d.tier <= Tier::T1) {
            let n = d.cells() * 3;
            let start = d
                .config
                .get("start_channel")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32)
                .unwrap_or(next);
            entries.push((d.id.clone(), start, n));
            next = next.max(start + n);
        }
        Self {
            entries,
            total: next,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use marquee_model::{Capability, Fixture, Point3, TimingProfile};

    fn dev(id: &str, caps: Vec<Capability>, tier: Tier) -> Device {
        Device {
            id: id.into(),
            name: id.into(),
            driver: "sim".into(),
            address: "x".into(),
            capabilities: caps,
            tier,
            timing: TimingProfile::default(),
            model: None,
            enabled: true,
            config: serde_json::Value::Null,
        }
    }

    #[test]
    fn downsamples_nodes_to_segments() {
        let layout = Layout {
            fixtures: vec![Fixture::line(
                "roof",
                "Roof",
                10,
                Point3::default(),
                Point3 {
                    x: 9.0,
                    y: 0.0,
                    z: 0.0,
                },
                "strip",
            )],
            groups: vec![],
            background: None,
            roles: Default::default(),
        };
        let devices = vec![dev("strip", vec![Capability::Segments { n: 5 }], Tier::T1)];
        let m = DeviceMapper::new(&layout, &devices);
        let mut f = FixtureFrame::new();
        f.insert(
            "roof".into(),
            (0..10)
                .map(|i| {
                    if i < 2 {
                        Rgb::new(200, 0, 0)
                    } else {
                        Rgb::BLACK
                    }
                })
                .collect(),
        );
        let out = m.map(&f);
        assert_eq!(out["strip"].len(), 5);
        assert_eq!(out["strip"][0], Rgb::new(200, 0, 0));
        assert_eq!(out["strip"][1], Rgb::BLACK);
    }

    #[test]
    fn channel_map_packs_t0() {
        let d = vec![
            dev(
                "a",
                vec![Capability::Pixels {
                    n: 10,
                    order: "RGB".into(),
                }],
                Tier::T0,
            ),
            dev("bulb", vec![Capability::Rgb], Tier::T3),
            dev("b", vec![Capability::Segments { n: 4 }], Tier::T1),
        ];
        let cm = ChannelMap::build(&d);
        assert_eq!(cm.entries, vec![("a".into(), 0, 30), ("b".into(), 30, 12)]);
        assert_eq!(cm.total, 42);
    }
}
