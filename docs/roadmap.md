# Roadmap and status

Legend: ✅ done in this repo · 🟡 partial · ⬜ not started

## Phase 0 — Foundations
* ✅ Repo skeleton, workspace, CI (GitHub Actions + Forgejo→Harbor workflow)
* ✅ Device registry, capability model, tiers, timing profiles
* ✅ Plugin SDK v0 (Rust/Python/TS), plugin host
* ✅ Simulators (Govee, LIFX, generic UDP capture) + `marquee sim`
* ✅ Govee + LIFX discovery; 🟡 WLED/Hue discovery (manual address / pairing)
* 🟡 Snapshot/restore: razer/Hue streams released on close; full state snapshot ⬜
* ⬜ Images built and deployed on the swarm (Dockerfiles written, not built here)

## Ecosystems and device setup
* ✅ Data-driven catalog (`catalog/`): ecosystems + models, project overrides, custom models via API
* ✅ Connect/pair per ecosystem (Hue link button, Caséta button pairing, HA token, lumitunes URL); secrets in `connections.json`, injected at runtime
* ✅ Discovery with suggested models (Govee SKU, LIFX, Hue areas, HA entities, Caséta devices, LiteTunes channels)
* ✅ Add device wizard with placement drawing and a mode probe · ✅ setup plans + `marquee setup`
* ✅ On/off devices (Caséta plugs, HA switches, LiteTunes outlets) with hysteresis and a 2 s minimum between switches
* ⬜ `plugin:matter` (Matter controller via multi-admin) → Google Home, Alexa, Apple Home — deferred to a later version
* ⬜ Top-down (yard) placement view; today placement is drawn on the house front with a depth value

## Phase 1 — "My yard" MVP
* ✅ Govee colorwc / razer / ptReal drivers · ✅ Hue Entertainment (DTLS PSK, pairing, start/stop) · ✅ LIFX bulb + multizone
* ✅ Timeline editor with timing tracks, layers, effects, palettes, brightness curves, beat snapping
* ✅ 13 effects (target 12) · ✅ layers/blend modes · ✅ value curves
* ✅ Degradation compiler, latency-offset scheduler, strobe safety
* ✅ Calendar + sunset scheduler, playlists · ✅ MA client (position extrapolation, follow-mode position feed)
* ✅ MA show mode: Marquee serves the song, MA plays it, lights anchor to the player and follow pause/seek/stop/track change (`docs/show-mode.md`)
* ✅ Calibration wizard v1 (camera) · ✅ speaker-delay calibration (microphone + click track)
* ⬜ Exit test on real hardware: ≤ 40 ms perceived A/V error on T1

## Phase 2 — Home integration
* ✅ HACS integration (media player, selects, switch, number, sensors, emergency stop)
* ✅ Caséta LEAP plugin · ✅ lumitunes plugin · ✅ HA-entity fallback
* ⬜ MQTT discovery mirror · ⬜ triggers (HA events/MQTT/webhooks; model exists) · ⬜ `marquee_cue` events

## Phase 3 — AI sequencing
* ✅ Worker: rhythm, energy, onsets, sections, key; Demucs/Whisper/Basic Pitch hooks
* ✅ Tier-aware auto-sequencer, locked-effect regeneration, validation
* ✅ MCP endpoint (`get_layout`, `get_analysis`, `add_effects`, `render_preview`, `get_frame_stats`)

## Phase 4 — Interop
* ✅ `.xsq` import/export, rgbeffects + networks import, `.xtiming`, FSEQ v1/v2 (none/zlib/zstd/sparse)
* ⬜ FPP Connect upload, MultiSync out · ⬜ golden-frame CI vs `xLights --headless`

## Phase 5 — Parity
* ⬜ 50+ effects, DMX/OFL moving heads, Art-Net/OPC/KiNET/ZCPP/serial, controller auto-config, matrix text/video

## Operations
* ✅ **About page** in the app menu: the running version and the git commit it was built from, and a check against the GitHub repository for new commits (`GET /api/about`, `/api/about/check`)
* ✅ **Automated update**: `scripts/update.sh` pulls, rebuilds the server, web app and (when it changed) the worker; `marquee-update.service` runs it and restarts the services (`sudo systemctl start marquee-update`)
* ✅ **Update button** on the About page when a new version is available: the server leaves a request, `marquee-update.path` starts the update, the page follows its progress and reloads on the new build. Refused while a show is playing.
* ⬜ Update for Docker installs (pull new images instead of building); today the About page only reports the version there
* ⬜ Roll back to the previous build when an update fails to start
* ⬜ Optional automatic updates in a quiet window (e.g. 10:00 when no show is scheduled)

## Open questions (need your answers)
1. ~~Govee models~~: H706C, H6004, H8066, H7052 (see `docs/my-yard.md`). All four support LAN control. Still open: do the H706C roofline and H7052 path lights support `razer` (per-segment streaming)? Use the probe to find out.
2. Is LiteTunes bridged to home Wi-Fi or only on its own AP (10.10.10.254)? (lumitunes handles this; Marquee only needs the lumitunes URL)
3. Which MA players carry show audio? Each needs a speaker-delay calibration; the LiteTunes speaker is a candidate if lumitunes exposes it to MA as a DLNA player.
4. Hue and Caséta direct (current default) or via HA?
5. Which swarm node gets the IoT VLAN sub-interface / USB DMX?
6. MIT clean-room (current) or GPL with xLights code reuse?
