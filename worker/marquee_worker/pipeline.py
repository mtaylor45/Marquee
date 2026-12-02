"""Run the analysis pipeline for one audio file, caching by content hash."""

from __future__ import annotations

import json
from pathlib import Path

import numpy as np

from . import events, ingest, optional, rhythm, structure


def chroma_mean(mag: np.ndarray, sr: int) -> list[float]:
    freqs = np.fft.rfftfreq(rhythm.N_FFT, 1 / sr)
    valid = (freqs > 55) & (freqs < 2000)
    pcs = (np.round(12 * np.log2(freqs[valid] / 440.0)) + 9) % 12
    energy = mag[:, valid].mean(axis=0)
    return [float(energy[pcs == i].sum()) for i in range(12)]


def analyze(audio: str | Path, analysis_root: str | Path, *, stems: bool = True, lyrics: bool = True, force: bool = False) -> dict:
    audio = Path(audio)
    h = ingest.audio_hash(audio)
    out_dir = Path(analysis_root) / h
    out_file = out_dir / "analysis.json"
    if out_file.exists() and not force:
        return json.loads(out_file.read_text())
    out_dir.mkdir(parents=True, exist_ok=True)

    x, sr = ingest.load(audio)
    duration_ms = int(len(x) * 1000 / sr)
    r = rhythm.analyze(x, sr)
    mag = r.pop("mag")
    env = r.pop("onset_env")
    result: dict = {
        "hash": h,
        "audio": audio.name,
        "duration_ms": duration_ms,
        "loudness_db": round(ingest.loudness_db(x), 2),
        "tempo_bpm": r["tempo_bpm"],
        "beats_ms": r["beats_ms"],
        "bars_ms": r["bars_ms"],
        "energy": events.energy_curve(x, sr),
        "onsets": {"mix": events.onsets(env, sr)},
        "sections": structure.sections(mag, r["fps"], r["bars_ms"], duration_ms),
        "key": optional.key_of(chroma_mean(mag, sr)),
        "stages": ["ingest", "rhythm", "events", "structure", "key"],
    }
    if stems:
        sep = optional.separate(audio, out_dir)
        if sep:
            for name, p in sep.items():
                sx, ssr = ingest.load(p)
                result["onsets"][name] = events.onsets(rhythm.onset_envelope(rhythm.stft_mag(sx)), ssr)
            result["stages"].append("separation")
    if lyrics:
        w = optional.words(audio)
        if w is not None:
            result["words"] = w
            result["stages"].append("words")
    out_file.write_text(json.dumps(result))
    return result


def timing_tracks(a: dict) -> list[dict]:
    """Analysis → .mqseq timing tracks."""
    tracks = [
        {"name": "Beats", "kind": "beats", "marks": [{"start_ms": t, "label": str(i % 4 + 1)} for i, t in enumerate(a["beats_ms"])]},
        {"name": "Bars", "kind": "bars", "marks": [{"start_ms": t, "label": str(i + 1)} for i, t in enumerate(a["bars_ms"])]},
        {"name": "Sections", "kind": "sections", "marks": [{"start_ms": s["start_ms"], "end_ms": s["end_ms"], "label": s["label"]} for s in a["sections"]]},
    ]
    for stem, ts in sorted(a.get("onsets", {}).items()):
        tracks.append({"name": f"Onsets ({stem})", "kind": f"onsets:{stem}", "marks": [{"start_ms": t, "label": ""} for t in ts]})
    if a.get("words"):
        tracks.append({"name": "Lyrics", "kind": "words", "marks": [{"start_ms": w["start_ms"], "end_ms": w["end_ms"], "label": w["label"]} for w in a["words"]]})
    return tracks
