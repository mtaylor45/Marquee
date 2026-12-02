//! E1.31 (sACN) data packets, UDP 5568, multicast 239.255.{hi}.{lo}.

pub const PORT: u16 = 5568;

pub fn multicast_addr(universe: u16) -> [u8; 4] {
    [239, 255, (universe >> 8) as u8, universe as u8]
}

/// Build one E1.31 data packet for `universe` with up to 512 slots.
pub fn packet(
    cid: &[u8; 16],
    source: &str,
    universe: u16,
    seq: u8,
    priority: u8,
    slots: &[u8],
) -> Vec<u8> {
    let n = slots.len().min(512);
    let total = 126 + n;
    let mut p = Vec::with_capacity(total);
    // Root layer
    p.extend_from_slice(&0x0010u16.to_be_bytes());
    p.extend_from_slice(&0x0000u16.to_be_bytes());
    p.extend_from_slice(b"ASC-E1.17\0\0\0");
    p.extend_from_slice(&(0x7000 | (total - 16) as u16).to_be_bytes());
    p.extend_from_slice(&0x0000_0004u32.to_be_bytes());
    p.extend_from_slice(cid);
    // Framing layer
    p.extend_from_slice(&(0x7000 | (total - 38) as u16).to_be_bytes());
    p.extend_from_slice(&0x0000_0002u32.to_be_bytes());
    let mut name = [0u8; 64];
    let sb = source.as_bytes();
    name[..sb.len().min(63)].copy_from_slice(&sb[..sb.len().min(63)]);
    p.extend_from_slice(&name);
    p.push(priority);
    p.extend_from_slice(&0u16.to_be_bytes()); // sync address
    p.push(seq);
    p.push(0); // options
    p.extend_from_slice(&universe.to_be_bytes());
    // DMP layer
    p.extend_from_slice(&(0x7000 | (total - 115) as u16).to_be_bytes());
    p.push(0x02);
    p.push(0xa1);
    p.extend_from_slice(&0u16.to_be_bytes());
    p.extend_from_slice(&1u16.to_be_bytes());
    p.extend_from_slice(&((n + 1) as u16).to_be_bytes());
    p.push(0); // start code
    p.extend_from_slice(&slots[..n]);
    p
}

#[cfg(test)]
mod tests {
    #[test]
    fn layout() {
        let p = super::packet(&[1; 16], "Marquee", 7, 9, 100, &[255; 512]);
        assert_eq!(p.len(), 638);
        assert_eq!(&p[4..16], b"ASC-E1.17\0\0\0");
        assert_eq!(u16::from_be_bytes([p[113], p[114]]), 7);
        assert_eq!(p[111], 9);
        assert_eq!(u16::from_be_bytes([p[123], p[124]]), 513);
        assert_eq!(super::multicast_addr(258), [239, 255, 1, 2]);
    }
}
