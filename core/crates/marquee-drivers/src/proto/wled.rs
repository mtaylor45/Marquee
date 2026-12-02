//! WLED realtime UDP (port 21324) and audio-sync v2 (239.0.0.1:11988).

pub const REALTIME_PORT: u16 = 21324;
pub const AUDIO_SYNC_GROUP: [u8; 4] = [239, 0, 0, 1];
pub const AUDIO_SYNC_PORT: u16 = 11988;
const DRGB: u8 = 2;
const DNRGB: u8 = 4;
const DRGB_MAX: usize = 490;
const DNRGB_MAX: usize = 489;

/// Realtime packets: DRGB when everything fits, else DNRGB chunks.
/// `timeout_s` = seconds WLED waits before returning to its own effects (255 = never).
pub fn realtime(rgb: &[u8], timeout_s: u8) -> Vec<Vec<u8>> {
    let leds = rgb.len() / 3;
    if leds <= DRGB_MAX {
        let mut p = vec![DRGB, timeout_s];
        p.extend_from_slice(&rgb[..leds * 3]);
        return vec![p];
    }
    rgb.chunks(DNRGB_MAX * 3)
        .enumerate()
        .map(|(i, c)| {
            let start = (i * DNRGB_MAX) as u16;
            let mut p = vec![DNRGB, timeout_s];
            p.extend_from_slice(&start.to_be_bytes());
            p.extend_from_slice(c);
            p
        })
        .collect()
}

/// Audio features for WLED's sound-reactive effects.
#[derive(Debug, Clone, Default)]
pub struct AudioFrame {
    pub sample_raw: f32,
    pub sample_smooth: f32,
    pub peak: bool,
    pub frame_counter: u8,
    pub fft: [u8; 16],
    pub zero_crossings: u16,
    pub fft_magnitude: f32,
    pub fft_major_peak_hz: f32,
}

/// 44-byte audio-sync v2 packet (header "00002").
pub fn audio_sync_v2(a: &AudioFrame) -> Vec<u8> {
    let mut p = Vec::with_capacity(44);
    p.extend_from_slice(b"00002\0");
    p.extend_from_slice(&[0, 0]); // pressure (unused)
    p.extend_from_slice(&a.sample_raw.to_le_bytes());
    p.extend_from_slice(&a.sample_smooth.to_le_bytes());
    p.push(a.peak as u8);
    p.push(a.frame_counter);
    p.extend_from_slice(&a.fft);
    p.extend_from_slice(&a.zero_crossings.to_le_bytes());
    p.extend_from_slice(&a.fft_magnitude.to_le_bytes());
    p.extend_from_slice(&a.fft_major_peak_hz.to_le_bytes());
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drgb_and_dnrgb() {
        let small = realtime(&[1, 2, 3, 4, 5, 6], 2);
        assert_eq!(small, vec![vec![2, 2, 1, 2, 3, 4, 5, 6]]);
        let big = realtime(&vec![9u8; 600 * 3], 255);
        assert_eq!(big.len(), 2);
        assert_eq!(big[0][0], 4);
        assert_eq!(u16::from_be_bytes([big[1][2], big[1][3]]), 489);
        assert_eq!(big[1].len(), 4 + (600 - 489) * 3);
    }
    #[test]
    fn audio_packet_size() {
        assert_eq!(audio_sync_v2(&AudioFrame::default()).len(), 44);
    }
}
