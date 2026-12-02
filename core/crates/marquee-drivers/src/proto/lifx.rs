//! LIFX LAN protocol (UDP 56700), little-endian, 36-byte header.
//! Keep to <= 20 messages/s per device.

use marquee_model::Rgb;

pub const PORT: u16 = 56700;
pub const GET_SERVICE: u16 = 2;
pub const STATE_SERVICE: u16 = 3;
pub const SET_POWER: u16 = 117;
pub const SET_COLOR: u16 = 102;
pub const SET_EXTENDED_COLOR_ZONES: u16 = 510;
pub const MAX_EXTENDED_ZONES: usize = 82;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hsbk {
    pub h: u16,
    pub s: u16,
    pub b: u16,
    pub k: u16,
}

impl Hsbk {
    pub fn from_rgb(c: Rgb, kelvin: u16) -> Self {
        let hsv = c.to_hsv();
        Self {
            h: ((hsv.h / 360.0) * 65535.0).round() as u16,
            s: (hsv.s * 65535.0).round() as u16,
            b: (hsv.v * 65535.0).round() as u16,
            k: kelvin,
        }
    }
    fn write(&self, p: &mut Vec<u8>) {
        for v in [self.h, self.s, self.b, self.k] {
            p.extend_from_slice(&v.to_le_bytes());
        }
    }
}

/// Header + payload. `target` 0 with tagged=true for broadcast.
pub fn message(
    msg_type: u16,
    source: u32,
    target: u64,
    seq: u8,
    ack: bool,
    payload: &[u8],
) -> Vec<u8> {
    let size = 36 + payload.len();
    let tagged = target == 0;
    let mut p = Vec::with_capacity(size);
    p.extend_from_slice(&(size as u16).to_le_bytes());
    let proto: u16 = 1024 | 0x1000 | if tagged { 0x2000 } else { 0 };
    p.extend_from_slice(&proto.to_le_bytes());
    p.extend_from_slice(&source.to_le_bytes());
    p.extend_from_slice(&target.to_le_bytes());
    p.extend_from_slice(&[0; 6]);
    p.push(if ack { 0x02 } else { 0x00 });
    p.push(seq);
    p.extend_from_slice(&[0; 8]);
    p.extend_from_slice(&msg_type.to_le_bytes());
    p.extend_from_slice(&[0; 2]);
    p.extend_from_slice(payload);
    p
}

pub fn set_color(source: u32, target: u64, seq: u8, c: Hsbk, duration_ms: u32) -> Vec<u8> {
    let mut pl = vec![0u8];
    c.write(&mut pl);
    pl.extend_from_slice(&duration_ms.to_le_bytes());
    message(SET_COLOR, source, target, seq, false, &pl)
}

pub fn set_power(source: u32, target: u64, seq: u8, on: bool, duration_ms: u32) -> Vec<u8> {
    let mut pl = Vec::new();
    pl.extend_from_slice(&(if on { 65535u16 } else { 0 }).to_le_bytes());
    pl.extend_from_slice(&duration_ms.to_le_bytes());
    message(SET_POWER, source, target, seq, false, &pl)
}

/// One message per 82 zones.
pub fn set_extended_zones(
    source: u32,
    target: u64,
    seq: u8,
    zones: &[Hsbk],
    duration_ms: u32,
) -> Vec<Vec<u8>> {
    zones
        .chunks(MAX_EXTENDED_ZONES)
        .enumerate()
        .map(|(i, ch)| {
            let mut pl = Vec::with_capacity(8 + 82 * 8);
            pl.extend_from_slice(&duration_ms.to_le_bytes());
            pl.push(1); // apply
            pl.extend_from_slice(&((i * MAX_EXTENDED_ZONES) as u16).to_le_bytes());
            pl.push(ch.len() as u8);
            for z in 0..MAX_EXTENDED_ZONES {
                ch.get(z)
                    .copied()
                    .unwrap_or(Hsbk {
                        h: 0,
                        s: 0,
                        b: 0,
                        k: 3500,
                    })
                    .write(&mut pl);
            }
            message(SET_EXTENDED_COLOR_ZONES, source, target, seq, false, &pl)
        })
        .collect()
}

pub fn get_service(source: u32) -> Vec<u8> {
    message(GET_SERVICE, source, 0, 0, false, &[])
}

/// Parse (type, target) from a received message.
pub fn parse_header(b: &[u8]) -> Option<(u16, u64)> {
    if b.len() < 36 {
        return None;
    }
    let ty = u16::from_le_bytes([b[32], b[33]]);
    let target = u64::from_le_bytes(b[8..16].try_into().ok()?);
    Some((ty, target))
}

/// Target from a MAC string `d0:73:d5:01:02:03`.
pub fn target_from_mac(mac: &str) -> Option<u64> {
    let bytes: Vec<u8> = mac
        .split(':')
        .filter_map(|h| u8::from_str_radix(h, 16).ok())
        .collect();
    if bytes.len() != 6 {
        return None;
    }
    let mut t = [0u8; 8];
    t[..6].copy_from_slice(&bytes);
    Some(u64::from_le_bytes(t))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn header_and_set_color() {
        let m = set_color(42, 0, 1, Hsbk::from_rgb(Rgb::new(255, 0, 0), 3500), 250);
        assert_eq!(m.len(), 36 + 13);
        assert_eq!(u16::from_le_bytes([m[0], m[1]]) as usize, m.len());
        assert_eq!(u16::from_le_bytes([m[2], m[3]]) & 0x3fff, 0x3400);
        assert_eq!(parse_header(&m).unwrap().0, SET_COLOR);
        assert_eq!(u32::from_le_bytes(m[45..49].try_into().unwrap()), 250);
        let hs = Hsbk::from_rgb(Rgb::new(0, 255, 0), 3500);
        assert!((hs.h as i32 - 21845).abs() < 2);
    }
    #[test]
    fn extended_zones() {
        let z = vec![
            Hsbk {
                h: 1,
                s: 2,
                b: 3,
                k: 3500
            };
            100
        ];
        let m = set_extended_zones(1, 5, 0, &z, 0);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].len(), 36 + 8 + 82 * 8);
        assert_eq!(u16::from_le_bytes([m[1][41], m[1][42]]), 82);
        assert_eq!(m[1][43], 18);
        assert_eq!(target_from_mac("d0:73:d5:00:00:01").unwrap() & 0xff, 0xd0);
    }
}
