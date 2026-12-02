//! Protocol simulators for tests and `marquee sim`: they bind local UDP
//! ports, answer discovery and record every packet received.

use std::net::{SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::proto::lifx as l;

pub type Packets = Arc<Mutex<Vec<(Duration, Vec<u8>)>>>;

/// Records every datagram on a port, with arrival time since start.
pub struct UdpCapture {
    pub addr: SocketAddr,
    pub packets: Packets,
}

impl UdpCapture {
    pub fn bind(addr: &str) -> std::io::Result<Self> {
        Self::spawn(UdpSocket::bind(addr)?, |_, _, _| None)
    }

    /// `respond(packet, from, socket)` may return a reply datagram.
    pub fn spawn(
        sock: UdpSocket,
        respond: impl Fn(&[u8], SocketAddr, &UdpSocket) -> Option<Vec<u8>> + Send + 'static,
    ) -> std::io::Result<Self> {
        let addr = sock.local_addr()?;
        let packets: Packets = Default::default();
        let p = packets.clone();
        sock.set_read_timeout(Some(Duration::from_millis(200)))?;
        let start = std::time::Instant::now();
        thread::spawn(move || {
            let mut buf = vec![0u8; 65536];
            loop {
                match sock.recv_from(&mut buf) {
                    Ok((n, from)) => {
                        let pkt = buf[..n].to_vec();
                        if let Some(r) = respond(&pkt, from, &sock) {
                            let _ = sock.send_to(&r, from);
                        }
                        let mut g = p.lock().unwrap();
                        g.push((start.elapsed(), pkt));
                        if Arc::strong_count(&p) == 1 {
                            return;
                        }
                    }
                    Err(_) => {
                        if Arc::strong_count(&p) == 1 {
                            return;
                        }
                    }
                }
            }
        });
        Ok(Self { addr, packets })
    }

    pub fn wait_for(&self, n: usize, timeout: Duration) -> Vec<Vec<u8>> {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let g = self.packets.lock().unwrap();
            if g.len() >= n || std::time::Instant::now() > deadline {
                return g.iter().map(|p| p.1.clone()).collect();
            }
            drop(g);
            thread::sleep(Duration::from_millis(5));
        }
    }
}

/// A fake Govee light: answers scans (to `reply_port` on the sender's IP)
/// and records control packets.
pub fn govee_light(
    bind: &str,
    sku: &str,
    mac: &str,
    reply_port: u16,
) -> std::io::Result<UdpCapture> {
    let sock = UdpSocket::bind(bind)?;
    let (sku, mac) = (sku.to_string(), mac.to_string());
    UdpCapture::spawn(sock, move |pkt, from, s| {
        let v: serde_json::Value = serde_json::from_slice(pkt).ok()?;
        if v["msg"]["cmd"] == "scan" {
            let ip = s.local_addr().ok()?.ip().to_string();
            let reply = serde_json::json!({"msg": {"cmd": "scan", "data": {"ip": ip, "device": mac, "sku": sku, "bleVersionHard": "3.01.01", "wifiVersionSoft": "1.02.11"}}});
            let _ = s.send_to(reply.to_string().as_bytes(), (from.ip(), reply_port));
        }
        None
    })
}

/// A fake LIFX bulb: answers GetService with StateService.
pub fn lifx_bulb(bind: &str, mac: [u8; 6]) -> std::io::Result<UdpCapture> {
    let sock = UdpSocket::bind(bind)?;
    let port = sock.local_addr()?.port();
    UdpCapture::spawn(sock, move |pkt, _from, _s| {
        let (ty, _) = l::parse_header(pkt)?;
        if ty != l::GET_SERVICE {
            return None;
        }
        let mut t = [0u8; 8];
        t[..6].copy_from_slice(&mac);
        let mut payload = vec![1u8];
        payload.extend_from_slice(&(port as u32).to_le_bytes());
        Some(l::message(
            l::STATE_SERVICE,
            0,
            u64::from_le_bytes(t),
            0,
            false,
            &payload,
        ))
    })
}
