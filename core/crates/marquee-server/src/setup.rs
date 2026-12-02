//! Setup plans: a JSON list of catalog devices + placements + groups that
//! can be applied to a project in one go (`marquee setup apply plan.json`).

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

use marquee_model::{DeviceRequest, Group};

use crate::project::Project;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub name: String,
    #[serde(default)]
    pub notes: String,
    pub devices: Vec<DeviceRequest>,
    #[serde(default)]
    pub groups: Vec<Group>,
}

#[derive(Debug, Default, Serialize)]
pub struct ApplyReport {
    pub added: Vec<String>,
    pub skipped: Vec<String>,
    pub groups: Vec<String>,
}

/// Add every device in the plan that isn't already in the project.
pub fn apply(p: &Project, plan: &Plan) -> Result<ApplyReport> {
    let cat = p.catalog()?;
    let mut devices = p.devices()?;
    let mut layout = p.layout()?;
    let mut report = ApplyReport::default();
    for req in &plan.devices {
        if devices.iter().any(|d| d.id == req.id) {
            report.skipped.push(req.id.clone());
            continue;
        }
        let (d, f) = cat
            .instantiate(req)
            .map_err(|e| anyhow::anyhow!("{}: {e}", req.id))?;
        devices.push(d);
        layout.fixtures.retain(|x| x.id != f.id);
        layout.fixtures.push(f);
        report.added.push(req.id.clone());
    }
    for g in &plan.groups {
        for m in &g.members {
            if layout.fixture(m).is_none() && !plan.groups.iter().any(|x| &x.id == m) {
                bail!("group {} refers to unknown member {m}", g.id);
            }
        }
        layout.groups.retain(|x| x.id != g.id);
        layout.groups.push(g.clone());
        report.groups.push(g.id.clone());
    }
    p.save_devices(&devices)?;
    p.save_layout(&layout)?;
    Ok(report)
}

/// Fill `address: "discover"` placeholders from discovered candidates whose
/// suggested model matches, in plan order. Returns (device, address) pairs.
pub fn resolve(
    p: &Project,
    eco: &str,
    candidates: &[crate::ecosystems::Candidate],
) -> Result<Vec<(String, String)>> {
    let mut devices = p.devices()?;
    let mut out = vec![];
    for c in candidates.iter().filter(|c| !c.added) {
        let Some(model) = &c.suggested_model else {
            continue;
        };
        let slot = devices.iter_mut().find(|d| {
            d.address == "discover"
                && d.config.get("connection").and_then(|v| v.as_str()) == Some(eco)
                && d.config.get("catalog_model").and_then(|v| v.as_str()) == Some(model.as_str())
        });
        if let Some(d) = slot {
            d.address = c.address.clone();
            if let Some(cfg) = d.config.as_object_mut() {
                for (k, v) in &c.config {
                    cfg.insert(k.clone(), v.clone());
                }
                cfg.insert("reference".into(), c.reference.clone().into());
            }
            out.push((d.id.clone(), c.address.clone()));
        }
    }
    p.save_devices(&devices)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecosystems::Candidate;

    const PLAN: &str = include_str!("../../../../examples/plans/front-yard.json");

    fn tmp() -> Project {
        let d = std::env::temp_dir().join(format!(
            "mq-plan-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        Project::open(d).unwrap()
    }

    #[test]
    fn front_yard_plan_applies_and_resolves() {
        let p = tmp();
        let plan: Plan = serde_json::from_str(PLAN).unwrap();
        let r = apply(&p, &plan).unwrap();
        assert_eq!(r.added.len(), plan.devices.len());
        assert_eq!(
            apply(&p, &plan).unwrap().skipped.len(),
            plan.devices.len(),
            "idempotent"
        );
        let devices = p.devices().unwrap();
        let roof = devices.iter().find(|d| d.id == "roof").unwrap();
        assert_eq!((roof.driver.as_str(), roof.cells()), ("govee", 20));
        let plug = devices.iter().find(|d| d.id == "strings-left").unwrap();
        assert_eq!(plug.driver, "plugin:leap");
        assert_eq!(
            devices.iter().find(|d| d.id == "outlet-3").unwrap().config["channel"],
            "relay:3"
        );
        assert_eq!(
            p.layout().unwrap().resolve("all").len(),
            devices.len() - 1,
            "everything but the speaker"
        );

        let cand = |addr: &str, model: &str| Candidate {
            reference: addr.into(),
            name: "x".into(),
            reported: "".into(),
            address: addr.into(),
            suggested_model: Some(model.into()),
            cells: None,
            config: Default::default(),
            added: false,
        };
        let got = resolve(
            &p,
            "govee",
            &[
                cand("10.0.0.5", "govee-h6004"),
                cand("10.0.0.6", "govee-h6004"),
                cand("10.0.0.9", "govee-h706c"),
                cand("10.0.0.7", "govee-generic-light"),
            ],
        )
        .unwrap();
        assert_eq!(
            got,
            vec![
                ("sconce-porch-l".into(), "10.0.0.5".into()),
                ("sconce-porch-r".into(), "10.0.0.6".into()),
                ("roof".into(), "10.0.0.9".into())
            ]
        );
        std::fs::remove_dir_all(&p.root).unwrap();
    }
}
