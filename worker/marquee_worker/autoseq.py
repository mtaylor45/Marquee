"""Rule-based auto-sequencer.

Lights tell the song's story: each section gets a look chosen by its label
and energy; each signature sound (drum hits, bass, vocals) always gets the
same look on the same prop; and every fixture gets an effect its capability
tier can actually show:

* T0/T1 (pixels/segments): rich, moving effects (chase, bars, meteor, wave)
* T2 (paced bulbs/strips): washes and beat pulses (peak-preserved by the core)
* T3 (keyframe devices): slow washes — one colour per phrase
* T4 (scene devices): a level per section

Flashing effects (strobe, shimmer) are never generated unless
``strobe_allowed`` is passed — the same rule govee-lan-bridge enforces.
Output is deterministic for the same inputs.

Theme scenes: with ``palette`` (from the scene) only the colours change. With
``style`` (a full scene, resolved by the server's ``marquee_render::scene``),
the section looks, brightness, motion and role palettes come from the style
instead of ``SECTION_LOOK``; this module never derives scene looks itself.
Scenes never flash, even with ``strobe_allowed``.
"""

from __future__ import annotations

import math

from . import GENERATOR

TIER_ORDER = {"T0": 0, "T1": 1, "T2": 2, "T3": 3, "T4": 4}

PALETTES = {
    "warm": ["#ff2a1a", "#ffb020", "#fff1d0"],
    "cool": ["#1a4dff", "#7a2aff", "#20e0ff"],
    "holiday": ["#ff1a1a", "#14ff50", "#fff0dc"],
}

SECTION_LOOK = {
    # label: {tier_class: (effect, params)}
    "intro": {"rich": ("color_wash", {"cycles": 1}), "paced": ("color_wash", {}), "key": ("color_wash", {}), "scene": ("on", {"brightness": 0.35})},
    "verse": {"rich": ("chase", {"width": 0.2}), "paced": ("pulse", {"decay": 2.5}), "key": ("color_wash", {}), "scene": ("on", {"brightness": 0.5})},
    "bridge": {"rich": ("wave", {"wavelength": 0.6, "speed": 0.4}), "paced": ("color_wash", {}), "key": ("color_wash", {}), "scene": ("on", {"brightness": 0.4})},
    "buildup": {"rich": ("meteor", {"tail": 0.35}), "paced": ("pulse", {"decay": 6.0}), "key": ("fade", {"from": 0.3, "to": 1.0}), "scene": ("fade", {"from": 0.4, "to": 1.0})},
    "chorus": {"rich": ("bars", {"bands": 4, "speed": 0.5}), "paced": ("pulse", {"decay": 4.0}), "key": ("color_wash", {"cycles": 2}), "scene": ("on", {"brightness": 1.0})},
    "drop": {"rich": ("bars", {"bands": 6, "speed": 1.0}), "paced": ("pulse", {"decay": 7.0}), "key": ("on", {}), "scene": ("on", {"brightness": 1.0})},
    "outro": {"rich": ("fade", {"from": 1.0, "to": 0.0}), "paced": ("fade", {"from": 1.0, "to": 0.0}), "key": ("fade", {"from": 1.0, "to": 0.0}), "scene": ("fade", {"from": 0.6, "to": 0.0})},
}

FLASHING = {"strobe", "shimmer"}


def tier_class(tier: str) -> str:
    return {"T0": "rich", "T1": "rich", "T2": "paced", "T3": "key", "T4": "scene"}.get(tier, "key")


def palette_for(analysis: dict, override: list[str] | None) -> list[dict]:
    if override:
        hexes = override
    else:
        key = analysis.get("key", "")
        hexes = PALETTES["cool" if "minor" in key else "warm"]
    return [{"r": int(h[1:3], 16), "g": int(h[3:5], 16), "b": int(h[5:7], 16)} for h in hexes]


