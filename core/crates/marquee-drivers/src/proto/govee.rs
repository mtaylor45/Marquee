//! Govee LAN API (UDP). Scan → 239.255.255.250:4001, replies → :4002,
//! control → device:4003. JSON envelopes `{"msg":{"cmd":…,"data":…}}`.
//!
//! * `colorwc`  — whole-light colour (documented LAN API)
//! * `razer`    — DreamView per-LED/segment stream (community-documented;
//!   model-dependent, probe before relying on it)
//! * `ptReal`   — BLE frames tunnelled over LAN; per-segment colour via a
//!   segment bitmask (model-dependent). Devices drop packets
//!   that arrive while busy: pace >= 150 ms, <= 12 frames/packet.

use base64::Engine;
use serde_json::{json, Value};

use marquee_model::Rgb;

pub const SCAN_GROUP: [u8; 4] = [239, 255, 255, 250];
pub const SCAN_PORT: u16 = 4001;
pub const REPLY_PORT: u16 = 4002;
pub const CONTROL_PORT: u16 = 4003;
pub const PTREAL_MAX_PER_PACKET: usize = 12;
pub const PTREAL_MIN_SPACING_MS: u32 = 150;

fn b64(b: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(b)
}

pub fn scan() -> Value {
    json!({"msg": {"cmd": "scan", "data": {"account_topic": "reserve"}}})
}

pub fn turn(on: bool) -> Value {
    json!({"msg": {"cmd": "turn", "data": {"value": on as u8}}})
}

pub fn brightness(pct: u8) -> Value {
    json!({"msg": {"cmd": "brightness", "data": {"value": pct.clamp(1, 100)}}})
}

pub fn colorwc(c: Rgb) -> Value {
    json!({"msg": {"cmd": "colorwc", "data": {"color": {"r": c.r, "g": c.g, "b": c.b}, "colorTemInKelvin": 0}}})
}

pub fn dev_status() -> Value {
    json!({"msg": {"cmd": "devStatus", "data": {}}})
}

fn xor(b: &[u8]) -> u8 {
    b.iter().fold(0, |a, x| a ^ x)
}

/// Razer (DreamView) enable / disable.
pub fn razer_enable(on: bool) -> Value {
    let mut f = vec![0xBB, 0x00, 0x01, 0xB1, on as u8];
    f.push(xor(&f));
    json!({"msg": {"cmd": "razer", "data": {"pt": b64(&f)}}})
}

/// Razer colour frame: `BB 00 len B0 gradient n (r g b)×n xor`.
pub fn razer_frame(cells: &[Rgb], gradient: bool) -> Value {
    let n = cells.len().min(255);
    let mut f = vec![0xBB, 0x00, (3 * n + 2) as u8, 0xB0, gradient as u8, n as u8];
    for c in &cells[..n] {
        f.extend_from_slice(&[c.r, c.g, c.b]);
    }
    f.push(xor(&f));
    json!({"msg": {"cmd": "razer", "data": {"pt": b64(&f)}}})
}

/// 20-byte BLE frame: 19 bytes + XOR checksum.
pub fn ble_frame(payload: &[u8]) -> [u8; 20] {
    let mut f = [0u8; 20];
    let n = payload.len().min(19);
    f[..n].copy_from_slice(&payload[..n]);
    f[19] = xor(&f[..19]);
    f
}

/// Segment colour BLE command: `33 05 15 01 r g b 00×5 mask_lo mask_hi …`.
pub fn segment_color(c: Rgb, mask: u16) -> [u8; 20] {
    ble_frame(&[
        0x33,
        0x05,
        0x15,
        0x01,
        c.r,
        c.g,
        c.b,
        0,
        0,
        0,
        0,
        0,
        mask as u8,
        (mask >> 8) as u8,
    ])
}

/// Pack per-segment colours into ptReal packets. Segments sharing a colour
/// share one BLE frame (bitmask), and packets carry at most 12 frames.
pub fn ptreal_segments(cells: &[Rgb]) -> Vec<Value> {
    let mut groups: Vec<(Rgb, u16)> = Vec::new();
    for (i, c) in cells.iter().enumerate().take(16) {
        match groups.iter_mut().find(|g| g.0 == *c) {
            Some(g) => g.1 |= 1 << i,
            None => groups.push((*c, 1 << i)),
        }
    }
    let frames: Vec<String> = groups
        .iter()
        .map(|(c, m)| b64(&segment_color(*c, *m)))
        .collect();
    frames
        .chunks(PTREAL_MAX_PER_PACKET)
        .map(|ch| json!({"msg": {"cmd": "ptReal", "data": {"command": ch}}}))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(v: &Value) -> Vec<u8> {
        base64::engine::general_purpose::STANDARD
            .decode(v["msg"]["data"]["pt"].as_str().unwrap())
            .unwrap()
    }

    #[test]
    fn razer_layout() {
        let f = decode(&razer_frame(
            &[
                Rgb::new(1, 2, 3),
                Rgb::new(4, 5, 6),
                Rgb::new(7, 8, 9),
                Rgb::new(10, 11, 12),
            ],
            true,
        ));
        assert_eq!(&f[..6], &[0xBB, 0x00, 0x0E, 0xB0, 0x01, 0x04]);
        assert_eq!(f.len(), 6 + 12 + 1);
        assert_eq!(xor(&f), 0, "checksum makes total XOR zero");
        assert_eq!(
            decode(&razer_enable(true)),
            vec![0xBB, 0x00, 0x01, 0xB1, 0x01, 0x0A]
        );
    }

    #[test]
    fn ptreal_groups_and_limits() {
        let mut cells = vec![Rgb::new(255, 0, 0); 4];
        cells.extend(vec![Rgb::new(0, 0, 255); 4]);
        let p = ptreal_segments(&cells);
        assert_eq!(p.len(), 1);
        let cmds = p[0]["msg"]["data"]["command"].as_array().unwrap();
        assert_eq!(cmds.len(), 2);
        let f = base64::engine::general_purpose::STANDARD
            .decode(cmds[0].as_str().unwrap())
            .unwrap();
        assert_eq!(f.len(), 20);
        assert_eq!((f[12], f[13]), (0x0F, 0x00));
        // 15 distinct colours → 2 packets.
        let many: Vec<Rgb> = (0..15).map(|i| Rgb::new(i * 10, 0, 0)).collect();
        let p = ptreal_segments(&many);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0]["msg"]["data"]["command"].as_array().unwrap().len(), 12);
    }
}
