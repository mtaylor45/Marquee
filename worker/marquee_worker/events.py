"""Energy curve and onset events (per stem when stems exist)."""

from __future__ import annotations

import numpy as np

from .rhythm import HOP


def energy_curve(x: np.ndarray, sr: int, step_ms: int = 50) -> list[dict]:
    hop = max(1, int(sr * step_ms / 1000))
    n = len(x) // hop
    if n == 0:
        return []
    rms = np.sqrt(np.mean(np.square(x[: n * hop].reshape(n, hop)), axis=1))
    rms = rms / (np.percentile(rms, 98) + 1e-9)
    return [{"t": int(i * step_ms), "e": round(float(min(v, 1.0)), 4)} for i, v in enumerate(rms)]


def peak_pick(env: np.ndarray, fps: float, threshold: float = 0.3, min_gap_ms: int = 60, center_ms: float = 0.0) -> list[int]:
    """Local maxima above an adaptive threshold → times in ms."""
    if len(env) < 3:
        return []
    mean = np.convolve(env, np.ones(9) / 9, mode="same")
    gap = max(1, int(min_gap_ms * fps / 1000))
    out, last = [], -gap
    for i in range(1, len(env) - 1):
        if env[i] >= env[i - 1] and env[i] > env[i + 1] and env[i] > threshold and env[i] > mean[i] * 1.3:
            if i - last >= gap:
                out.append(int(round(i * 1000 / fps + center_ms)))
                last = i
    return out


def onsets(env: np.ndarray, sr: int) -> list[int]:
    from .rhythm import N_FFT

    return peak_pick(env, sr / HOP, center_ms=(N_FFT - HOP / 2) * 1000 / sr)
