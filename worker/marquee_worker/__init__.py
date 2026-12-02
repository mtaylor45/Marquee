"""Marquee analysis worker.

Pipeline (each stage cached under ``<project>/analysis/<audio-hash>/``):

1. ingest     — hash, decode to mono float32, loudness
2. separation — Demucs 6 stems (optional, ``[full]`` extra)
3. rhythm     — onset envelope, tempo, beats, bars/downbeats
4. events     — per-stem onsets, energy curve
5. structure  — sections from bar-level self-similarity + energy, snapped to bars
6. words      — faster-whisper word timestamps (optional)
7–9. autoseq  — capability-tier-aware effect assignment → ``.mqseq`` with
               ``generated_by`` and locked-effect-preserving merge
10. validate  — schema + strobe safety
"""

__version__ = "0.1.0"
GENERATOR = f"marquee-auto/{__version__}"
