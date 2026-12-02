"""Optional heavy stages; each returns None when its library is missing."""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

STEMS = ("drums", "bass", "guitar", "piano", "vocals", "other")


def separate(audio: Path, out_dir: Path) -> dict[str, Path] | None:
    """Demucs htdemucs_6s → {stem: wav path}; cached."""
    target = out_dir / "stems"
    if all((target / f"{s}.wav").exists() for s in STEMS):
        return {s: target / f"{s}.wav" for s in STEMS}
    try:
        import demucs  # type: ignore  # noqa: F401
    except ImportError:
        return None
    tmp = out_dir / "demucs"
    subprocess.run([sys.executable, "-m", "demucs", "-n", "htdemucs_6s", "-o", str(tmp), str(audio)], check=True)
    produced = next(tmp.glob("htdemucs_6s/*"))
    target.mkdir(parents=True, exist_ok=True)
    for s in STEMS:
        (produced / f"{s}.wav").replace(target / f"{s}.wav")
    return {s: target / f"{s}.wav" for s in STEMS}


def words(audio: Path, model: str = "medium.en") -> list[dict] | None:
    """faster-whisper word timestamps → [{start_ms, end_ms, label}]."""
    try:
        from faster_whisper import WhisperModel  # type: ignore
    except ImportError:
        return None
    m = WhisperModel(model, device="cpu", compute_type="int8")
    segs, _ = m.transcribe(str(audio), word_timestamps=True, vad_filter=True)
    out = []
    for s in segs:
        for w in s.words or []:
            out.append({"start_ms": int(w.start * 1000), "end_ms": int(w.end * 1000), "label": w.word.strip()})
    return out


def notes(audio: Path) -> list[dict] | None:
    """Basic Pitch note events → [{start_ms, end_ms, pitch}]."""
    try:
        from basic_pitch.inference import predict  # type: ignore
    except ImportError:
        return None
    _, _, events = predict(str(audio))
    return [{"start_ms": int(s * 1000), "end_ms": int(e * 1000), "pitch": int(p)} for s, e, p, *_ in events]


def key_of(mag_mean_chroma: list[float]) -> str:
    """Krumhansl key estimate from a 12-bin chroma vector."""
    major = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88]
    minor = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17]
    names = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"]
    import numpy as np

    c = np.asarray(mag_mean_chroma)
    best = (-2.0, "C major")
    for i in range(12):
        for prof, mode in ((major, "major"), (minor, "minor")):
            r = np.corrcoef(c, np.roll(prof, i))[0, 1]
            if r > best[0]:
                best = (r, f"{names[i]} {mode}")
    return best[1]