def fixture_tiers(layout: dict, devices: list[dict]) -> dict[str, str]:
    """Worst (slowest) tier among the devices each fixture maps to."""
    # Speakers and other non-light devices get no effects.
    dev_tier = {d["id"]: d.get("tier", "T3") for d in devices
                if d.get("enabled", True) and (d.get("config") or {}).get("kind") != "audio"}
    out = {}
    for f in layout.get("fixtures", []):
        tiers = [dev_tier[m["device"]] for m in f.get("map", []) if m["device"] in dev_tier]
        if tiers:
            out[f["id"]] = max(tiers, key=lambda t: TIER_ORDER.get(t, 3))
    return out


def _fx(eid: str, kind: str, target: str, s: int, e: int, palette: list[dict], params: dict,
        scene: dict | None = None) -> dict:
    fx = {"id": eid, "type": kind, "target": target, "start_ms": int(s), "end_ms": int(e),
          "params": params, "palette": {"colors": palette}, "locked": False, "generated_by": GENERATOR}
    if scene:
        fx["scene"] = dict(scene)
    return fx


def style_look(style: dict, fid: str, tier: str, label: str) -> dict:
    """The server-resolved look pair for a fixture in a section."""
    role = style.get("roles", {}).get(fid, "default")
    looks = style["looks"].get(role) or style["looks"]["default"]
    by_label = looks.get(label) or looks["verse"]
    cls = "none" if fid in style.get("colorless", []) else tier_class(tier)
    return by_label[cls]


def materialize(look: dict, bars_in_span: int, rotate: int = 0) -> tuple[str, dict, list[dict]]:
    """Mirror of ``marquee_render::scene::materialize``: bar-scaled params and
    the look's colours rotated by section."""
    params = dict(look["params"])
    for k, v in (look.get("per_bar") or {}).items():
        params[k] = float(max(1, math.floor(bars_in_span * v + 0.5)))
    colors = list(look["colors"])
    if colors:
        r = rotate % len(colors)
        colors = colors[r:] + colors[:r]
    return look["type"], params, colors


def generate(analysis: dict, layout: dict, devices: list[dict], *, palette: list[str] | None = None,
             strobe_allowed: bool = False, motifs: dict[str, str] | None = None,
             style: dict | None = None, scene: dict | None = None) -> list[dict]:
    """Return generated layers (``.mqseq`` JSON)."""
    tiers = fixture_tiers(layout, devices)
    pal = palette_for(analysis, palette)
    if style:
        scene = scene or style.get("scene")
    sections = analysis.get("sections") or [{"start_ms": 0, "end_ms": analysis["duration_ms"], "label": "verse", "energy": 0.5}]
    bars = analysis.get("bars_ms") or []
    base: list[dict] = []
    sparkle: list[dict] = []
    n = 0
    for si, sec in enumerate(sections):
        s, e, lab = sec["start_ms"], sec["end_ms"], sec["label"]
        if e <= s:
            continue
        nbars_raw = sum(1 for b in bars if s <= b < e) if bars else (e - s) / 2000
        if style:
            for fid in sorted(tiers):
                pair = style_look(style, fid, tiers[fid], lab)
                kind, params, colors = materialize(pair["base"], nbars_raw, si)
                n += 1
                base.append(_fx(f"auto-{n}", kind, fid, s, e, colors, params, scene))
                if pair.get("sparkle"):
                    kind, params, colors = materialize(pair["sparkle"], nbars_raw)
                    n += 1
                    sparkle.append(_fx(f"auto-{n}", kind, fid, s, e, colors, params, scene))
            continue
        look = SECTION_LOOK.get(lab, SECTION_LOOK["verse"])
        nbars = max(1, sum(1 for b in bars if s <= b < e))
        # Rotate the palette per section so repeats differ but stay on-theme.
        sec_pal = pal[si % len(pal):] + pal[: si % len(pal)]
        for fid in sorted(tiers):
            kind, params = look[tier_class(tiers[fid])]
            params = dict(params)
            if kind in ("chase", "meteor"):
                params.setdefault("cycles", nbars)
            if kind == "on" and "brightness" not in params:
                params["brightness"] = round(0.4 + 0.6 * sec.get("energy", 0.5), 2)
            if lab == "drop" and strobe_allowed and tier_class(tiers[fid]) == "rich":
                kind, params = "strobe", {"on_beat": True, "duty": 0.25}
            n += 1
            base.append(_fx(f"auto-{n}", kind, fid, s, e, sec_pal, params, scene))

    layers = [{"name": "AI base", "blend": "normal", "opacity": 1.0, "effects": base, "generated": True}]
    if sparkle:
        layers.append({"name": "AI scene sparkle", "blend": "add", "opacity": 0.7, "effects": sparkle, "generated": True})

    # Signature sounds: every hit of a stem gets the same look on the same prop.
    if style and not style.get("motifs", True):
        return layers  # quiet scenes stay quiet
    motifs = motifs if motifs is not None else _default_motifs(tiers)
    color = style["looks"]["default"]["verse"]["rich"]["base"]["colors"][-1] if style else pal[-1]
    accents = []
    for stem, target in sorted(motifs.items()):
        ons = analysis.get("onsets", {})
        # Without stem separation, the mix's onsets stand in for the drums.
        hits = ons.get(stem) or (ons.get("mix") if stem == "drums" else None) or []
        tc = tier_class(tiers.get(target, "T3"))
        if tc not in ("rich", "paced"):
            continue  # slow devices cannot show individual hits
        min_gap = 250 if tc == "rich" else 400
        last = -10_000
        for t in hits:
            if t - last < min_gap:
                continue
            last = t
            n += 1
            accents.append(_fx(f"auto-{n}", "pulse", target, t, t + 220, [color], {"decay": 9.0, "bpm": 272}, scene))
    if accents:
        layers.append({"name": "AI motifs", "blend": "add", "opacity": 0.9, "effects": accents, "generated": True})
    return layers


