"""Follow mode: map what Music Assistant is playing to a pre-analysed local
file (e.g. the Plex library) by ISRC, else normalised title + duration."""

from __future__ import annotations

import json
import re
from pathlib import Path

AUDIO_EXT = {".mp3", ".flac", ".m4a", ".ogg", ".wav", ".opus"}


def norm(s: str) -> str:
    s = s.lower()
    s = re.sub(r"\(.*?\)|\[.*?\]", "", s)
    s = re.sub(r"\b(remaster(ed)?|live|feat\.?|ft\.?)\b.*", "", s)
    return re.sub(r"[^a-z0-9]+", "", s)


def tags(path: Path) -> dict:
    try:
        import mutagen  # type: ignore

        f = mutagen.File(path, easy=True)
        if f is None:
            raise ValueError
        g = lambda k: (f.get(k) or [""])[0]  # noqa: E731
        return {"title": g("title") or path.stem, "artist": g("artist"), "isrc": g("isrc"), "duration_s": float(f.info.length)}
    except Exception:  # noqa: BLE001 - tags are best-effort
        return {"title": path.stem, "artist": "", "isrc": "", "duration_s": None}


def build_index(root: str | Path, out: str | Path) -> int:
    entries = []
    for p in sorted(Path(root).rglob("*")):
        if p.suffix.lower() in AUDIO_EXT:
            t = tags(p)
            entries.append({"path": str(p), **t, "key": norm(t["title"])})
    Path(out).write_text(json.dumps(entries))
    return len(entries)


def match(index: list[dict], *, title: str = "", duration_s: float | None = None, isrc: str = "", tolerance_s: float = 3.0) -> dict | None:
    if isrc:
        for e in index:
            if e.get("isrc") and e["isrc"].upper() == isrc.upper():
                return e
    key = norm(title)
    cands = [e for e in index if e["key"] == key]
    if duration_s is not None:
        cands = [e for e in cands if e.get("duration_s") is None or abs(e["duration_s"] - duration_s) <= tolerance_s]
    return cands[0] if cands else None
