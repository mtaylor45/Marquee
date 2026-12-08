# Architecture

```
 Web PWA (editor, preview, playlists, calibration) ──┐
 Home Assistant (HACS integration) ──────────────────┤ REST · WebSocket · MCP (axum, bearer token)
 LLM / Claude (MCP: get_layout, add_effects, …) ─────┘
                         │
          ┌──────────────┴───────────────┐
          │ show service                  │  project store (JSON files), calendar +
          │                               │  sunset scheduler, playlist runner,
          │                               │  Music Assistant client (follow/show)
          └──────────────┬───────────────┘
                         │ render_show()
          ┌──────────────┴───────────────┐
          │ render core (marquee-render)  │  effects → fixture buffers → device cells
          │                               │  → degradation compiler (per tier)
          │                               │  → strobe policy → DeviceProgram
          └──────────────┬───────────────┘
                         │ programs
          ┌──────────────┴───────────────┐
          │ output scheduler (dedicated   │  TimelineClock (audio-anchored), per-device
          │ thread, marquee-sched)        │  send = t − latency − transition, token
          │                               │  buckets per device + per bridge, latest-wins
          └──────────────┬───────────────┘
                         │ Sink
          ┌──────────────┴───────────────┐
          │ driver host                   │  in-process: DDP, WLED, sACN, Govee, LIFX,
          │                               │  Hue Entertainment (DTLS 1.2 PSK)
          │                               │  out-of-process: plugins over JSON-RPC stdio
          └───────────────────────────────┘
 Python worker (queue: analysis/queue/*.json) → analysis/<hash>/analysis.json → .mqseq
```

## Key decisions

* **One process owns the timeline.** The output loop runs on its own OS
  thread, not the async runtime, so HTTP load never delays a frame.
* **Pre-render, then schedule.** Every device's program is compiled before
  playback. A 1.5 s-latency Caséta dimmer simply gets its cue 1.5 s early.
* **Latest-wins everywhere.** A rate-limited device never falls behind; it
  skips to the newest state. Replacements are counted in the send log.
* **Degrade at compile time, show it in the editor.** The "What each light
  will do" lanes come from the same compiler the scheduler uses.
* **Human edits are sacred, per effect.** Saving an edited generated effect
  locks it; regeneration (Rust `Sequence::merge_generated`, Python
  `autoseq.merge`) never overwrites or overlaps locked effects.
* **Scenes expand in one place.** Built-in scene and theme collections
  (`catalog/themes/`, `marquee_model::theme`) are expanded into ordinary
  effects only by `marquee_render::scene`. The editor and MCP call it; for
  generation the server writes the resolved per-light style into the worker
  job. See `docs/themes.md`.

## Data model

See `core/crates/marquee-model`. A project is a folder:

```
layout.json  devices.json  playlists.json  schedules.json  triggers.json  settings.json
sequences/<name>.mqseq   audio/   analysis/<hash>/   render/<seq>/all.fseq
```

`.mqseq` is JSON: `{version, name, audio, audio_hash, duration_ms, frame_ms,
timing_tracks[], layers[{name, blend, opacity, generated, effects[]}],
master, generated_by}`. Layer 0 is the bottom layer. An effect may carry an
optional `scene` provenance record (`{theme, scene, name, version}`); the
format version stays 1. `layout.json` may carry `roles` (role → fixture or
group ids) used by scenes.
