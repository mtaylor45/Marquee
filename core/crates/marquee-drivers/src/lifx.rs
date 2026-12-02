//! LIFX LAN driver: SetColor (bulbs, with native duration) and
//! SetExtendedColorZones (multizone strips/beams).

use std::net::UdpSocket;

use marquee_model::{Capability, Device, Rgb};
use marquee_sched::OutputCommand;

use crate::proto::lifx::{self as l, Hsbk};
use crate::stream::{cells_of, resolve};
use crate::{mean, Driver, Result};

pub struct LifxDriver {
    sock: UdpSocket,
    source: u32,
    seq: u8,
}

impl LifxDriver {
    pub fn new() -> Result<Self> {
        Ok(Self {
            sock: UdpSocket::bind("0.0.0.0:0")?,
            source: 0x4d51_0001 ^ std::process::id(),
            seq: 0,
        })
    }

    fn target(d: &Device) -> u64 {
        d.config
            .get("mac")
            .and_then(|v| v.as_str())
            .and_then(l::target_from_mac)
            .unwrap_or(0)
    }

    fn kelvin(d: &Device) -> u16 {
        d.config
            .get("kelvin")
            .and_then(|v| v.as_u64())
            .unwrap_or(3500) as u16
    }
}

impl Driver for LifxDriver {
    fn name(&self) -> &'static str {
        "lifx"
    }

    fn open(&mut self, d: &Device) -> Result<()> {
        let to = resolve(&d.address, l::PORT)?;
        self.sock
            .send_to(&l::set_power(self.source, Self::target(d), 0, true, 0), to)?;
        Ok(())
    }

    fn apply(&mut self, d: &Device, cmd: &OutputCommand) -> Result<()> {
        let to = resolve(&d.address, l::PORT)?;
        self.seq = self.seq.wrapping_add(1);
        let duration = match cmd {
            OutputCommand::Keyframe { transition_ms, .. } => *transition_ms,
            _ => 0,
        };
        let cells = cells_of(d, cmd);
        let k = Self::kelvin(d);
        let multizone = d.has(|c| matches!(c, Capability::Segments { n } if *n > 1));
        if multizone {
            let zones: Vec<Hsbk> = cells.iter().map(|c| Hsbk::from_rgb(*c, k)).collect();
            for m in l::set_extended_zones(self.source, Self::target(d), self.seq, &zones, duration)
            {
                self.sock.send_to(&m, to)?;
            }
        } else {
            let c: Rgb = mean(&cells);
            self.sock.send_to(
                &l::set_color(
                    self.source,
                    Self::target(d),
                    self.seq,
                    Hsbk::from_rgb(c, k),
                    duration,
                ),
                to,
            )?;
        }
        Ok(())
    }
}
