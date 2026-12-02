# Licensing and clean-room rules

Marquee is MIT. xLights, xSchedule and webXLights are GPL-3.0.

* Formats are implemented from public documentation and observed file
  structure: describe behaviour first (see `docs/file-formats.md`), then
  implement without reading GPL source.
* xLights is used only as a separate program — `xLights --headless -s` or its
  automation API — for golden-frame validation in CI. That is aggregation,
  not linking. Never vendor xLights assets.
* Reverse-engineered vendor protocols (Govee razer/ptReal, LiteTunes, LEAP)
  are used for interoperability; keep "not affiliated" notices.

The alternative (GPL Marquee, porting xLights effects) would reach effect
parity faster but bind every driver and plugin to GPL. That decision is
open — see `docs/roadmap.md`.
