//! HueStream v2 (Hue Entertainment API) message builder.
//!
//! `"HueStream"`, version 2.0, sequence, 2 reserved, colour space
//! (0 = RGB, 1 = xy+bri), 1 reserved, 36-char entertainment configuration
//! id, then per channel: id (u8) + 3 × u16 BE. Max 20 channels.
//! Carried over DTLS 1.2 PSK (TLS_PSK_WITH_AES_128_GCM_SHA256) to UDP 2100.

use marquee_model::Rgb;

pub const PORT: u16 = 2100;
pub const MAX_CHANNELS: usize = 20;

pub fn message(config_id: &str, seq: u8, channels: &[(u8, Rgb)]) -> Vec<u8> {
    let mut p = Vec::with_capacity(52 + 7 * channels.len());
    p.extend_from_slice(b"HueStream");
    p.extend_from_slice(&[0x02, 0x00, seq, 0x00, 0x00, 0x00, 0x00]);
    let mut id = [b'0'; 36];
    let b = config_id.as_bytes();
    id[..b.len().min(36)].copy_from_slice(&b[..b.len().min(36)]);
    p.extend_from_slice(&id);
    for (ch, c) in channels.iter().take(MAX_CHANNELS) {
        p.push(*ch);
        for v in [c.r, c.g, c.b] {
            // 8 → 16 bit
            p.extend_from_slice(&((v as u16) * 257).to_be_bytes());
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout() {
        let id = "1a8d99cc-967b-44f2-9202-43f976c0fa6b";
        let m = message(id, 7, &[(0, Rgb::new(255, 0, 0)), (1, Rgb::new(0, 0, 1))]);
        assert_eq!(&m[..9], b"HueStream");
        assert_eq!(m[9], 2);
        assert_eq!(m[11], 7);
        assert_eq!(m[14], 0);
        assert_eq!(&m[16..52], id.as_bytes());
        assert_eq!(m.len(), 52 + 14);
        assert_eq!(&m[52..59], &[0, 0xff, 0xff, 0, 0, 0, 0]);
        assert_eq!(&m[63..66], &[0, 1, 1]);
        let many: Vec<(u8, Rgb)> = (0..30).map(|i| (i, Rgb::BLACK)).collect();
        assert_eq!(message(id, 0, &many).len(), 52 + 7 * 20);
    }
}
