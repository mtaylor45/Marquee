"""Theme scenes in the auto-sequencer.

Scene looks are resolved by the server (``marquee_render::scene``); these
tests use styles it wrote to ``fixtures/scene-styles.json`` (kept current by
a Rust test), so the worker is tested against real server output.
"""

import json
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from marquee_worker import autoseq, cli, validate  # noqa: E402
from synth import song, write_wav  # noqa: E402

FIX = json.loads((Path(__file__).parent / "fixtures" / "scene-styles.json").read_text())
LAYOUT, LAYOUT_ROLES, DEVICES, STYLES, PALETTES = FIX["layout"], FIX["layout_with_roles"], FIX["devices"], FIX["styles"], FIX["palettes"]


def rgb(h: str) -> dict:
    return {"r": int(h[1:3], 16), "g": int(h[3:5], 16), "b": int(h[5:7], 16)}


ANALYSIS = {
    "duration_ms": 40_000,
    "key": "A minor",
    "sections": [
        {"start_ms": 0, "end_ms": 10_000, "label": "intro", "energy": 0.2},
        {"start_ms": 10_000, "end_ms": 20_000, "label": "verse", "energy": 0.5},
        {"start_ms": 20_000, "end_ms": 30_000, "label": "chorus", "energy": 0.9},
        {"start_ms": 30_000, "end_ms": 40_000, "label": "outro", "energy": 0.3},
    ],
    "bars_ms": list(range(0, 40_000, 2000)),
    "beats_ms": list(range(0, 40_000, 500)),
    "onsets": {"mix": list(range(0, 40_000, 500))},
}


def effects(layers):
    return [e for layer in layers for e in layer["effects"]]


