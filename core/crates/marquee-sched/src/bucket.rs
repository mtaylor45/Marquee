/// Classic token bucket on a millisecond timebase.
#[derive(Debug, Clone)]
pub struct TokenBucket {
    rate_per_ms: f64,
    burst: f64,
    tokens: f64,
    last_ms: f64,
}

impl TokenBucket {
    pub fn new(rate_hz: f64, burst: f64) -> Self {
        let burst = burst.max(1.0);
        Self {
            rate_per_ms: rate_hz.max(0.0) / 1000.0,
            burst,
            tokens: burst,
            last_ms: f64::NAN,
        }
    }

    fn refill(&mut self, now_ms: f64) {
        if self.last_ms.is_nan() {
            self.last_ms = now_ms;
            return;
        }
        let dt = (now_ms - self.last_ms).max(0.0);
        self.tokens = (self.tokens + dt * self.rate_per_ms).min(self.burst);
        self.last_ms = now_ms;
    }

    /// Whether a token is available at `now_ms` (without taking it).
    pub fn ready(&mut self, now_ms: f64) -> bool {
        self.refill(now_ms);
        self.tokens >= 1.0
    }

    pub fn take(&mut self, now_ms: f64) -> bool {
        self.refill(now_ms);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }

    /// Milliseconds until a token will be available.
    pub fn wait_ms(&mut self, now_ms: f64) -> f64 {
        self.refill(now_ms);
        if self.tokens >= 1.0 || self.rate_per_ms <= 0.0 {
            0.0
        } else {
            (1.0 - self.tokens) / self.rate_per_ms
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rate_is_enforced() {
        let mut b = TokenBucket::new(10.0, 1.0);
        let mut sent = 0;
        let mut t = 0.0;
        while t < 1000.0 {
            if b.take(t) {
                sent += 1;
            }
            t += 1.0;
        }
        assert!((10..=11).contains(&sent), "{sent}");
    }
}