def _default_motifs(tiers: dict[str, str]) -> dict[str, str]:
    """Drums (or the mix) accent the richest fixture."""
    rich = sorted(f for f, t in tiers.items() if tier_class(t) == "rich")
    return {"drums": rich[0]} if rich else {}


def merge(existing: dict | None, generated_layers: list[dict]) -> dict | None:
    """Locked-effect-preserving merge (mirrors marquee_model::Sequence::merge_generated)."""
    if existing is None:
        return None
    locked = []
    keep = []
    for layer in existing.get("layers", []):
        if layer.get("generated"):
            locked += [(layer["name"], e) for e in layer.get("effects", []) if e.get("locked")]
        else:
            keep.append(layer)
    for layer in generated_layers:
        layer["effects"] = [e for e in layer["effects"] if not any(
            k["target"] == e["target"] and e["start_ms"] < k["end_ms"] and k["start_ms"] < e["end_ms"] for _, k in locked)]
    for name, e in locked:
        tgt = next((l for l in generated_layers if l["name"] == name), None)
        if tgt is None:
            tgt = {"name": name, "blend": "normal", "opacity": 1.0, "effects": [], "generated": True}
            generated_layers.append(tgt)
        tgt["effects"].append(e)
    for layer in generated_layers:
        layer["effects"].sort(key=lambda e: e["start_ms"])
    existing["layers"] = keep + generated_layers
    return existing


def build_sequence(name: str, analysis: dict, layout: dict, devices: list[dict], existing: dict | None = None, **kw) -> dict:
    from .pipeline import timing_tracks

    layers = generate(analysis, layout, devices, **kw)
    if existing is not None:
        seq = merge(existing, layers)
        seq["timing_tracks"] = timing_tracks(analysis)
        seq["generated_by"] = GENERATOR
        return seq
    return {
        "version": 1,
        "name": name,
        "audio": analysis.get("audio"),
        "audio_hash": analysis.get("hash"),
        "duration_ms": analysis["duration_ms"],
        "frame_ms": 25,
        "timing_tracks": timing_tracks(analysis),
        "layers": layers,
        "generated_by": GENERATOR,
    }
