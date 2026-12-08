"""CLI and queue watcher.

  marquee-worker analyze song.mp3 --project ./project
  marquee-worker generate song.mp3 --project ./project --name "Carol" [--strobe]
  marquee-worker watch --project ./project      # processes analysis/queue/*.json
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
from pathlib import Path

from . import autoseq, pipeline, validate


def _load(p: Path, default):
    return json.loads(p.read_text()) if p.exists() else default


def library_path(project: Path, audio: Path) -> str:
    """The song's path relative to the project's music library (what show
    mode needs), or just its file name if it lives elsewhere."""
    try:
        return audio.resolve().relative_to((project / "audio").resolve()).as_posix()
    except ValueError:
        return audio.name


def generate(project: Path, audio: Path, name: str, *, strobe: bool = False, palette: list[str] | None = None,
             stems: bool = True, lyrics: bool = True, style: dict | None = None, scene: dict | None = None) -> dict:
    analysis = pipeline.analyze(audio, project / "analysis", stems=stems, lyrics=lyrics)
    layout = _load(project / "layout.json", {"fixtures": [], "groups": []})
    devices = _load(project / "devices.json", [])
    seq_path = project / "sequences" / f"{name}.mqseq"
    existing = _load(seq_path, None)
    seq = autoseq.build_sequence(name, analysis, layout, devices, existing, palette=palette, strobe_allowed=strobe,
                                 style=style, scene=scene)
    seq["audio"] = library_path(project, audio)
    seq["audio_hash"] = analysis.get("hash")
    targets = {f["id"] for f in layout.get("fixtures", [])} | {g["id"] for g in layout.get("groups", [])}
    problems = validate.validate(seq, strobe_allowed=strobe, known_targets=targets or None)
    if problems:
        raise SystemExit("validation failed:\n  " + "\n  ".join(problems))
    seq_path.parent.mkdir(parents=True, exist_ok=True)
    tmp = seq_path.with_suffix(".tmp~")
    tmp.write_text(json.dumps(seq, indent=2))
    tmp.replace(seq_path)
    return seq


def heartbeat(q: Path, job: str | None = None) -> None:
    """Tell the server the worker is alive (and what it is working on)."""
    try:
        (q / "worker.alive").write_text(json.dumps({"at": time.time(), "pid": os.getpid(), "job": job}))
    except OSError:
        pass


def watch(project: Path, interval: float = 2.0) -> None:
    q = project / "analysis" / "queue"
    q.mkdir(parents=True, exist_ok=True)
    print(f"watching {q}", file=sys.stderr)
    while True:
        process_queue(project)
        time.sleep(interval)


def process_queue(project: Path) -> None:
    """One pass over the queue: run every waiting job, oldest first."""
    q = project / "analysis" / "queue"
    q.mkdir(parents=True, exist_ok=True)
    heartbeat(q)
    for job in sorted(q.glob("*.json")):
        try:
            spec = json.loads(job.read_text())
        except (OSError, ValueError):
            continue  # cancelled (removed) or still being written
        status = job.with_suffix(".status")
        info = {"sequence": spec.get("sequence"), "started_at": time.time()}
        try:
            heartbeat(q, job.stem)
            status.write_text(json.dumps({"state": "running"} | info))
            audio = Path(spec["audio"])
            if not audio.is_absolute():
                audio = project / "audio" / audio
            generate(project, audio, spec["sequence"], strobe=bool(spec.get("strobe_allowed")), palette=spec.get("palette"),
                     style=spec.get("style"), scene=spec.get("scene"))
            status.write_text(json.dumps({"state": "done", "finished_at": time.time()} | info))
        except BaseException as e:  # noqa: BLE001 - report every failure
            status.write_text(json.dumps({"state": "error", "error": str(e), "finished_at": time.time()} | info))
        job.unlink(missing_ok=True)
        heartbeat(q)


def main(argv: list[str] | None = None) -> None:
    ap = argparse.ArgumentParser(prog="marquee-worker")
    sub = ap.add_subparsers(dest="cmd", required=True)
    a = sub.add_parser("analyze")
    a.add_argument("audio", type=Path)
    a.add_argument("--project", type=Path, default=Path("./project"))
    a.add_argument("--force", action="store_true")
    g = sub.add_parser("generate")
    g.add_argument("audio", type=Path)
    g.add_argument("--project", type=Path, default=Path("./project"))
    g.add_argument("--name", required=True)
    g.add_argument("--strobe", action="store_true", help="allow flashing effects (opt-in)")
    g.add_argument("--palette", nargs="*")
    g.add_argument("--no-stems", action="store_true")
    g.add_argument("--no-lyrics", action="store_true")
    w = sub.add_parser("watch")
    w.add_argument("--project", type=Path, default=Path("./project"))
    args = ap.parse_args(argv)
    if args.cmd == "analyze":
        r = pipeline.analyze(args.audio, args.project / "analysis", force=args.force)
        print(json.dumps({k: r[k] for k in ("hash", "duration_ms", "tempo_bpm", "key", "stages")} | {"sections": [s["label"] for s in r["sections"]]}))
    elif args.cmd == "generate":
        seq = generate(args.project, args.audio, args.name, strobe=args.strobe, palette=args.palette, stems=not args.no_stems, lyrics=not args.no_lyrics)
        print(f"{args.name}: {sum(len(l['effects']) for l in seq['layers'])} effects in {len(seq['layers'])} layers")
    else:
        watch(args.project)


if __name__ == "__main__":
    main()
