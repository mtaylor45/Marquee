# Marquee

A self-hosted, ecosystem-agnostic light show sequencer and show server.
Marquee plays sequenced, music-synced shows across **every** light you own —
pixel controllers, Hue, LIFX, Govee, WLED, Caséta, LiteTunes and anything
Home Assistant can reach — and makes each one land on the beat by knowing
how fast and how late it really is.

It imports and exports xLights files (`.xsq`, `xlights_rgbeffects.xml`,
`xlights_networks.xml`, `.xtiming`, `.fseq`) but contains no xLights code.

> Not affiliated with xLights, Philips Hue/Signify, LIFX, Govee, Lutron,
> Sylvania/LEDVANCE or Music Assistant. Vendor protocols are used for
> interoperability.

## Why another sequencer

xLights assumes every output is a fast, uniform DMX/pixel channel. Consumer
lights are not: Hue Entertainment streams at ~25 Hz to lamps, LIFX wants
≤ 20 msgs/s, Govee drops packets while busy, Nanoleaf caps external control
at 10 Hz, Hue REST manages ~10 cmd/s per bridge and a Caséta dimmer can take
over a second. Marquee's core is built around that:

* **Capability tiers** (T0 raw stream → T4 scene-only) for every device.
* **Degradation compiler** — the same effect becomes full frames, paced
  frames with beat-peak preservation, native-transition keyframes
  (Ramer–Douglas–Peucker, beat-snapped) or one decision per song section.
* **Latency-offset scheduling** — each device is sent its commands early by
  its measured latency, through per-device *and* per-bridge token buckets
  with latest-wins queues.
* **Calibration wizard** — phone camera + WebSocket clock sync measures
  send-to-visible latency per light.
* **Strobe safety** — 4 Hz default, 8 Hz hard cap, applied after degradation.
* **AI-assisted sequencing** — beats, bars, sections, stems and lyrics drive
  a tier-aware auto-sequencer; anything you edit is locked and survives
  regeneration. An MCP endpoint lets an LLM drive the same loop.
  Built-in scenes (the *Christmas at Hogwarts* collection ships with it) give
  a sequence or any part of it a ready-made palette and choreography; see
  `docs/themes.md`.

## Music

With Music Assistant connected, pick a speaker on the Show page. Marquee
hands the sequence's song to Music Assistant and keeps the lights locked to
what that speaker is playing: it follows pause, seek and stop, and it
corrects for each speaker's measured delay. See `docs/show-mode.md`.

Songs come from `<project>/audio/`, which can be a read-only mount of your
whole music library; the app searches it, so you never type file paths
(`docs/music-library.md`).

## Adding lights

Nothing about a specific product is built into Marquee. **Devices → Add a
device** walks through four steps:

1. Pick the ecosystem the light lives in.
2. Connect or pair it.
3. Pick the discovered device and its model from the catalog.
4. Draw where it is on the house.

Ecosystems and models are JSON in `catalog/`, and you can add your own per
project. Google Home, Alexa and Apple Home are planned through Matter
multi-admin. See `docs/ecosystems.md`, and `docs/my-yard.md` for a worked
example.

## Layout

| Path | What |
|---|---|
| `core/crates/marquee-model` | Devices, capabilities, tiers, timing profiles, layout, `.mqseq` sequences |
| `core/crates/marquee-fseq` | Clean-room FSEQ v1/v2 reader/writer (none/zlib/zstd, sparse ranges) |
| `core/crates/marquee-render` | 13 effects, layers/blending, device mapping, degradation compiler, strobe policy |
| `core/crates/marquee-sched` | Timeline clock, token buckets, latest-wins executor |
| `core/crates/marquee-drivers` | DDP, WLED realtime + audio sync, sACN, Govee (colorwc/razer/ptReal), LIFX LAN, Hue Entertainment (DTLS), discovery, simulators, plugin host |
| `core/crates/marquee-interop` | xLights `.xsq` / rgbeffects / networks / `.xtiming` |
| `core/crates/marquee-server` | `marquee` binary: REST, WebSocket, MCP, playback engine, calendar + sunset scheduler, Music Assistant client |
| `sdk/{rust,python,ts}` | Plugin SDKs (JSON-RPC over stdio) — see `docs/plugin-sdk.md` |
| `catalog/` | Ecosystems, device models and scene/theme collections (data, overridable per project) |
| `examples/plans/` | Setup plans: devices + placements + groups, applied with `marquee setup apply` |
| `drivers/` | Out-of-process plugins: `lumitunes` (TS; light, outlets, speaker), `leap` (Caséta; dimmers, plugs, switches), `ha-entity` (HA lights and switches) |
| `worker/` | Python analysis worker + auto-sequencer |
| `web/` | SvelteKit PWA editor |
| `ha-integration/` | HACS custom integration |
| `deploy/` | Dockerfiles, compose, Swarm stack, Nginx, udev |
| `docs/` | Architecture, devices, latency, file formats, deployment, roadmap, scenes, UX review |

## Quick start (no hardware)

```sh
cargo build --release -p marquee-server
(cd web && npm install && npm run build)
./target/release/marquee -p ./project demo           # example front-yard plan + 32 s sequence
./target/release/marquee -p ./project explain demo   # what each light will actually do
./target/release/marquee -p ./project serve --dry-run --web web/build
# open http://localhost:8070
```

Generate a sequence from a song (numpy only; add `[full]` extras for stems
and lyrics):

```sh
pip install ./worker
cp song.mp3 project/audio/
marquee-worker generate project/audio/song.mp3 --project ./project --name "My song"
```

Drive real lights: drop `--dry-run`, run `marquee discover --add`, pair Hue
on the Devices page, and calibrate each light.

## Deploy

`deploy/docker-compose.yml` — `marquee-core` **must** run with
`network_mode: host` on a node with a leg on the IoT VLAN (multicast
discovery, sACN, mDNS and broadcast don't cross bridge/overlay networks).
See `docs/deploy.md`.

## Tests

```sh
cargo test --workspace                 # Rust: unit, simulator and API tests
(cd worker && python -m unittest discover -s tests)
(cd web && npm test) ; (cd sdk/ts && npm test) ; (cd drivers/lumitunes && npm test)
scripts/e2e.sh                          # worker → Rust render → FSEQ
```

## License

MIT. xLights/xSchedule are GPL-3.0 and are used only as external programs
(e.g. `xLights --headless` as a validation oracle), never linked or ported.
See `docs/licensing.md`.
