# Device catalog

Marquee knows nothing about specific products in code. Everything about an
ecosystem (how to connect, what can be discovered) and a model (what it can
do, how fast, how to place it) lives in these JSON files.

* `ecosystems.json` — one entry per ecosystem: connection fields, whether it
  supports discovery, its driver, and status (`available` or `planned`).
* `models/<ecosystem>.json` — models for that ecosystem.
* `themes/<id>.json` — scene and theme collections (palettes and how they
  move), such as `christmas-at-hogwarts.json`. See `docs/themes.md`.

The server merges three sources, later ones overriding earlier ones by `id`:

1. this bundled catalog (compiled into the binary),
2. `$MARQUEE_CATALOG/` if set,
3. `<project>/catalog/` — add your own models here without rebuilding.

## Model fields

| Field | Meaning |
|---|---|
| `id` | Unique, e.g. `govee-h706c` |
| `ecosystem` | Ecosystem id |
| `make`, `model`, `name` | Shown in the Add device wizard |
| `match` | Strings discovery reports for this model (e.g. Govee `sku`) |
| `kind` | `pixel_strip`, `string_lights`, `bulb`, `spotlight`, `ground_lights`, `light_bar`, `plug`, `relay`, `dimmer`, `preset_light`, `audio`, `generic_light`, `generic_switch` |
| `modes` | Ways to drive it, best first: `{mode, tier, max_rate_hz?, latency_ms?, needs_probe?}` |
| `capabilities` | Capability list (see `marquee_model::Capability`) |
| `cells` | `{default, min, max, label, configurable}` — segments, pixels or channels |
| `placement` | `{fixture, geometry: point|line|polyline, length_m?}` defaults for the layout |
| `support` | `{level: official|community|unverified, source, notes}` — how sure we are |
| `alternatives` | Other ecosystems/models that reach the same product |
