//! Ecosystem connections and discovery.
//!
//! `connect` validates credentials (or pairs) and stores them in
//! `connections.json`; `discover` lists what the ecosystem can offer, each
//! with a suggested catalog model, so the Add device wizard can pre-fill it.

use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use serde_json::{json, Map, Value};

use marquee_model::Catalog;

use crate::plugins::PluginManager;
use crate::project::Project;

/// Something an ecosystem reported that can become a Marquee device.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Candidate {
    /// Stable reference (MAC, entity id, LEAP device id…).
    pub reference: String,
    pub name: String,
    /// What the ecosystem calls it (Govee SKU, LEAP type, `light:rgb`…).
    pub reported: String,
    pub address: String,
    pub suggested_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cells: Option<u32>,
    /// Extra device config the wizard should pass back on add.
    pub config: Map<String, Value>,
    /// Already added as a device in this project.
    pub added: bool,
}

fn s(v: &Value, k: &str) -> String {
    v.get(k)
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string()
}

fn param(p: &Map<String, Value>, k: &str) -> Result<String> {
    p.get(k)
        .and_then(|v| v.as_str())
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| anyhow!("{k} is required"))
}

fn http() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(8))
        .build()
}

fn get_json(url: &str, bearer: Option<&str>) -> Result<Value> {
    let mut r = http().get(url);
    if let Some(t) = bearer.filter(|t| !t.is_empty()) {
        r = r.set("Authorization", &format!("Bearer {t}"));
    }
    let resp = r.call().map_err(|e| match e {
        ureq::Error::Status(401, _) | ureq::Error::Status(403, _) => {
            anyhow!("{url} rejected the token")
        }
        other => anyhow!("couldn't reach {url}: {other}"),
    })?;
    Ok(resp.into_json()?)
}

#[cfg_attr(not(feature = "hue"), allow(dead_code))]
fn http_body(raw: &str) -> &str {
    raw.split_once("\r\n\r\n")
        .map(|(_, b)| b)
        .unwrap_or(raw)
        .trim()
}

/// Validate and store a connection. Returns the stored parameters with secrets masked.
pub fn connect(
    p: &Project,
    plugins: &PluginManager,
    eco_id: &str,
    params: Map<String, Value>,
) -> Result<Map<String, Value>> {
    let cat = p.catalog()?;
    let eco = cat
        .ecosystem(eco_id)
        .ok_or_else(|| anyhow!("unknown ecosystem {eco_id}"))?;
    if !eco.available() {
        bail!("{} support is planned but not available yet", eco.name);
    }
    let mut stored = Map::new();
    match eco_id {
        "hue" => {
            let bridge = param(&params, "bridge")?;
            stored.insert("bridge".into(), bridge.clone().into());
            if let (Ok(app), Ok(key)) = (
                param(&params, "application_id"),
                param(&params, "clientkey"),
            ) {
                stored.insert("application_id".into(), app.into());
                stored.insert("clientkey".into(), key.into());
            } else {
                let (app, key) = hue_pair(&bridge)?;
                stored.insert("application_id".into(), app.into());
                stored.insert("clientkey".into(), key.into());
            }
        }
        "home-assistant" => {
            let url = param(&params, "url")?.trim_end_matches('/').to_string();
            let token = param(&params, "token")?;
            let v = get_json(&format!("{url}/api/"), Some(&token))?;
            if v.get("message").is_none() {
                bail!("{url} doesn't look like Home Assistant");
            }
            stored.insert("ha_url".into(), url.into());
            stored.insert("token".into(), token.into());
        }
        "lumitunes" => {
            let url = param(&params, "url")?.trim_end_matches('/').to_string();
            let token = param(&params, "token").ok();
            get_json(&format!("{url}/api/state"), token.as_deref())
                .context("lumitunes didn't answer")?;
            stored.insert("url".into(), url.into());
            if let Some(t) = token {
                stored.insert("token".into(), t.into());
            }
        }
        "lutron-caseta" => {
            let bridge = param(&params, "bridge")?;
            let assets = plugins.call(
                "leap",
                "pair",
                json!({"params": {"bridge": bridge}}),
                Duration::from_secs(200),
            )?;
            stored.insert("bridge".into(), bridge.into());
            for k in ["ca", "cert", "key"] {
                stored.insert(
                    k.into(),
                    assets
                        .get(k)
                        .cloned()
                        .ok_or_else(|| anyhow!("pairing returned no {k}"))?,
                );
            }
        }
        _ => {}
    }
    stored.insert("connected_at".into(), chrono::Utc::now().timestamp().into());
    let mut all = p.connections()?;
    all.insert(eco_id.to_string(), stored.clone());
    p.save_connections(&all)?;
    Ok(mask(&cat, eco_id, stored))
}

