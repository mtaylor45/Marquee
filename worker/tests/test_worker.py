import json
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from marquee_worker import autoseq, cli, library, pipeline, validate  # noqa: E402
from synth import song, write_wav  # noqa: E402

LAYOUT = {
    "fixtures": [
        {"id": "roof", "name": "Roof", "type": "line", "nodes": [], "map": [{"device": "govee", "node_start": 0, "cell_start": 0, "count": 15}]},
        {"id": "sconce", "name": "Sconce", "type": "single", "nodes": [], "map": [{"device": "lifx", "node_start": 0, "cell_start": 0, "count": 1}]},
        {"id": "lantern", "name": "Lantern", "type": "single", "nodes": [], "map": [{"device": "zigbee", "node_start": 0, "cell_start": 0, "count": 1}]},
        {"id": "porch", "name": "Porch", "type": "single", "nodes": [], "map": [{"device": "caseta", "node_start": 0, "cell_start": 0, "count": 1}]},
    ],
    "groups": [],
}
DEVICES = [{"id": "govee", "tier": "T1"}, {"id": "lifx", "tier": "T2"}, {"id": "zigbee", "tier": "T3"}, {"id": "caseta", "tier": "T4"}]


class AnalysisTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.root = Path(cls.tmp.name)
        cls.wav = cls.root / "song.wav"
        write_wav(cls.wav, song())
        cls.a = pipeline.analyze(cls.wav, cls.root / "analysis", stems=False, lyrics=False)

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def test_tempo_and_beats(self):
        self.assertAlmostEqual(self.a["tempo_bpm"], 120.0, delta=3.0)
        gaps = [b - a for a, b in zip(self.a["beats_ms"], self.a["beats_ms"][1:])]
        median = sorted(gaps)[len(gaps) // 2]
        self.assertAlmostEqual(median, 500, delta=25)
        # Beats land on kicks (multiples of 500 ms) within 60 ms.
        off = [min(b % 500, 500 - b % 500) for b in self.a["beats_ms"][4:]]
        self.assertLess(sorted(off)[len(off) // 2], 60)
        self.assertGreater(len(self.a["bars_ms"]), 30)

    def test_sections_find_the_loud_half(self):
        secs = self.a["sections"]
        self.assertGreaterEqual(len(secs), 2)
        loud = [s for s in secs if s["start_ms"] >= 40_000]
        quiet = [s for s in secs if s["end_ms"] <= 40_000]
        self.assertTrue(loud and quiet)
        self.assertGreater(max(s["energy"] for s in loud), max(s["energy"] for s in quiet))
        self.assertTrue(any(s["label"] in ("chorus", "drop") for s in loud))

    def test_cache(self):
        again = pipeline.analyze(self.wav, self.root / "analysis", stems=False, lyrics=False)
        self.assertEqual(again["hash"], self.a["hash"])

    def test_generate_respects_tiers_and_strobe(self):
        layers = autoseq.generate(self.a, LAYOUT, DEVICES)
        by_target = {}
        for layer in layers:
            for e in layer["effects"]:
                by_target.setdefault(e["target"], set()).add(e["type"])
        self.assertTrue(by_target["roof"] & {"chase", "bars", "meteor", "wave"})
        self.assertFalse(by_target["porch"] - {"on", "fade"})
        self.assertFalse(by_target["lantern"] & {"pulse", "chase"})
        seq = autoseq.build_sequence("t", self.a, LAYOUT, DEVICES)
        self.assertEqual(validate.validate(seq), [])
        self.assertFalse(any(e["type"] in validate.FLASHING for l in seq["layers"] for e in l["effects"]))
        self.assertEqual(seq, autoseq.build_sequence("t", self.a, LAYOUT, DEVICES), "deterministic")

    def test_regeneration_keeps_locked_effects(self):
        seq = autoseq.build_sequence("t", self.a, LAYOUT, DEVICES)
        human = {"name": "Mine", "blend": "normal", "opacity": 1.0, "generated": False, "effects": [
            {"id": "h1", "type": "on", "target": "roof", "start_ms": 0, "end_ms": 1000, "params": {}, "palette": {"colors": []}}]}
        seq["layers"].append(human)
        locked = seq["layers"][0]["effects"][0]
        locked["locked"] = True
        locked["type"] = "twinkle"
        again = autoseq.build_sequence("t", self.a, LAYOUT, DEVICES, existing=json.loads(json.dumps(seq)))
        effects = [e for l in again["layers"] for e in l["effects"]]
        self.assertIn("h1", [e["id"] for e in effects])
        kept = [e for e in effects if e["id"] == locked["id"]]
        self.assertEqual(kept[0]["type"], "twinkle")
        overl = [e for e in effects if e["target"] == locked["target"] and e["id"] != locked["id"] and e["start_ms"] < locked["end_ms"] and locked["start_ms"] < e["end_ms"] and e.get("generated_by")]
        self.assertEqual(overl, [])

    def test_generate_records_the_library_path(self):
        proj = self.root / "proj-lib"
        song_dir = proj / "audio" / "Bing Crosby" / "White Christmas (1947)"
        song_dir.mkdir(parents=True)
        (proj / "layout.json").write_text(json.dumps(LAYOUT))
        (proj / "devices.json").write_text(json.dumps(DEVICES))
        song = song_dir / "01 White Christmas.wav"
        song.write_bytes(self.wav.read_bytes())
        seq = cli.generate(proj, song, "White Christmas", stems=False, lyrics=False)
        self.assertEqual(seq["audio"], "Bing Crosby/White Christmas (1947)/01 White Christmas.wav")
        self.assertEqual(cli.library_path(proj, self.wav), "song.wav", "outside the library: file name only")

    def test_cli_generate_writes_valid_sequence(self):
        proj = self.root / "proj"
        (proj / "sequences").mkdir(parents=True)
        (proj / "layout.json").write_text(json.dumps(LAYOUT))
        (proj / "devices.json").write_text(json.dumps(DEVICES))
        seq = cli.generate(proj, self.wav, "song", stems=False, lyrics=False)
        self.assertTrue((proj / "sequences" / "song.mqseq").exists())
        self.assertEqual(seq["timing_tracks"][0]["kind"], "beats")


class ValidateTest(unittest.TestCase):
    def test_strobe_rules(self):
        seq = {"version": 1, "frame_ms": 25, "duration_ms": 1000, "layers": [{"effects": [
            {"id": "s", "type": "strobe", "target": "x", "start_ms": 0, "end_ms": 500, "params": {"hz": 12}}]}]}
        p = validate.validate(seq)
        self.assertTrue(any("opt-in" in x for x in p))
        self.assertTrue(any("hard cap" in x for x in validate.validate(seq, strobe_allowed=True)))


class LibraryTest(unittest.TestCase):
    def test_match(self):
        idx = [{"path": "a.flac", "title": "Carol of the Bells (Remastered)", "key": library.norm("Carol of the Bells (Remastered)"), "isrc": "USX1", "duration_s": 180.0}]
        self.assertIsNotNone(library.match(idx, title="Carol Of The Bells", duration_s=181.5))
        self.assertIsNone(library.match(idx, title="Carol Of The Bells", duration_s=200))
        self.assertIsNotNone(library.match(idx, isrc="usx1"))


if __name__ == "__main__":
    unittest.main()


class QueueTest(unittest.TestCase):
    def test_process_queue_reports_status_and_heartbeat(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            q = root / "analysis" / "queue"
            q.mkdir(parents=True)
            (q / "1-missing.json").write_text(json.dumps({"audio": "nope.wav", "sequence": "Missing song"}))
            (q / "2-broken.json").write_text("{not json")
            cli.process_queue(root)
            st = json.loads((q / "1-missing.status").read_text())
            self.assertEqual(st["state"], "error")
            self.assertEqual(st["sequence"], "Missing song")
            self.assertIn("finished_at", st)
            self.assertFalse((q / "1-missing.json").exists())
            # A file that can't be read is skipped, not fatal.
            self.assertTrue((q / "2-broken.json").exists())
            hb = json.loads((q / "worker.alive").read_text())
            self.assertIsNone(hb["job"])
            self.assertGreater(hb["at"], 0)
