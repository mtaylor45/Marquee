//! `xlights_networks.xml` controllers → T0 devices.

use marquee_model::{Capability, Device, Tier, TimingProfile};

use crate::xml::attr_u32;
use crate::{Lossiness, Result};

pub fn parse(s: &str) -> Result<(Vec<Device>, Lossiness)> {
    let doc = roxmltree::Document::parse(s)?;
    let mut report = Lossiness::default();
    let mut out = Vec::new();
    for c in doc.descendants().filter(|n| n.has_tag_name("Controller")) {
        let name = c.attribute("Name").unwrap_or("controller");
        let ip = c.attribute("IP").unwrap_or("").to_string();
        let nets: Vec<_> = c.children().filter(|n| n.has_tag_name("network")).collect();
        let channels: u32 = nets
            .iter()
            .map(|n| attr_u32(*n, &["MaxChannels"]).unwrap_or(510))
            .sum();
        let proto = c
            .attribute("Protocol")
            .or_else(|| nets.first().and_then(|n| n.attribute("NetworkType")))
            .unwrap_or("E131");
        let driver = match proto.to_ascii_uppercase().as_str() {
            "DDP" => "ddp",
            "E131" | "E1.31" => "sacn",
            "ARTNET" => {
                report.note(format!(
                    "controller '{name}': Art-Net mapped to sACN (Art-Net driver is phase 5)"
                ));
                "sacn"
            }
            other => {
                report.note(format!(
                    "controller '{name}': protocol {other} not supported yet"
                ));
                continue;
            }
        };
        let universe = nets
            .first()
            .and_then(|n| attr_u32(*n, &["BaseUniverse", "Universe"]))
            .unwrap_or(1);
        out.push(Device {
            id: format!("ctl-{}", name.to_lowercase().replace(' ', "-")),
            name: name.to_string(),
            driver: driver.into(),
            address: ip,
            capabilities: vec![Capability::Pixels {
                n: channels / 3,
                order: "RGB".into(),
            }],
            tier: Tier::T0,
            timing: TimingProfile::estimate(40.0, 5.0),
            model: c.attribute("Vendor").map(String::from),
            enabled: true,
            config: serde_json::json!({ "universe": universe }),
        });
    }
    Ok((out, report))
}

#[cfg(test)]
mod tests {
    #[test]
    fn controllers() {
        let x = r#"<Networks><Controller Name="Garage F16" IP="10.0.0.50" Protocol="E131" Vendor="Falcon">
            <network NetworkType="E131" MaxChannels="510" BaseUniverse="100"/><network NetworkType="E131" MaxChannels="510"/></Controller>
            <Controller Name="Porch" IP="10.0.0.51" Protocol="DDP"><network NetworkType="DDP" MaxChannels="900"/></Controller></Networks>"#;
        let (d, _) = super::parse(x).unwrap();
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].driver, "sacn");
        assert_eq!(d[0].cells(), 340);
        assert_eq!(d[0].config["universe"], 100);
        assert_eq!(d[1].driver, "ddp");
    }
}