/// Replace secret values with `********`.
pub fn mask(cat: &Catalog, eco_id: &str, mut m: Map<String, Value>) -> Map<String, Value> {
    let secret_fields: Vec<String> = cat
        .ecosystem(eco_id)
        .map(|e| {
            e.fields
                .iter()
                .filter(|f| f.kind == "secret")
                .map(|f| f.key.clone())
                .collect()
        })
        .unwrap_or_default();
    for (k, v) in m.iter_mut() {
        if secret_fields.contains(k)
            || ["token", "clientkey", "key", "cert", "ca"].contains(&k.as_str())
        {
            *v = "********".into();
        }
    }
    m
}

#[cfg(feature = "hue")]
fn hue_pair(bridge: &str) -> Result<(String, String)> {
    let raw = marquee_drivers::hue::dtls::https(
        bridge,
        "POST",
        "/api",
        "",
        r#"{"devicetype":"marquee#server","generateclientkey":true}"#,
    )?;
    let v: Value = serde_json::from_str(http_body(&raw))?;
    if let Some(ok) = v.get(0).and_then(|x| x.get("success")) {
        return Ok((s(ok, "username"), s(ok, "clientkey")));
    }
    let desc = v
        .get(0)
        .and_then(|x| x.get("error"))
        .map(|e| s(e, "description"))
        .unwrap_or_else(|| "unexpected reply".into());
    bail!("the bridge said: {desc}. Press the link button on the bridge, then connect again within 30 seconds")
}

#[cfg(not(feature = "hue"))]
fn hue_pair(_bridge: &str) -> Result<(String, String)> {
    bail!("this build has no Hue support")
}

/// List what an ecosystem can add, with suggested catalog models.
pub fn discover(p: &Project, plugins: &PluginManager, eco_id: &str) -> Result<Vec<Candidate>> {
    let cat = p.catalog()?;
    let conn = p.connections()?.get(eco_id).cloned();
    let need = || {
        conn.clone()
            .ok_or_else(|| anyhow!("connect {eco_id} first"))
    };
    let t = Duration::from_millis(2500);
    let mut out: Vec<Candidate> = match eco_id {
        "govee" => {
            marquee_drivers::discovery::govee(t, None, marquee_drivers::proto::govee::REPLY_PORT)?
                .into_iter()
                .map(|f| {
                    let m = cat
                        .match_model("govee", &f.model)
                        .map(|m| m.id.clone())
                        .or_else(|| Some("govee-generic-light".into()));
                    Candidate {
                        reference: f.id,
                        name: f.name,
                        reported: f.model,
                        address: f.address,
                        suggested_model: m,
                        cells: None,
                        config: Map::new(),
                        added: false,
                    }
                })
                .collect()
        }
        "lifx" => marquee_drivers::discovery::lifx(t, None)?
            .into_iter()
            .map(|f| {
                let mut config = Map::new();
                config.insert("mac".into(), f.id.clone().into());
                Candidate {
                    reference: f.id,
                    name: f.name,
                    reported: "bulb".into(),
                    address: f.address,
                    suggested_model: Some("lifx-bulb".into()),
                    cells: None,
                    config,
                    added: false,
                }
            })
            .collect(),
        "hue" => hue_areas(&need()?)?,
        "home-assistant" => ha_entities(&cat, &need()?)?,
        "lumitunes" => lumitunes_channels(&need()?)?,
        "lutron-caseta" => {
            let c = need()?;
            let list = plugins.call(
                "leap",
                "list_devices",
                json!({"connection": c}),
                Duration::from_secs(20),
            )?;
            list.as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(|d| {
                    let ty = s(&d, "type");
                    Candidate {
                        reference: s(&d, "device_id"),
                        name: s(&d, "name"),
                        address: format!("device/{}", s(&d, "device_id")),
                        suggested_model: cat
                            .match_model("lutron-caseta", &ty)
                            .map(|m| m.id.clone()),
                        reported: ty,
                        cells: None,
                        config: Map::new(),
                        added: false,
                    }
                })
                .collect()
        }
        _ => vec![],
    };
    let devices = p.devices()?;
    for c in out.iter_mut() {
        c.added = devices.iter().any(|d| {
            d.config.get("connection").and_then(|v| v.as_str()) == Some(eco_id)
                && (d.address == c.address
                    && d.config.get("channel") == c.config.get("channel")
                    && d.config.get("config_id") == c.config.get("config_id"))
        });
    }
    Ok(out)
}

#[cfg(feature = "hue")]
fn hue_areas(c: &Map<String, Value>) -> Result<Vec<Candidate>> {
    let bridge = param(c, "bridge")?;
    let app = param(c, "application_id")?;
    let raw = marquee_drivers::hue::dtls::https(
        &bridge,
        "GET",
        "/clip/v2/resource/entertainment_configuration",
        &app,
        "",
    )?;
    let v: Value = serde_json::from_str(http_body(&raw))?;
    Ok(v["data"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|a| {
            let id = s(a, "id");
            let mut config = Map::new();
            config.insert("config_id".into(), id.clone().into());
            Candidate {
                reference: id,
                name: a["metadata"]["name"]
                    .as_str()
                    .unwrap_or("Entertainment area")
                    .into(),
                reported: "entertainment_configuration".into(),
                address: bridge.clone(),
                suggested_model: Some("hue-entertainment-area".into()),
                cells: a["channels"].as_array().map(|c| c.len() as u32),
                config,
                added: false,
            }
        })
        .collect())
}

