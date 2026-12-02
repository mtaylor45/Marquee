#!/usr/bin/env bash
# End to end: demo project → synthetic song → worker auto-sequence →
# Rust validates/renders it → FSEQ round-trip.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
cargo build -q -p marquee-server
mq="$root/target/debug/marquee"
"$mq" -p "$tmp/p" demo
PYTHONPATH="$root/worker:$root/worker/tests" python3 - "$tmp/p/audio/song.wav" <<'PY'
import sys
from synth import song, write_wav
write_wav(sys.argv[1], song(bars=24, loud_from_bar=12))
PY
PYTHONPATH="$root/worker" python3 -m marquee_worker generate "$tmp/p/audio/song.wav" --project "$tmp/p" --name song --no-stems --no-lyrics
"$mq" -p "$tmp/p" explain song
"$mq" -p "$tmp/p" render song --out "$tmp/song.fseq"
test -s "$tmp/song.fseq"
echo "e2e ok"
