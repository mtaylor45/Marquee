# File formats

## FSEQ (clean-room, `marquee-fseq`)

v2 header (32 B, LE): `PSEQ`, data offset u16, minor, major=2, header length
u16, channels u32, frames u32, step ms u8, flags, compression (low nibble:
0 none / 1 zstd / 2 zlib; high nibble extends block count), block count,
sparse range count, reserved, unique id u64; then block index
(u32 first frame, u32 length), sparse ranges (u24 start, u24 count),
variable headers (`u16 len, 2-char code, data`: `mf` media, `sp` producer),
data aligned to 4 bytes.

Export defaults: zstd v2 for FPP players; uncompressed or zlib for picky
controllers; never sparse for HinksPix SD export.

## xLights

| File | Import | Export | Lossiness |
|---|---|---|---|
| `.xsq` | models, layers, effects, palettes, timing tracks | yes | Raw xLights settings strings are preserved per effect so unchanged effects round-trip; effects without a Marquee equivalent import as `xl:<Name>` (render blank) and are listed; Marquee-only effects export approximately; blend/opacity not exported; value curves export their starting value |
| `xlights_rgbeffects.xml` | models → fixtures (+ placeholder T0 devices), groups | no | Geometry approximated as lines; submodels, faces, states not yet |
| `xlights_networks.xml` | controllers → sACN/DDP devices | no | Art-Net mapped to sACN |
| `.xtiming` | yes (multi-layer → phrases/words/phonemes) | yes | — |

Every element written to `ElementEffects` is also written to
`DisplayElements` (xLights silently drops rows missing from it on save).

## Marquee sequences (`.mqseq`) and layouts

Both are JSON; see `docs/architecture.md` for the shape. Two optional fields
were added without changing the format version (1); older files load
unchanged and older builds ignore the new fields:

* effect `scene`: `{theme, scene, name, version}`, recording which built-in
  scene last wrote the effect. Informational only; rendering never reads it.
* layout `roles`: `{"roofline": ["roof"], "pathway": ["path"], ...}`. Roles
  are `roofline`, `architectural_uplighting`, `pathway`, `entrance_lantern`
  and `seasonal_decoration`; a fixture may have one role.

Theme collections (`catalog/themes/*.json`) are described in
`docs/themes.md`.
