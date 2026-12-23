# Devices, tiers and default profiles

Devices are created from the catalog (`docs/ecosystems.md`). The table below
lists each driver's defaults; a catalog model's mode can override the rate and
latency.

Every number is a **starting estimate** that calibration overwrites.

| Driver key | Transport | Tier | Default rate | Default latency | Notes |
|---|---|---|---|---|---|
| `ddp` | UDP 4048 | T0 | 40 Hz | 5 ms | 1440 B/packet, PUSH on last; colour order from `pixels.order` |
| `wled` | UDP 21324 | T0 | 40 Hz | 5 ms | DRGB ≤ 490 LEDs, DNRGB chunks above; 2 s timeout back to WLED effects. Audio sync v2 packet builder in `proto::wled` |
| `sacn` | UDP 5568 | T0 | 40 Hz | 5 ms | `config.universe`, 170 px/universe; unicast or `address: multicast` |
| `hue-entertainment` | DTLS 1.2 PSK, UDP 2100 | T1 | 25 Hz | 40 ms | One device = one entertainment area, cell = channel (≤ 20). Pair via the Lights tab |
| `govee` mode `razer` | UDP 4003 | T1 | 25 Hz | 40 ms | DreamView per-segment stream; **model-dependent**, test before relying on it |
| `govee` mode `ptreal` | UDP 4003 | T2 | 6 Hz | 60 ms | Segment bitmask BLE frames; ≥ 150 ms spacing, ≤ 12 frames/packet |
| `govee` (default `colorwc`) | UDP 4003 | T2 | 10 Hz | 40 ms | Whole light |
| `lifx` | UDP 56700 | T2 | 15 Hz | 30 ms | SetColor with native duration; SetExtendedColorZones (82 zones/msg) for multizone |
| `plugin:ha-entity` | HA REST | T3 / T4 | 1 Hz | 400 ms | Lights: `light.turn_on` with `transition`. Switches: on/off. 250 ms spacing per integration. Use ZHA/Z2M **group** entities for Zigbee |
| `plugin:leap` | LEAP TLS 8081 | T4 | 0.5 Hz | 1500 ms | Caséta dimmers, plugs and switches; pairing and certificates handled by the plugin (`pylutron-caseta`) |
| `plugin:lumitunes` | lumitunes REST | T4 | 0.5 Hz | 300 ms | One device per channel: light (10 presets), `relay:1`–`relay:6`, speaker; write-only (optimistic state) |

Shared budgets: set `timing.bridge_id` on devices behind one bridge and
`settings.bridge_rates[<bridge_id>]` (e.g. Hue REST ≈ 10/s), and the
scheduler enforces both the per-device and the shared bucket.

## Probing modes

Whether a Govee strip supports `razer` (T1) or only `ptreal` (T2) depends on
the model and its firmware. After adding it, the wizard (or **Devices → Test**)
sends red, green and blue thirds in the chosen mode. If you don't see three
sections, switch the device's mode in its details panel on the Lights tab.
