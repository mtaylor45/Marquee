// Microphone click detection for speaker (A/V) calibration. Unit-tested.

/**
 * Onset times (ms, in the caller's timebase) of sharp clicks in `samples`.
 * A click is the first sample whose magnitude exceeds `threshold` after at
 * least `quietMs` of quieter signal, so one click isn't counted twice.
 */
export function detectClicks(samples: Float32Array, sampleRate: number, startMs: number, threshold = 0.2, quietMs = 300): number[] {
  const out: number[] = [];
  const quiet = (quietMs / 1000) * sampleRate;
  let lastLoud = -Infinity;
  for (let i = 0; i < samples.length; i++) {
    if (Math.abs(samples[i]) > threshold) {
      if (i - lastLoud > quiet) out.push(startMs + (i / sampleRate) * 1000);
      lastLoud = i;
    }
  }
  return out;
}

/** Allowed error before the scheduled click (clock-sync slack), ms. */
export const EARLY_MS = 200;

/**
 * Delay of each heard click after the click that produced it (ms). Sound
 * can't arrive before it's scheduled, so each heard click belongs to the
 * latest scheduled click at or before it (allowing `EARLY_MS` of clock
 * error); delays up to `intervalMs − EARLY_MS` are measurable.
 */
export function clickDelays(heardMs: number[], firstClickMs: number, intervalMs: number, count: number): number[] {
  const out: number[] = [];
  for (const h of heardMs) {
    const k = Math.floor((h - firstClickMs + EARLY_MS) / intervalMs);
    if (k < 0 || k >= count) continue;
    out.push(h - (firstClickMs + k * intervalMs));
  }
  return out;
}

/** Adaptive threshold: well above the recording's noise floor. */
export function autoThreshold(samples: Float32Array): number {
  const mags = Array.from(samples, (x) => Math.abs(x)).sort((a, b) => a - b);
  const floor = mags[Math.floor(mags.length * 0.5)] ?? 0;
  const peak = mags[mags.length - 1] ?? 0;
  return Math.max(floor * 6, peak * 0.35, 0.02);
}
