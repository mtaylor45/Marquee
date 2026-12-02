"""Sections from bar-level features: novelty on a self-similarity matrix,
snapped to bars, labelled by relative energy (verse/chorus/bridge/buildup/drop,
plus intro/outro)."""

from __future__ import annotations

import numpy as np

MIN_SECTION_BARS = 4


def bar_features(mag: np.ndarray, fps: float, bars_ms: list[int], duration_ms: int) -> np.ndarray:
    """Per-bar log-band energies (12 bands) + total energy."""
    nb = mag.shape[1]
    edges = np.unique(np.geomspace(2, nb, 13).astype(int))
    bounds = list(bars_ms) + [duration_ms]
    feats = []
    for a, b in zip(bounds[:-1], bounds[1:]):
        fa, fb = int(a * fps / 1000), max(int(a * fps / 1000) + 1, int(b * fps / 1000))
        seg = mag[fa:fb]
        if len(seg) == 0:
            seg = mag[-1:]
        bands = [seg[:, lo:hi].mean() for lo, hi in zip(edges[:-1], edges[1:])]
        feats.append(np.log1p(np.array(bands + [seg.mean()])))
    return np.array(feats)


def novelty(feats: np.ndarray, k: int = 4) -> np.ndarray:
    if len(feats) < 2 * k + 1:
        return np.zeros(len(feats))
    f = feats - feats.mean(axis=0)
    f /= np.linalg.norm(f, axis=1, keepdims=True) + 1e-9
    ssm = f @ f.T
    kern = np.block([[np.ones((k, k)), -np.ones((k, k))], [-np.ones((k, k)), np.ones((k, k))]])
    out = np.zeros(len(feats))
    for i in range(k, len(feats) - k):
        out[i] = (ssm[i - k:i + k, i - k:i + k] * kern).sum()
    return np.maximum(out, 0)


def boundaries(nov: np.ndarray, n_bars: int) -> list[int]:
    """Bar indices where sections start (always includes 0)."""
    cands = [i for i in range(1, len(nov) - 1) if nov[i] >= nov[i - 1] and nov[i] > nov[i + 1] and nov[i] > 0]
    cands.sort(key=lambda i: -nov[i])
    chosen = [0]
    for c in cands:
        if all(abs(c - b) >= MIN_SECTION_BARS for b in chosen) and n_bars - c >= MIN_SECTION_BARS // 2:
            chosen.append(c)
    # Long stretches with no novelty peak: split every 16 bars, phrase-aligned.
    chosen.sort()
    filled = []
    for a, b in zip(chosen, chosen[1:] + [n_bars]):
        filled.append(a)
        x = a + 16
        while b - x >= MIN_SECTION_BARS:
            filled.append(x)
            x += 16
    return sorted(set(filled))


def label(bar_energy: np.ndarray, starts: list[int], n_bars: int) -> list[str]:
    ends = starts[1:] + [n_bars]
    e = np.array([bar_energy[a:b].mean() if b > a else 0.0 for a, b in zip(starts, ends)])
    if len(e) == 0:
        return []
    lo, hi = np.percentile(e, 33), np.percentile(e, 66)
    labels = []
    for i, v in enumerate(e):
        if v >= hi:
            lab = "chorus"
        elif v <= lo:
            lab = "bridge" if 0 < i < len(e) - 1 else "verse"
        else:
            lab = "verse"
        labels.append(lab)
    # Buildup: a section whose energy rises steadily into a chorus.
    for i in range(len(labels) - 1):
        a, b = starts[i], ends[i]
        if labels[i + 1] == "chorus" and labels[i] != "chorus" and b - a >= 2:
            seg = bar_energy[a:b]
            if np.polyfit(np.arange(len(seg)), seg, 1)[0] > 0.02:
                labels[i] = "buildup"
    # Drop: a chorus entered with a big energy jump.
    for i in range(1, len(labels)):
        if labels[i] == "chorus" and e[i] - e[i - 1] > 0.35 * (e.max() - e.min() + 1e-9) and labels[i - 1] == "buildup":
            labels[i] = "drop"
    if len(labels) > 2 and labels[0] != "chorus" and e[0] < np.median(e):
        labels[0] = "intro"
    if len(labels) > 2 and labels[-1] != "chorus" and e[-1] < np.median(e):
        labels[-1] = "outro"
    return labels


def sections(mag: np.ndarray, fps: float, bars_ms: list[int], duration_ms: int) -> list[dict]:
    if not bars_ms:
        return [{"start_ms": 0, "end_ms": duration_ms, "label": "verse", "energy": 0.5}]
    feats = bar_features(mag, fps, bars_ms, duration_ms)
    energy = feats[:, -1]
    energy = (energy - energy.min()) / (energy.max() - energy.min() + 1e-9)
    starts = boundaries(novelty(feats), len(bars_ms))
    labs = label(energy, starts, len(bars_ms))
    out = []
    for i, s in enumerate(starts):
        e_idx = starts[i + 1] if i + 1 < len(starts) else len(bars_ms)
        out.append({
            "start_ms": int(bars_ms[s]) if i else 0,
            "end_ms": int(bars_ms[e_idx]) if e_idx < len(bars_ms) else duration_ms,
            "label": labs[i],
            "energy": round(float(energy[s:e_idx].mean()), 3),
        })
    return out
