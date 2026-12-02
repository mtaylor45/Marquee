//! Global strobe safety policy, applied *after* degradation so no tier can
//! flash faster than the cap. Defaults inherited from govee-lan-bridge:
//! 4 Hz default cap, 8 Hz hard cap that configuration cannot exceed.

use marquee_model::Rgb;

use crate::degrade::DeviceProgram;

pub const STROBE_DEFAULT_CAP_HZ: f32 = 4.0;
pub const STROBE_HARD_CAP_HZ: f32 = 8.0;

/// A rise in mean luma larger than this counts as a flash.
const FLASH_DELTA: f32 = 0.35;

#[derive(Debug, Clone, Copy)]
pub struct StrobePolicy {
    cap_hz: f32,
    enabled: bool,
}

impl Default for StrobePolicy {
    fn default() -> Self {
        Self {
            cap_hz: STROBE_DEFAULT_CAP_HZ,
            enabled: true,
        }
    }
}

impl StrobePolicy {
    /// Any requested cap is clamped to the hard cap.
    pub fn with_cap(cap_hz: f32) -> Self {
        Self {
            cap_hz: cap_hz.clamp(0.1, STROBE_HARD_CAP_HZ),
            enabled: true,
        }
    }

    /// For tests and analysis only — never used for live output.
    pub fn disabled() -> Self {
        Self {
            cap_hz: STROBE_HARD_CAP_HZ,
            enabled: false,
        }
    }

    pub fn cap_hz(&self) -> f32 {
        self.cap_hz
    }

    fn luma(c: &[Rgb]) -> f32 {
        if c.is_empty() {
            0.0
        } else {
            c.iter().map(|x| x.luma()).sum::<f32>() / c.len() as f32
        }
    }

    /// Suppress flashes closer together than 1/cap: the offending event keeps
    /// the previous (darker) output instead of flashing.
    pub fn filter_events(&self, events: &mut [(u32, Vec<Rgb>)]) -> usize {
        if !self.enabled || events.len() < 2 {
            return 0;
        }
        let min_gap = (1000.0 / self.cap_hz) as u32;
        let mut last_flash: Option<u32> = None;
        let mut suppressed = 0;
        let mut prev = events[0].1.clone();
        for (t, cells) in events.iter_mut() {
            let rise = Self::luma(cells) - Self::luma(&prev);
            if rise > FLASH_DELTA {
                if let Some(lf) = last_flash {
                    if *t - lf < min_gap {
                        *cells = prev.clone();
                        suppressed += 1;
                        continue;
                    }
                }
                last_flash = Some(*t);
            }
            prev = cells.clone();
        }
        suppressed
    }

    pub fn apply(&self, program: DeviceProgram) -> DeviceProgram {
        if !self.enabled {
            return program;
        }
        match program {
            DeviceProgram::Frames { mut frames } => {
                self.filter_events(&mut frames);
                DeviceProgram::Frames { frames }
            }
            DeviceProgram::Keyframes { mut keyframes } => {
                let mut ev: Vec<(u32, Vec<Rgb>)> = keyframes
                    .iter()
                    .map(|k| (k.t_ms, k.cells.clone()))
                    .collect();
                self.filter_events(&mut ev);
                for (k, (_, c)) in keyframes.iter_mut().zip(ev) {
                    k.cells = c;
                }
                DeviceProgram::Keyframes { keyframes }
            }
            cues => cues,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_flash_rate() {
        // 10 Hz square wave over 2 s (flash every 100 ms).
        let mut ev: Vec<(u32, Vec<Rgb>)> = (0..40)
            .map(|i| {
                (
                    i * 50,
                    vec![if i % 2 == 0 { Rgb::WHITE } else { Rgb::BLACK }],
                )
            })
            .collect();
        StrobePolicy::default().filter_events(&mut ev);
        let flashes: Vec<u32> = ev
            .windows(2)
            .filter(|w| w[1].1[0].luma() - w[0].1[0].luma() > 0.35)
            .map(|w| w[1].0)
            .collect();
        for w in flashes.windows(2) {
            assert!(w[1] - w[0] >= 250, "{flashes:?}");
        }
        assert!(!flashes.is_empty());
    }

    #[test]
    fn hard_cap_cannot_be_exceeded() {
        assert_eq!(StrobePolicy::with_cap(30.0).cap_hz(), STROBE_HARD_CAP_HZ);
    }
}
