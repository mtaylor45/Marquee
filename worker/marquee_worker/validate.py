"""Sequence validation: structure, timing, and strobe safety."""

from __future__ import annotations

STROBE_HARD_CAP_HZ = 8.0
FLASHING = {"strobe", "shimmer"}


def validate(seq: dict, *, strobe_allowed: bool = False, known_targets: set[str] | None = None) -> list[str]:
    problems = []
    if seq.get("version", 0) > 1:
        problems.append("unsupported version")
    fm = seq.get("frame_ms", 0)
    if not (1 <= fm <= 1000):
        problems.append(f"frame_ms {fm} out of range")
    dur = seq.get("duration_ms", 0)
    ids = set()
    for layer in seq.get("layers", []):
        for e in layer.get("effects", []):
            eid = e.get("id")
            if eid in ids:
                problems.append(f"duplicate effect id {eid}")
            ids.add(eid)
            if e["end_ms"] <= e["start_ms"]:
                problems.append(f"{eid}: end <= start")
            if e["start_ms"] > dur:
                problems.append(f"{eid}: starts after the sequence ends")
            if known_targets is not None and e["target"] not in known_targets:
                problems.append(f"{eid}: unknown target {e['target']}")
            if e["type"] in FLASHING:
                if not strobe_allowed and not e.get("locked"):
                    problems.append(f"{eid}: flashing effect without strobe opt-in")
                hz = (e.get("params") or {}).get("hz")
                if isinstance(hz, (int, float)) and hz > STROBE_HARD_CAP_HZ:
                    problems.append(f"{eid}: {hz} Hz exceeds the {STROBE_HARD_CAP_HZ} Hz hard cap")
    return problems
