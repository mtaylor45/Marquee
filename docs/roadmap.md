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

## Phase 1 — "My yard" MVP
* ✅ Govee colorwc / razer / ptReal drivers · ✅ Hue Entertainment (DTLS PSK, pairing, start/stop) · ✅ LIFX bulb + multizone
* ✅ Timeline editor with timing tracks, layers, effects, palettes, brightness curves, beat snapping
* ✅ 13 effects (target 12) · ✅ layers/blend modes · ✅ value curves
* ✅ Degradation compiler, latency-offset scheduler, strobe safety
* ✅ Calendar + sunset scheduler, playlists · ✅ MA client (position extrapolation, follow-mode position feed)
* 🟡 MA show mode: latency anchor done; serving audio and telling MA to play it ⬜
* ✅ Calibration wizard v1 (camera) · ⬜ A/V mic calibration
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

## Open questions (need your answers)
1. Govee models of the spotlights, pathway lights and Permanent Lights Pro (razer support → T1 vs T2).
2. Is LiteTunes bridged to home Wi-Fi or only on its own AP (10.10.10.254)?
3. Which MA players carry show audio (each needs A/V calibration)?
4. Hue and Caséta direct (current default) or via HA?
5. Which swarm node gets the IoT VLAN sub-interface / USB DMX?
6. MIT clean-room (current) or GPL with xLights code reuse?
