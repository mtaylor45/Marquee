//! `xlights_rgbeffects.xml` → layout fixtures, groups and placeholder T0 devices.

use marquee_model::layout::{BufferStyle, NodeMap};
use marquee_model::{
    Capability, Device, Fixture, FixtureType, Group, Layout, Point3, Tier, TimingProfile,
};

use crate::xml::{attr_f32, attr_u32};
use crate::{Lossiness, Result};

pub struct Imported {
    pub layout: Layout,
    pub devices: Vec<Device>,
    pub report: Lossiness,
}

fn slug(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

pub fn parse(s: &str) -> Result<Imported> {
    let doc = roxmltree::Document::parse(s)?;
    let mut report = Lossiness::default();
    let mut fixtures = Vec::new();
    let mut devices = Vec::new();
    for m in doc.descendants().filter(|n| {
        n.has_tag_name("model")
            && n.parent()
                .map(|p| p.has_tag_name("models"))
                .unwrap_or(false)
    }) {
        let name = m.attribute("name").unwrap_or("model").to_string();
        let display = m.attribute("DisplayAs").unwrap_or("Custom");
        let strings = attr_u32(m, &["parm1"]).unwrap_or(1).max(1);
        let per = attr_u32(m, &["parm2"]).unwrap_or(1).max(1);
        let (kind, nodes) = match display {
            "Single Line" | "Poly Line" => (FixtureType::Line, strings * per),
            "Arches" => (FixtureType::Arch, strings * per),
            "Candy Canes" => (FixtureType::CandyCane, strings * per),
            d if d.starts_with("Tree") => (FixtureType::Tree, strings * per),
            "Matrix" | "Horiz Matrix" | "Vert Matrix" => (
                FixtureType::Matrix {
                    width: strings,
                    height: per * attr_u32(m, &["parm3"]).unwrap_or(1).max(1),
                },
                strings * per * attr_u32(m, &["parm3"]).unwrap_or(1).max(1),
            ),
            "Channel Block" | "Single" => (FixtureType::Single, strings),
            other => {
                report.note(format!("model '{name}': DisplayAs '{other}' imported as a line (geometry approximated)"));
                (FixtureType::Custom, strings * per)
            }
        };
        let x0 = attr_f32(m, "WorldPosX").unwrap_or(0.0) / 100.0;
        let y0 = attr_f32(m, "WorldPosY").unwrap_or(0.0) / 100.0;
        let z0 = attr_f32(m, "WorldPosZ").unwrap_or(0.0) / 100.0;
        let w = attr_f32(m, "ScaleX").unwrap_or(1.0);
        let dev_id = format!("xl-{}", slug(&name));
        let pts = (0..nodes)
            .map(|i| Point3 {
                x: x0 + w * i as f32 / nodes.max(2) as f32,
                y: y0,
                z: z0,
            })
            .collect();
        fixtures.push(Fixture {
            id: slug(&name),
            name: name.clone(),
            kind,
            nodes: pts,
            map: vec![NodeMap {
                device: dev_id.clone(),
                node_start: 0,
                cell_start: 0,
                count: nodes,
                reverse: false,
            }],
            tier: Some(Tier::T0),
        });
        let start = m
            .attribute("StartChannel")
            .and_then(|v| v.trim().parse::<u32>().ok())
            .map(|c| c.saturating_sub(1));
        if m.attribute("StartChannel")
            .map(|v| v.contains(':') || v.starts_with('!') || v.starts_with('>'))
            .unwrap_or(false)
        {
            report.note(format!("model '{name}': controller-relative StartChannel kept as text; resolve against networks"));
        }
        devices.push(Device {
            id: dev_id,
            name: name.clone(),
            driver: "ddp".into(),
            address: m.attribute("Controller").unwrap_or("0.0.0.0").to_string(),
            capabilities: vec![Capability::Pixels { n: nodes, order: m.attribute("StringType").filter(|s| s.contains("Nodes")).map(|_| "RGB").unwrap_or("RGB").into() }],
            tier: Tier::T0,
            timing: TimingProfile::estimate(40.0, 5.0),
            model: Some(display.to_string()),
            enabled: false,
            config: serde_json::json!({ "start_channel": start, "xlights_start": m.attribute("StartChannel") }),
        });
        if m.children().any(|c| c.has_tag_name("subModel")) {
            report.note(format!("model '{name}': submodels not imported yet"));
        }
        if m.children()
            .any(|c| c.has_tag_name("faceInfo") || c.has_tag_name("stateInfo"))
        {
            report.note(format!("model '{name}': faces/states not imported yet"));
        }
    }
    let groups = doc
        .descendants()
        .filter(|n| n.has_tag_name("modelGroup"))
        .map(|g| Group {
            id: slug(g.attribute("name").unwrap_or("group")),
            name: g.attribute("name").unwrap_or("group").to_string(),
            members: g
                .attribute("models")
                .unwrap_or("")
                .split(',')
                .filter(|s| !s.is_empty())
                .map(slug)
                .collect(),
            buffer_style: if g
                .attribute("layout")
                .map(|l| l.contains("Per Model"))
                .unwrap_or(false)
            {
                BufferStyle::PerModel
            } else {
                BufferStyle::AsOneCanvas
            },
        })
        .collect();
    Ok(Imported {
        layout: Layout {
            fixtures,
            groups,
            background: None,
            roles: Default::default(),
        },
        devices,
        report,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn imports_models_and_groups() {
        let x = r#"<xrgb><models>
            <model name="Roof Line" DisplayAs="Single Line" parm1="1" parm2="100" StartChannel="1" WorldPosX="0" ScaleX="10"/>
            <model name="Mega Tree" DisplayAs="Tree 360" parm1="16" parm2="50" StartChannel="301"/>
            <model name="Odd" DisplayAs="Spinner" parm1="4" parm2="10" StartChannel="2701"/>
          </models><modelGroups><modelGroup name="Everything" models="Roof Line,Mega Tree" layout="Minimal Grid"/></modelGroups></xrgb>"#;
        let i = super::parse(x).unwrap();
        assert_eq!(i.layout.fixtures.len(), 3);
        assert_eq!(i.layout.fixtures[1].nodes.len(), 800);
        assert_eq!(i.devices[1].config["start_channel"], 300);
        assert_eq!(i.layout.groups[0].members, vec!["roof-line", "mega-tree"]);
        assert!(!i.report.is_lossless());
    }
}
