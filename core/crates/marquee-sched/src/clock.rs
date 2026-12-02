use std::time::{Duration, Instant};

/// Master timeline clock.
///
/// Timeline zero is the moment audio becomes *audible*:
/// `t_audio_play = t_send_audio + audio_sink_latency`.
#[derive(Debug, Clone)]
pub struct TimelineClock {
    origin: Instant,
    /// Instant corresponding to timeline 0 while playing.
    anchor: Option<Instant>,
    paused_at_ms: f64,
    /// Accumulated drift correction from external position reports (MA).
    correction_ms: f64,
}

impl Default for TimelineClock {
    fn default() -> Self {
        Self::new()
    }
}

impl TimelineClock {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
            anchor: None,
            paused_at_ms: 0.0,
            correction_ms: 0.0,
        }
    }

    /// Start playing: audio was (or will be) sent at `audio_sent`, and the
    /// sink needs `sink_latency` before it is heard.
    pub fn start(&mut self, audio_sent: Instant, sink_latency: Duration, from_ms: f64) {
        let play = audio_sent + sink_latency;
        self.anchor = Some(play - Duration::from_secs_f64(from_ms.max(0.0) / 1000.0));
        self.correction_ms = 0.0;
    }

    pub fn pause(&mut self) {
        self.paused_at_ms = self.position_ms();
        self.anchor = None;
    }

    pub fn is_playing(&self) -> bool {
        self.anchor.is_some()
    }

    pub fn seek(&mut self, to_ms: f64) {
        if self.anchor.is_some() {
            self.anchor = Some(Instant::now() - Duration::from_secs_f64(to_ms.max(0.0) / 1000.0));
        } else {
            self.paused_at_ms = to_ms;
        }
        self.correction_ms = 0.0;
    }

    /// Current timeline position in ms (may be negative before audio starts).
    pub fn position_ms(&self) -> f64 {
        match self.anchor {
            Some(a) => {
                let now = Instant::now();
                let ms = if now >= a {
                    (now - a).as_secs_f64() * 1000.0
                } else {
                    -((a - now).as_secs_f64() * 1000.0)
                };
                ms + self.correction_ms
            }
            None => self.paused_at_ms,
        }
    }

    /// Instant at which timeline time `t_ms` occurs.
    pub fn instant_of(&self, t_ms: f64) -> Option<Instant> {
        let a = self.anchor?;
        let t = t_ms - self.correction_ms;
        Some(if t >= 0.0 {
            a + Duration::from_secs_f64(t / 1000.0)
        } else {
            a - Duration::from_secs_f64(-t / 1000.0)
        })
    }

    /// Feed an external position report (e.g. MA `elapsed_time`). Small
    /// errors are slewed; errors above `seek_threshold_ms` are treated as a
    /// seek. Returns the measured error.
    pub fn report_position(&mut self, reported_ms: f64, seek_threshold_ms: f64) -> f64 {
        let err = reported_ms - self.position_ms();
        if err.abs() > seek_threshold_ms {
            self.seek(reported_ms);
        } else {
            self.correction_ms += err * 0.2;
        }
        err
    }

    /// Milliseconds since this clock was created (monotonic), for logging.
    pub fn mono_ms(&self) -> f64 {
        self.origin.elapsed().as_secs_f64() * 1000.0
    }
}
