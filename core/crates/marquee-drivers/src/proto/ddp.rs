//! DDP (Distributed Display Protocol), UDP 4048.
//!
//! 10-byte header: flags (0x40 = v1, 0x01 = push), sequence (low nibble),
//! data type (0x01 = RGB, 8 bit), destination id (0x01 = default output),
//! 32-bit BE byte offset, 16-bit BE length.

pub const PORT: u16 = 4048;
pub const MAX_DATA: usize = 1440;

/// Split `rgb` into DDP packets; the last carries the PUSH flag.
pub fn packets(rgb: &[u8], seq: u8) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let chunks: Vec<&[u8]> = if rgb.is_empty() {
        vec![&[][..]]
    } else {
        rgb.chunks(MAX_DATA).collect()
    };
    let n = chunks.len();
    for (i, c) in chunks.into_iter().enumerate() {
        let mut p = Vec::with_capacity(10 + c.len());
        let flags = 0x40 | if i == n - 1 { 0x01 } else { 0x00 };
        p.push(flags);
        p.push(seq & 0x0f);
        p.push(0x01);
        p.push(0x01);
        p.extend_from_slice(&((i * MAX_DATA) as u32).to_be_bytes());
        p.extend_from_slice(&(c.len() as u16).to_be_bytes());
        p.extend_from_slice(c);
        out.push(p);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn splits_and_pushes() {
        let data = vec![7u8; 3000];
        let p = super::packets(&data, 0x13);
        assert_eq!(p.len(), 3);
        assert_eq!(p[0][0], 0x40);
        assert_eq!(p[2][0], 0x41);
        assert_eq!(p[0][1], 0x03);
        assert_eq!(u32::from_be_bytes(p[1][4..8].try_into().unwrap()), 1440);
        assert_eq!(u16::from_be_bytes([p[2][8], p[2][9]]), 120);
    }
}
