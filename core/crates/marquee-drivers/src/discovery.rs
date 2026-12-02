//! Device discovery and default capability/timing profiles.
//!
//! Multicast/broadcast discovery only works with host networking (or
//! macvlan/ipvlan L2) — see docs/deploy.md.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use marquee_model::{Capability, Device, Tier, TimingProfile};

use crate::proto::{govee as g, lifx as l};
use crate::Result;

/// Default tier + timing for a driver/mode before calibration. Sources are
/// noted in docs/devices.md; all numbers are starting estimates.
pub fn default_profile(driver: &str, mode: Option<&str>) -> (Tier, TimingProfile) {
    match (driver, mode) {
        ("ddp", _) | ("wled", _) | ("sacn", _) => (Tier::T0, TimingProfile::estimate(40.0, 5.0)),
        ("hue-entertainment", _) => (Tier::T1, TimingProfile::estimate(25.0, 40.0)),
        ("govee", Some("razer")) => (Tier::T1, TimingProfile::estimate(25.0, 40.0)),
        // ptReal: devices drop packets while busy → >= 150 ms spacing.
        ("govee", Some("ptreal")) => (Tier::T2, TimingProfile::estimate(6.0, 60.0)),
        ("govee", _) => (Tier::T2, TimingProfile::estimate(10.0, 40.0)),
        // LIFX: max recommended 20 msgs/s per device; keep headroom.
        ("lifx", _) => (
            Tier::T2,
            TimingProfile::estimate(15.0, 30.0).with_transition(0, 60_000),
        ),
        ("nanoleaf", _) => (Tier::T2, TimingProfile::estimate(10.0, 100.0)),
        ("hue-rest", _) => (
            Tier::T3,
            TimingProfile::estimate(2.0, 300.0).with_transition(100, 60_000),
        ),
        ("zigbee", _) | ("ha-entity", _) => (
            Tier::T3,
            TimingProfile::estimate(1.0, 400.0).with_transition(100, 60_000),
        ),
        ("plugin:leap", _) => (
            Tier::T4,
            TimingProfile::estimate(0.5, 1500.0).with_transition(0, 60_000),
        ),
        ("plugin:lumitunes", _) => (Tier::T4, TimingProfile::estimate(0.5, 300.0)),
        _ => (Tier::T3, TimingProfile::estimate(1.0, 500.0)),
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Found {
    pub driver: String,
    pub id: String,
    pub address: String,
    pub model: String,
    pub name: String,
}

impl Found {
    pub fn into_device(self) -> Device {
        let mode = if self.driver == "govee" {
            Some("colorwc")
        } else {
            None
        };
        let (tier, timing) = default_profile(&self.driver, mode);
        Device {
            id: self.id.clone(),
            name: self.name,
            driver: self.driver,
            address: self.address,
            capabilities: vec![Capability::Onoff, Capability::Dimmer, Capability::Rgb],
            tier,
            timing,
            model: Some(self.model),
            enabled: true,
            config: if let Some(m) = mode {
                serde_json::json!({ "mode": m })
            } else {
                serde_json::json!({ "mac": self.id })
            },
        }
    }
}

/// Govee: multicast scan to 239.255.255.250:4001, replies on :4002.
/// `target` overrides the scan destination (simulators/tests).
pub fn govee(timeout: Duration, target: Option<SocketAddr>, reply_port: u16) -> Result<Vec<Found>> {
    let rx = UdpSocket::bind(("0.0.0.0", reply_port))?;
    let _ = rx.join_multicast_v4(&Ipv4Addr::from(g::SCAN_GROUP), &Ipv4Addr::UNSPECIFIED);
    let tx = UdpSocket::bind("0.0.0.0:0")?;
    let to = target.unwrap_or_else(|| SocketAddr::from((g::SCAN_GROUP, g::SCAN_PORT)));
    tx.send_to(g::scan().to_string().as_bytes(), to)?;
    let mut found = BTreeMap::new();
    let deadline = Instant::now() + timeout;
    let mut buf = [0u8; 4096];
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        rx.set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
        let Ok((n, from)) = rx.recv_from(&mut buf) else {
            break;
        };
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&buf[..n]) else {
            continue;
        };
        let d = &v["msg"]["data"];
        if v["msg"]["cmd"] != "scan" {
            continue;
        }
        let ip = d["ip"]
            .as_str()
            .map(String::from)
            .unwrap_or_else(|| from.ip().to_string());
        let id = d["device"].as_str().unwrap_or(&ip).to_string();
        let model = d["sku"].as_str().unwrap_or("unknown").to_string();
        found.entry(id.clone()).or_insert(Found {
            driver: "govee".into(),
            id,
            address: ip,
            name: format!("Govee {model}"),
            model,
        });
    }
    Ok(found.into_values().collect())
}

/// LIFX: broadcast GetService, collect StateService replies.
pub fn lifx(timeout: Duration, target: Option<SocketAddr>) -> Result<Vec<Found>> {
    let s = UdpSocket::bind("0.0.0.0:0")?;
    s.set_broadcast(true)?;
    let to = target.unwrap_or_else(|| SocketAddr::from(([255, 255, 255, 255], l::PORT)));
    s.send_to(&l::get_service(0x4d51_0002), to)?;
    let mut found = BTreeMap::new();
    let deadline = Instant::now() + timeout;
    let mut buf = [0u8; 1024];
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        s.set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
        let Ok((n, from)) = s.recv_from(&mut buf) else {
            break;
        };
        let Some((ty, target)) = l::parse_header(&buf[..n]) else {
            continue;
        };
        if ty != l::STATE_SERVICE {
            continue;
        }
        let mac = target.to_le_bytes()[..6]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(":");
        let addr = if from.port() == l::PORT {
            from.ip().to_string()
        } else {
            from.to_string()
        };
        found.entry(mac.clone()).or_insert(Found {
            driver: "lifx".into(),
            id: mac.clone(),
            address: addr,
            model: "lifx".into(),
            name: format!("LIFX {}", &mac[9..]),
        });
    }
    Ok(found.into_values().collect())
}
