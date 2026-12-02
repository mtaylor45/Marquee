use serde::{Deserialize, Serialize};

/// Capability tier. Drives automatic degradation of effects.
///
/// * `T0` raw channel stream (sACN, DDP, WLED realtime) — pixels at 40+ fps
/// * `T1` real-time colour stream at >= 20 Hz (Hue Entertainment, Govee razer, LIFX multizone)
/// * `T2` paced colour frames at 5–20 Hz (LIFX bulb, Govee ptReal/colorwc, Nanoleaf)
/// * `T3` keyframes with native transitions at <= 2 Hz (Hue REST, Zigbee, HA)
/// * `T4` scene / preset / level changes only (Caséta, LiteTunes)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Tier {
    T0,
    T1,
    T2,
    T3,
    T4,
}

impl Tier {
    /// Default nominal update rate for a tier, used when a device has no
    /// measured profile yet.
    pub fn default_rate_hz(self) -> f32 {
        match self {
            Tier::T0 => 40.0,
            Tier::T1 => 25.0,
            Tier::T2 => 10.0,
            Tier::T3 => 2.0,
            Tier::T4 => 0.5,
        }
    }

    /// Tier implied by a maximum sustainable update rate.
    pub fn from_rate(rate_hz: f32, raw_channels: bool) -> Tier {
        if raw_channels && rate_hz >= 20.0 {
            Tier::T0
        } else if rate_hz >= 20.0 {
            Tier::T1
        } else if rate_hz >= 5.0 {
            Tier::T2
        } else if rate_hz >= 1.0 {
            Tier::T3
        } else {
            Tier::T4
        }
    }

    pub fn is_streaming(self) -> bool {
        matches!(self, Tier::T0 | Tier::T1 | Tier::T2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordering_and_rates() {
        assert!(Tier::T0 < Tier::T4);
        assert_eq!(Tier::from_rate(50.0, true), Tier::T0);
        assert_eq!(Tier::from_rate(50.0, false), Tier::T1);
        assert_eq!(Tier::from_rate(10.0, false), Tier::T2);
        assert_eq!(Tier::from_rate(1.0, false), Tier::T3);
        assert_eq!(Tier::from_rate(0.5, false), Tier::T4);
    }
}
