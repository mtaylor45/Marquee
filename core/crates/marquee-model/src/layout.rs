use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{DeviceId, Tier};

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Point3 {
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub z: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixtureType {
    Single,
    Line,
    Roofline,
    Arch,
    CandyCane,
    Tree,
    Matrix { width: u32, height: u32 },
    MovingHead,
    Custom,
}

/// Mapping of a contiguous run of fixture nodes onto a device's cells.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeMap {
    pub device: DeviceId,
    /// First fixture node index.
    pub node_start: u32,
    /// First device cell (pixel / segment / channel / 0 for whole-light).
    pub cell_start: u32,
    pub count: u32,
    #[serde(default)]
    pub reverse: bool,
}

/// A model / prop in the yard: geometry + how its nodes land on devices.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fixture {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: FixtureType,
    /// One point per node, in layout space (metres).
    pub nodes: Vec<Point3>,
    pub map: Vec<NodeMap>,
    /// Effective tier: the worst tier of the devices it maps to (filled by the layout loader).
    #[serde(default)]
    pub tier: Option<Tier>,
}

impl Fixture {
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// A straight line of `n` nodes from `a` to `b`.
    pub fn line(id: &str, name: &str, n: u32, a: Point3, b: Point3, device: &str) -> Self {
        let nodes = (0..n)
            .map(|i| {
                let t = if n <= 1 {
                    0.0
                } else {
                    i as f32 / (n - 1) as f32
                };
                Point3 {
                    x: a.x + (b.x - a.x) * t,
                    y: a.y + (b.y - a.y) * t,
                    z: a.z + (b.z - a.z) * t,
                }
            })
            .collect();
        Self {
            id: id.into(),
            name: name.into(),
            kind: FixtureType::Line,
            nodes,
            map: vec![NodeMap {
                device: device.into(),
                node_start: 0,
                cell_start: 0,
                count: n,
                reverse: false,
            }],
            tier: None,
        }
    }

    pub fn single(id: &str, name: &str, at: Point3, device: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind: FixtureType::Single,
            nodes: vec![at],
            map: vec![NodeMap {
                device: device.into(),
                node_start: 0,
                cell_start: 0,
                count: 1,
                reverse: false,
            }],
            tier: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BufferStyle {
    /// Each member renders its own buffer.
    PerModel,
    /// Members are laid out on one shared canvas (chases flow across props).
    AsOneCanvas,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub members: Vec<String>,
    pub buffer_style: BufferStyle,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Layout {
    pub fixtures: Vec<Fixture>,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub background: Option<String>,
    /// Optional lighting roles (`roofline`, `pathway`, …) → fixture or
    /// group ids. Explicit only: never inferred from names.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub roles: BTreeMap<String, Vec<String>>,
}

impl Layout {
    /// Problems with `roles`: unknown role names or targets, or a fixture
    /// mapped to two roles.
    pub fn check_roles(&self) -> Vec<String> {
        let mut p = vec![];
        let mut owner: BTreeMap<String, &str> = BTreeMap::new();
        for (role, targets) in &self.roles {
            if !crate::theme::ROLES.contains(&role.as_str()) {
                p.push(format!("unknown role {role}"));
            }
            for t in targets {
                let fixtures = self.resolve(t);
                if fixtures.is_empty() {
                    p.push(format!("role {role}: unknown fixture or group {t}"));
                }
                for f in fixtures {
                    if let Some(prev) = owner.insert(f.clone(), role) {
                        if prev != role {
                            p.push(format!("{f} is in both {prev} and {role}"));
                        }
                    }
                }
            }
        }
        p
    }

    /// Fixture id → role, for valid role mappings only.
    pub fn fixture_roles(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (role, targets) in &self.roles {
            if !crate::theme::ROLES.contains(&role.as_str()) {
                continue;
            }
            for t in targets {
                for f in self.resolve(t) {
                    out.entry(f).or_insert_with(|| role.clone());
                }
            }
        }
        out
    }

    pub fn fixture(&self, id: &str) -> Option<&Fixture> {
        self.fixtures.iter().find(|f| f.id == id)
    }

    pub fn group(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    /// Resolve a target (fixture or group id) to fixture ids, depth-first,
    /// de-duplicated, preserving order.
    pub fn resolve(&self, target: &str) -> Vec<String> {
        let mut out = Vec::new();
        self.resolve_into(target, &mut out, 0);
        out
    }

    fn resolve_into(&self, target: &str, out: &mut Vec<String>, depth: u32) {
        if depth > 16 {
            return;
        }
        if let Some(f) = self.fixture(target) {
            if !out.contains(&f.id) {
                out.push(f.id.clone());
            }
        } else if let Some(g) = self.group(target) {
            for m in &g.members {
                self.resolve_into(m, out, depth + 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn group_resolution() {
        let p = Point3::default();
        let l = Layout {
            fixtures: vec![
                Fixture::single("a", "A", p, "d1"),
                Fixture::single("b", "B", p, "d2"),
            ],
            groups: vec![
                Group {
                    id: "g1".into(),
                    name: "G1".into(),
                    members: vec!["a".into()],
                    buffer_style: BufferStyle::PerModel,
                },
                Group {
                    id: "all".into(),
                    name: "All".into(),
                    members: vec!["g1".into(), "b".into(), "a".into()],
                    buffer_style: BufferStyle::AsOneCanvas,
                },
            ],
            background: None,
            roles: Default::default(),
        };
        assert_eq!(l.resolve("all"), vec!["a", "b"]);
        assert!(l.resolve("nope").is_empty());
    }

    #[test]
    fn roles_resolve_and_conflicts_are_reported() {
        let p = Point3::default();
        let mut l = Layout {
            fixtures: vec![
                Fixture::single("a", "A", p, "d1"),
                Fixture::single("b", "B", p, "d2"),
            ],
            groups: vec![Group {
                id: "g".into(),
                name: "G".into(),
                members: vec!["a".into(), "b".into()],
                buffer_style: BufferStyle::PerModel,
            }],
            background: None,
            roles: Default::default(),
        };
        assert!(l.fixture_roles().is_empty());
        l.roles.insert("pathway".into(), vec!["g".into()]);
        assert!(l.check_roles().is_empty());
        assert_eq!(l.fixture_roles()["b"], "pathway");
        l.roles
            .insert("roofline".into(), vec!["a".into(), "zz".into()]);
        l.roles.insert("garage".into(), vec![]);
        let p = l.check_roles().join("\n");
        assert!(p.contains("unknown role garage"));
        assert!(p.contains("unknown fixture or group zz"));
        assert!(p.contains("a is in both"));
    }

    #[test]
    fn line_geometry() {
        let f = Fixture::line(
            "r",
            "Roof",
            5,
            Point3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            Point3 {
                x: 4.0,
                y: 0.0,
                z: 0.0,
            },
            "d",
        );
        assert_eq!(f.nodes[4].x, 4.0);
        assert_eq!(f.nodes[2].x, 2.0);
    }
}
