use serde::{Deserialize, Serialize};

/// Native transition support (LIFX duration, Hue transitiontime, Zigbee transition …).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NativeTransition {
    pub supported: bool,
    pub min_ms: u32,
    pub max_ms: u32,
}

impl Default for NativeTransition {
    fn default() -> Self {
        Self { supported: false, min_ms: 0, max_ms: 0 }
    }
}

/// Per-device (and per-bridge) timing profile. Every number here is a
/// starting point that the calibration wizard overwrites with measurements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimingProfile {
    /// Network + driver latency from "send" to the packet arriving.
    pub transport_latency_ms: f32,
    /// Time from packet arrival to visible light change.
    pub device_response_ms: f32,
    pub jitter_ms_p95: f32,
    /// Maximum sustainable update rate for this device.
    pub max_rate_hz: f32,
    /// Maximum commands in flight (Zigbee meshes like ~2).
    pub max_inflight: u32,
    /// Latest-wins coalescing: a stale frame is replaced, never queued behind.
    pub coalesce: bool,
    #[serde(default)]
    pub native_transition: NativeTransition,
    /// Shared budget key (Hue bridge, Zigbee coordinator …).
    #[serde(default)]
    pub bridge_id: Option<String>,
    /// Unix seconds of last calibration; `None` means "estimate".
    #[serde(default)]
    pub measured_at: Option<u64>,
}

impl TimingProfile {
    /// Total send→visible latency the scheduler compensates for.
    pub fn total_latency_ms(&self) -> f32 {
        self.transport_latency_ms + self.device_response_ms
    }

    /// Minimum spacing between commands implied by `max_rate_hz`.
    pub fn min_interval_ms(&self) -> f32 {
        if self.max_rate_hz <= 0.0 {
            f32::INFINITY
        } else {
            1000.0 / self.max_rate_hz
        }
    }

    pub fn estimate(rate_hz: f32, latency_ms: f32) -> Self {
        Self {
            transport_latency_ms: latency_ms,
            device_response_ms: 0.0,
            jitter_ms_p95: latency_ms * 0.25,
            max_rate_hz: rate_hz,
            max_inflight: 1,
            coalesce: true,
            native_transition: NativeTransition::default(),
            bridge_id: None,
            measured_at: None,
        }
    }

    pub fn with_transition(mut self, min_ms: u32, max_ms: u32) -> Self {
        self.native_transition = NativeTransition { supported: true, min_ms, max_ms };
        self
    }

    pub fn with_bridge(mut self, bridge: impl Into<String>) -> Self {
        self.bridge_id = Some(bridge.into());
        self
    }
}

impl Default for TimingProfile {
    fn default() -> Self {
        Self::estimate(10.0, 50.0)
    }
}