class SceneGenerationTest(unittest.TestCase):
    def test_palette_only_scene_feeds_its_exact_palette(self):
        hexes = PALETTES["yule-ball"]
        scene = {"theme": "christmas-at-hogwarts", "scene": "yule-ball", "name": "The Yule Ball", "version": 1}
        layers = autoseq.generate(ANALYSIS, LAYOUT, DEVICES, palette=hexes, scene=scene)
        base = layers[0]["effects"]
        self.assertEqual(base[0]["palette"]["colors"], [rgb(h) for h in hexes], "exact order in the first section")
        allowed = [rgb(h) for h in hexes]
        for e in effects(layers):
            self.assertTrue(all(c in allowed for c in e["palette"]["colors"]))
            self.assertEqual(e["scene"]["scene"], "yule-ball")
        # Palette-only keeps the normal choreography.
        auto = autoseq.generate(ANALYSIS, LAYOUT, DEVICES)
        self.assertEqual([e["type"] for e in effects(layers)], [e["type"] for e in effects(auto)])

    def test_automatic_palette_is_unchanged(self):
        layers = autoseq.generate(ANALYSIS, LAYOUT, DEVICES)
        cool = [rgb(h) for h in autoseq.PALETTES["cool"]]
        self.assertEqual(layers[0]["effects"][0]["palette"]["colors"], cool, "minor key → cool")
        major = dict(ANALYSIS, key="C major")
        warm = [rgb(h) for h in autoseq.PALETTES["warm"]]
        self.assertEqual(autoseq.generate(major, LAYOUT, DEVICES)[0]["effects"][0]["palette"]["colors"], warm)
        self.assertFalse(any("scene" in e for e in effects(layers)))

    def test_full_scene_respects_tiers_and_never_flashes(self):
        layers = autoseq.generate(ANALYSIS, LAYOUT, DEVICES, style=STYLES["spellbound"], strobe_allowed=True)
        by_target = {}
        for e in effects(layers):
            by_target.setdefault(e["target"], set()).add(e["type"])
            self.assertNotIn(e["type"], validate.FLASHING, "scenes never flash, even with strobe allowed")
            self.assertEqual(e["scene"]["scene"], "spellbound")
        self.assertTrue(by_target["roof"] & {"chase", "meteor"})
        self.assertFalse(by_target["sconce"] - {"color_wash", "pulse"})
        self.assertEqual(by_target["spot"], {"color_wash"})
        self.assertEqual(by_target["scenelight"], {"on"})
        self.assertEqual(by_target["plug"], {"on"})
        self.assertNotIn("speaker", by_target)
        self.assertIn("AI scene sparkle", [l["name"] for l in layers])
        seq = autoseq.build_sequence("t", ANALYSIS, LAYOUT, DEVICES, style=STYLES["spellbound"])
        self.assertEqual(validate.validate(seq), [])
        self.assertEqual(seq, autoseq.build_sequence("t", ANALYSIS, LAYOUT, DEVICES, style=STYLES["spellbound"]), "deterministic")

    def test_roles_use_their_palettes_and_unmapped_fall_back(self):
        great = [rgb(h) for h in PALETTES["great-hall"]]
        layers = autoseq.generate(ANALYSIS, LAYOUT_ROLES, DEVICES, style=STYLES["great-hall-roles"])
        first = {e["target"]: e for e in layers[0]["effects"] if e["start_ms"] == 0}
        self.assertEqual(first["roof"]["palette"]["colors"], [rgb("#821821"), rgb("#16543A"), rgb("#D4AF37")])
        self.assertEqual(first["sconce"]["palette"]["colors"], [rgb("#FFC879")])
        self.assertEqual(first["path"]["palette"]["colors"], great, "no role: primary palette")
        # Without a mapping everything uses the primary palette.
        layers = autoseq.generate(ANALYSIS, LAYOUT, DEVICES, style=STYLES["great-hall"])
        first = {e["target"]: e for e in layers[0]["effects"] if e["start_ms"] == 0}
        self.assertEqual(first["roof"]["palette"]["colors"], great)

    def test_quiet_scene_stays_quiet(self):
        layers = autoseq.generate(ANALYSIS, LAYOUT, DEVICES, style=STYLES["christmas-eve-candlelight"])
        self.assertEqual([l["name"] for l in layers], ["AI base"], "no sparkle or drum accents")
        chorus = [e for e in layers[0]["effects"] if e["start_ms"] == 20_000 and e["target"] == "roof"][0]
        self.assertEqual(chorus["type"], "color_wash")
        self.assertLessEqual(chorus["params"]["brightness"], 0.35)

    def test_regeneration_with_a_scene_keeps_locked_and_human_work(self):
        seq = autoseq.build_sequence("t", ANALYSIS, LAYOUT, DEVICES, style=STYLES["great-hall"])
        locked = seq["layers"][0]["effects"][0]
        locked["locked"] = True
        locked["palette"] = {"colors": [rgb("#123456")]}
        seq["layers"].append({"name": "Scene", "blend": "normal", "opacity": 1.0, "generated": False, "effects": [
            {"id": "scene-1", "type": "on", "target": "roof", "start_ms": 0, "end_ms": 1000, "params": {}, "palette": {"colors": [rgb("#FFFFFF")]},
             "locked": True, "generated_by": None, "scene": {"theme": "christmas-at-hogwarts", "scene": "spellbound", "name": "Spellbound", "version": 1}}]})
        again = autoseq.build_sequence("t", ANALYSIS, LAYOUT, DEVICES, existing=json.loads(json.dumps(seq)), style=STYLES["spellbound"])
        found = {e["id"]: e for e in effects(again["layers"])}
        self.assertEqual(found[locked["id"]]["palette"], locked["palette"])
        self.assertEqual(found["scene-1"]["scene"]["scene"], "spellbound", "provenance survives merge")
        self.assertEqual(validate.validate(again), [])


class SceneCliTest(unittest.TestCase):
    def test_watch_job_with_a_style_writes_a_valid_sequence(self):
        with tempfile.TemporaryDirectory() as d:
            proj = Path(d)
            (proj / "audio").mkdir()
            write_wav(proj / "audio" / "song.wav", song(bars=12, loud_from_bar=6))
            (proj / "layout.json").write_text(json.dumps(LAYOUT))
            (proj / "devices.json").write_text(json.dumps(DEVICES))
            style = STYLES["spellbound"]
            seq = cli.generate(proj, proj / "audio" / "song.wav", "Spells", stems=False, lyrics=False,
                               palette=PALETTES["spellbound"], style=style, scene=style["scene"])
            stored = json.loads((proj / "sequences" / "Spells.mqseq").read_text())
            self.assertEqual(stored, seq)
            self.assertTrue(all(e.get("scene", {}).get("scene") == "spellbound" for e in effects(seq["layers"])))


if __name__ == "__main__":
    unittest.main()
