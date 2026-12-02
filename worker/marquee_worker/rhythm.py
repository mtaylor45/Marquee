"""Tempo, beats and bars with numpy only (librosa used when available).

Onset strength is log-magnitude spectral flux; tempo is the autocorrelation
peak under a log-normal prior centred on 120 BPM; beats come from dynamic
programming (Ellis 2007); downbeats pick the 4/4 phase with the most
low-frequency onset energy.
"""

from __future__ import annotations

import numpy as np

HOP = 512
N_FFT = 2048


def stft_mag(x: np.ndarray) -> np.ndarray:
    if len(x) < N_FFT:
        x = np.pad(x, (0, N_FFT - len(x)))
    n = 1 + (len(x) - N_FFT) // HOP
    idx = np.arange(N_FFT)[None, :] + HOP * np.arange(n)[:, None]
    frames = x[idx] * np.hanning(N_FFT)[None, :]
    return np.abs(np.fft.rfft(frames, axis=1))  # (frames, bins)


def onset_envelope(mag: np.ndarray, band: tuple[int, int] | None = None) -> np.ndarray:
    m = mag if band is None else mag[:, band[0]:band[1]]
    logm = np.log1p(100.0 * m)
    # Equal weight per octave, so broadband hats don't drown the kick.
    k = np.arange(m.shape[1]) + (band[0] if band else 0)
    w = 1.0 / np.maximum(k, 1)
    flux = (np.maximum(0.0, np.diff(logm, axis=0)) * w).sum(axis=1)
    flux = np.concatenate([[0.0], flux])
    flux -= np.convolve(flux, np.ones(16) / 16, mode="same")  # remove slow trend
    flux = np.maximum(flux, 0.0)
    return flux / (flux.max() + 1e-9)


def tempo(env: np.ndarray, sr: int, lo: float = 60, hi: float = 200) -> float:
    fps = sr / HOP
    env = env - env.mean()
    ac = np.correlate(env, env, mode="full")[len(env) - 1:]
    lags = np.arange(len(ac))
    with np.errstate(divide="ignore"):
        bpm = 60.0 * fps / np.maximum(lags, 1)
    valid = (bpm >= lo) & (bpm <= hi)
    prior = np.exp(-0.5 * (np.log2(np.maximum(bpm, 1e-6) / 120.0) / 0.9) ** 2)
    score = np.where(valid, ac * prior, -np.inf)
    lag = int(np.argmax(score))
    # Parabolic refinement.
    if 1 <= lag < len(ac) - 1:
        a, b, c = ac[lag - 1], ac[lag], ac[lag + 1]
        d = 0.5 * (a - c) / (a - 2 * b + c + 1e-12)
        lag = lag + float(np.clip(d, -0.5, 0.5))
    return 60.0 * fps / lag


def beat_track(env: np.ndarray, sr: int, bpm: float, tightness: float = 100.0) -> np.ndarray:
    """Beat frame indices via dynamic programming."""
    fps = sr / HOP
    period = 60.0 * fps / bpm
    n = len(env)
    score = env.astype(np.float64).copy()
    back = -np.ones(n, dtype=int)
    lo, hi = int(round(period / 2)), int(round(period * 2))
    for i in range(n):
        start, end = max(0, i - hi), i - lo
        if end <= start:
            continue
        prev = np.arange(start, end)
        penalty = -tightness * np.log((i - prev) / period) ** 2
        cand = score[prev] + penalty
        j = int(np.argmax(cand))
        if cand[j] > 0:
            score[i] += cand[j]
            back[i] = prev[j]
    # Start from the best-scoring frame in the last period.
    tail = max(0, n - int(period))
    i = tail + int(np.argmax(score[tail:]))
    beats = []
    while i >= 0:
        beats.append(i)
        i = back[i]
    return np.array(beats[::-1], dtype=int)


def downbeat_phase(beat_frames: np.ndarray, low_env: np.ndarray, meter: int = 4) -> int:
    vals = low_env[np.clip(beat_frames, 0, len(low_env) - 1)]
    sums = [vals[p::meter].mean() if len(vals[p::meter]) else 0 for p in range(meter)]
    return int(np.argmax(sums))


def analyze(x: np.ndarray, sr: int) -> dict:
    """Return tempo, beat/bar times (ms) and the onset envelope."""
    try:
        import librosa  # type: ignore

        t, beats = librosa.beat.beat_track(y=x, sr=sr, hop_length=HOP, units="frames")
        mag = stft_mag(x)
        bpm = float(np.atleast_1d(t)[0])
    except ImportError:
        mag = stft_mag(x)
        bpm = None
        beats = None
    env = onset_envelope(mag)
    if bpm is None:
        bpm = tempo(env, sr)
        beats = beat_track(env, sr, bpm)
    bins_per_hz = N_FFT / sr
    low = onset_envelope(mag, (0, max(2, int(200 * bins_per_hz))))
    phase = downbeat_phase(np.asarray(beats), low)
    # Flux at frame f reflects the newest HOP samples of its window.
    to_ms = lambda f: ((np.asarray(f) * HOP + N_FFT - HOP // 2) * 1000.0 / sr).round().astype(int)  # noqa: E731
    beat_ms = to_ms(beats)
    return {
        "tempo_bpm": round(float(bpm), 2),
        "beats_ms": beat_ms.tolist(),
        "bars_ms": beat_ms[phase::4].tolist(),
        "onset_env": env,
        "fps": sr / HOP,
        "mag": mag,
    }