#[cfg(not(feature = "hue"))]
fn hue_areas(_c: &Map<String, Value>) -> Result<Vec<Candidate>> {
    bail!("this build has no Hue support")
}

/// HA light/switch entities → candidates. `light:<best colour mode>` or `switch`.
pub fn ha_candidates(cat: &Catalog, states: &Value) -> Vec<Candidate> {
    let mut out = vec![];
    for st in states.as_array().cloned().unwrap_or_default() {
        let id = s(&st, "entity_id");
        let (domain, _) = id.split_once('.').unwrap_or(("", ""));
        let reported = match domain {
            "light" => {
                let modes: Vec<String> = st["attributes"]["supported_color_modes"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|m| m.as_str().map(String::from))
                    .collect();
                let best = [
                    "rgbww",
                    "rgbw",
                    "rgb",
                    "hs",
                    "xy",
                    "color_temp",
                    "brightness",
                    "onoff",
                ]
                .into_iter()
                .find(|m| modes.iter().any(|x| x == m))
                .unwrap_or("brightness");
                format!("light:{best}")
            }
            "switch" => "switch".into(),
            _ => continue,
        };
        out.push(Candidate {
            name: st["attributes"]["friendly_name"]
                .as_str()
                .unwrap_or(&id)
                .to_string(),
            suggested_model: cat
                .match_model("home-assistant", &reported)
                .map(|m| m.id.clone()),
            reference: id.clone(),
            address: id,
            reported,
            cells: None,
            config: Map::new(),
            added: false,
        });
    }
    out.sort_by(|a, b| a.address.cmp(&b.address));
    out
}

fn ha_entities(cat: &Catalog, c: &Map<String, Value>) -> Result<Vec<Candidate>> {
    let url = param(c, "ha_url")?;
    let token = param(c, "token")?;
    Ok(ha_candidates(
        cat,
        &get_json(&format!("{url}/api/states"), Some(&token))?,
    ))
}

/// LiteTunes: the light, six outlets and the speaker.
pub fn lumitunes_channels(c: &Map<String, Value>) -> Result<Vec<Candidate>> {
    let url = param(c, "url")?;
    let mut out = vec![];
    let mut add = |channel: &str, name: String, model: &str| {
        let mut config = Map::new();
        config.insert("channel".into(), channel.into());
        out.push(Candidate {
            reference: channel.into(),
            name,
            reported: channel.split(':').next().unwrap_or(channel).into(),
            address: url.clone(),
            suggested_model: Some(model.into()),
            cells: None,
            config,
            added: false,
        });
    };
    add("light", "LiteTunes light".into(), "litetunes-light");
    for n in 1..=6 {
        add(
            &format!("relay:{n}"),
            format!("LiteTunes outlet {n}"),
            "litetunes-outlet",
        );
    }
    add("speaker", "LiteTunes speaker".into(), "litetunes-speaker");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ha_states_become_candidates() {
        let cat = Catalog::bundled();
        let states = json!([
            {"entity_id": "light.porch_group", "attributes": {"friendly_name": "Porch group", "supported_color_modes": ["xy", "color_temp"]}},
            {"entity_id": "light.hall", "attributes": {"supported_color_modes": ["brightness"]}},
            {"entity_id": "switch.fog_machine", "attributes": {"friendly_name": "Fog machine"}},
            {"entity_id": "sensor.temp", "attributes": {}}
        ]);
        let c = ha_candidates(&cat, &states);
        assert_eq!(c.len(), 3);
        let by = |id: &str| {
            c.iter()
                .find(|x| x.address == id)
                .unwrap()
                .suggested_model
                .clone()
                .unwrap()
        };
        assert_eq!(by("light.porch_group"), "ha-color-light");
        assert_eq!(by("light.hall"), "ha-dimmable-light");
        assert_eq!(by("switch.fog_machine"), "ha-switch");
    }

    #[test]
    fn lumitunes_lists_outlets() {
        let mut m = Map::new();
        m.insert("url".into(), "http://lt:8080".into());
        let c = lumitunes_channels(&m).unwrap();
        assert_eq!(c.len(), 8);
        assert_eq!(c[3].config["channel"], "relay:3");
        assert_eq!(c[3].suggested_model.as_deref(), Some("litetunes-outlet"));
    }

    #[test]
    fn masking() {
        let cat = Catalog::bundled();
        let mut m = Map::new();
        m.insert("ha_url".into(), "http://x".into());
        m.insert("token".into(), "abc".into());
        let out = mask(&cat, "home-assistant", m);
        assert_eq!(out["token"], "********");
        assert_eq!(out["ha_url"], "http://x");
    }
}
