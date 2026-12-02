//! T0 stream drivers: DDP, WLED realtime, sACN.

use std::collections::HashMap;
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};

use marquee_model::{Device, Rgb};
use marquee_sched::OutputCommand;

use crate::{proto, Driver, DriverError, Result};

pub(crate) fn resolve(addr: &str, default_port: u16) -> Result<SocketAddr> {
    let with_port = if addr.contains(':') {
        addr.to_string()
    } else {
        format!("{addr}:{default_port}")
    };
    with_port
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| DriverError::Config(format!("cannot resolve {addr}")))
}

pub(crate) fn cells_of(d: &Device, cmd: &OutputCommand) -> Vec<Rgb> {
    let n = d.cells() as usize;
    match cmd {
        OutputCommand::Frame { cells } | OutputCommand::Keyframe { cells, .. } => cells.clone(),
        OutputCommand::Cue { level, color, .. } => vec![color.scale(*level as f32 / 100.0); n],
        OutputCommand::Blackout => vec![Rgb::BLACK; n],
    }
}

/// Apply the device's colour order (`RGB`, `GRB`, `BRG`…) when flattening.
pub(crate) fn flatten(cells: &[Rgb], order: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(cells.len() * 3);
    let ord: Vec<char> = if order.len() == 3 {
        order.to_ascii_uppercase().chars().collect()
    } else {
        vec!['R', 'G', 'B']
    };
    for c in cells {
        for ch in &ord {
            out.push(match ch {
                'R' => c.r,
                'G' => c.g,
                _ => c.b,
            });
        }
    }
    out
}

fn order_of(d: &Device) -> String {
    d.capabilities
        .iter()
        .find_map(|c| match c {
            marquee_model::Capability::Pixels { order, .. } => Some(order.clone()),
            _ => None,
        })
        .unwrap_or_else(|| "RGB".into())
}

pub struct DdpDriver {
    sock: UdpSocket,
    seq: HashMap<String, u8>,
}

impl DdpDriver {
    pub fn new() -> Result<Self> {
        Ok(Self {
            sock: UdpSocket::bind("0.0.0.0:0")?,
            seq: HashMap::new(),
        })
    }
}

impl Driver for DdpDriver {
    fn name(&self) -> &'static str {
        "ddp"
    }
    fn apply(&mut self, d: &Device, cmd: &OutputCommand) -> Result<()> {
        let to = resolve(&d.address, proto::ddp::PORT)?;
        let seq = self.seq.entry(d.id.clone()).or_insert(0);
        *seq = (*seq % 15) + 1;
        for p in proto::ddp::packets(&flatten(&cells_of(d, cmd), &order_of(d)), *seq) {
            self.sock.send_to(&p, to)?;
        }
        Ok(())
    }
}

pub struct WledDriver {
    sock: UdpSocket,
}

impl WledDriver {
    pub fn new() -> Result<Self> {
        Ok(Self {
            sock: UdpSocket::bind("0.0.0.0:0")?,
        })
    }
}

impl Driver for WledDriver {
    fn name(&self) -> &'static str {
        "wled"
    }
    fn apply(&mut self, d: &Device, cmd: &OutputCommand) -> Result<()> {
        let to = resolve(&d.address, proto::wled::REALTIME_PORT)?;
        // 2 s timeout: WLED returns to its own effects shortly after a show stops.
        for p in proto::wled::realtime(&flatten(&cells_of(d, cmd), "RGB"), 2) {
            self.sock.send_to(&p, to)?;
        }
        Ok(())
    }
}

/// sACN: `device.config.universe` (first universe, default 1); 170 RGB pixels
/// per universe; unicast to `address` or multicast if address is `multicast`.
pub struct SacnDriver {
    sock: UdpSocket,
    cid: [u8; 16],
    seq: HashMap<u16, u8>,
}

impl SacnDriver {
    pub fn new() -> Result<Self> {
        let mut cid = [0u8; 16];
        let pid = std::process::id().to_le_bytes();
        cid[..4].copy_from_slice(&pid);
        cid[4..12].copy_from_slice(b"MARQUEE!");
        Ok(Self {
            sock: UdpSocket::bind("0.0.0.0:0")?,
            cid,
            seq: HashMap::new(),
        })
    }
}

impl Driver for SacnDriver {
    fn name(&self) -> &'static str {
        "sacn"
    }
    fn apply(&mut self, d: &Device, cmd: &OutputCommand) -> Result<()> {
        let first = d
            .config
            .get("universe")
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as u16;
        let data = flatten(&cells_of(d, cmd), &order_of(d));
        for (i, slots) in data.chunks(510).enumerate() {
            let u = first + i as u16;
            let s = self.seq.entry(u).or_insert(0);
            *s = s.wrapping_add(1);
            let p = proto::sacn::packet(&self.cid, "Marquee", u, *s, 100, slots);
            let to: SocketAddr = if d.address == "multicast" {
                let a = proto::sacn::multicast_addr(u);
                SocketAddr::from((a, proto::sacn::PORT))
            } else {
                resolve(&d.address, proto::sacn::PORT)?
            };
            self.sock.send_to(&p, to)?;
        }
        Ok(())
    }
}
