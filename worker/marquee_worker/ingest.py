"""Audio ingest: content hash and decoding to mono float32."""

from __future__ import annotations

import hashlib
import shutil
import subprocess
import wave
from pathlib import Path

import numpy as np

TARGET_SR = 22050


def audio_hash(path: str | Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()[:16]


def _read_wav(path: Path) -> tuple[np.ndarray, int]:
    with wave.open(str(path), "rb") as w:
        sr, ch, width, n = w.getframerate(), w.getnchannels(), w.getsampwidth(), w.getnframes()
        raw = w.readframes(n)
    dtype = {1: np.uint8, 2: np.int16, 4: np.int32}[width]
    x = np.frombuffer(raw, dtype=dtype).astype(np.float32)
    if width == 1:
        x = (x - 128.0) / 128.0
    else:
        x /= float(np.iinfo(dtype).max)
    if ch > 1:
        x = x.reshape(-1, ch).mean(axis=1)
    return x, sr


def _resample(x: np.ndarray, sr: int, target: int) -> np.ndarray:
    if sr == target:
        return x
    n = int(round(len(x) * target / sr))
    return np.interp(np.linspace(0, len(x) - 1, n), np.arange(len(x)), x).astype(np.float32)


def load(path: str | Path, sr: int = TARGET_SR) -> tuple[np.ndarray, int]:
    """Decode any audio file to mono float32 at ``sr``.

    WAV is read with the stdlib; other formats use soundfile/librosa if
    installed, else ffmpeg (present in the worker image).
    """
    path = Path(path)
    if path.suffix.lower() == ".wav":
        x, s = _read_wav(path)
        return _resample(x, s, sr), sr
    try:
        import librosa  # type: ignore

        x, _ = librosa.load(str(path), sr=sr, mono=True)
        return x.astype(np.float32), sr
    except ImportError:
        pass
    if not shutil.which("ffmpeg"):
        raise RuntimeError(f"cannot decode {path.suffix}: install librosa or ffmpeg")
    out = subprocess.run(
        ["ffmpeg", "-v", "error", "-i", str(path), "-f", "f32le", "-ac", "1", "-ar", str(sr), "-"],
        check=True, capture_output=True).stdout
    return np.frombuffer(out, dtype=np.float32).copy(), sr


def loudness_db(x: np.ndarray) -> float:
    """Crude integrated loudness (RMS dBFS), for normalising energy curves."""
    rms = float(np.sqrt(np.mean(np.square(x)) + 1e-12))
    return 20 * np.log10(rms)
