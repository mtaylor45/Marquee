"""Synthetic test audio: kick on every beat, hi-hat offbeats, quiet then loud."""

import wave

import numpy as np

SR = 22050


def song(bpm=120.0, bars=40, loud_from_bar=20, sr=SR):
    beat = 60.0 / bpm
    n = int(bars * 4 * beat * sr)
    x = np.zeros(n, dtype=np.float32)
    t = np.arange(int(0.12 * sr)) / sr
    kick = np.sin(2 * np.pi * 60 * t) * np.exp(-t * 30)
    hat = np.random.default_rng(1).standard_normal(int(0.03 * sr)) * np.exp(-np.arange(int(0.03 * sr)) / sr * 120)
    for b in range(bars * 4):
        bar = b // 4
        loud = bar >= loud_from_bar
        g = 0.9 if loud else 0.35
        i = int(b * beat * sr)
        k = kick * (1.4 if b % 4 == 0 else 1.0)
        x[i:i + len(k)] += (g * k)[: n - i]
        j = int((b + 0.5) * beat * sr)
        if loud and j + len(hat) < n:
            x[j:j + len(hat)] += 0.12 * hat
    # A sustained pad gets louder in the second half (energy contrast).
    tt = np.arange(n) / sr
    pad = 0.05 * np.sin(2 * np.pi * 220 * tt) * np.where(np.arange(n) >= loud_from_bar * 4 * beat * sr, 4.0, 1.0)
    x += pad.astype(np.float32)
    return np.clip(x, -1, 1)


def write_wav(path, x, sr=SR):
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(sr)
        w.writeframes((x * 32767).astype("<i2").tobytes())
