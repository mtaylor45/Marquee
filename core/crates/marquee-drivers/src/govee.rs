//! Govee LAN driver. `device.config.mode`:
//! * `razer`  — DreamView stream per segment/LED (T1, ~25–30 fps on supported models)
//! * `ptreal` — per-segment BLE frames (T2; paced ≥150 ms by the timing profile)
//! * `colorwc` (default) — whole light (T2)

use std::collections::HashSet;
use std::net::UdpSocket;

use marquee_model::Device;
use marquee_sched::OutputCommand;

use crate::proto::govee as g;
use crate::stream::{cells_of, resolve};
use crate::{mean, Driver, Result};

pub struct GoveeDriver {
    sock: UdpSocket,
    razer_on: HashSet<String>,
}

impl GoveeDriver {
    pub fn new() -> Result<Self> {
        Ok(Self {
            sock: UdpSocket::bind("0.0.0.0:0")?,
            razer_on: HashSet::new(),
        })
    }

    fn send(&self, d: &Device, v: &serde_json::Value) -> Result<()> {
        let to = resolve(&d.address, g::CONTROL_PORT)?;
        self.sock.send_to(v.to_string().as_bytes(), to)?;
        Ok(())
    }

    fn mode(d: &Device) -> &str {
        d.config
            .get("mode")
            .and_then(|v| v.as_str())
            .unwrap_or("colorwc")
    }
}

impl Driver for GoveeDriver {
    fn name(&self) -> &'static str {
        "govee"
    }

    fn open(&mut self, d: &Device) -> Result<()> {
        self.send(d, &g::turn(true))?;
        if Self::mode(d) == "razer" {
            self.send(d, &g::razer_enable(true))?;
            self.razer_on.insert(d.id.clone());
        }
        Ok(())
    }

    fn apply(&mut self, d: &Device, cmd: &OutputCommand) -> Result<()> {
        let cells = cells_of(d, cmd);
        match Self::mode(d) {
            "razer" => {
                if !self.razer_on.contains(&d.id) {
                    self.open(d)?;
                }
                let gradient = d
                    .config
                    .get("gradient")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                self.send(d, &g::razer_frame(&cells, gradient))
            }
            "ptreal" => {
                for p in g::ptreal_segments(&cells) {
                    self.send(d, &p)?;
                }
                Ok(())
            }
            _ => self.send(d, &g::colorwc(mean(&cells))),
        }
    }

    fn close(&mut self, d: &Device) -> Result<()> {
        if self.razer_on.remove(&d.id) {
            self.send(d, &g::razer_enable(false))?;
        }
        Ok(())
    }
}
