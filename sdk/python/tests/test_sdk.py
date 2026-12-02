import json
import unittest

from marquee_sdk import Command, Plugin, handle_line


class Rec(Plugin):
    name = "rec"

    def __init__(self):
        self.got = []

    def apply(self, device_id, address, cmd):
        self.got.append((device_id, cmd))


class SdkTest(unittest.TestCase):
    def test_describe_and_apply(self):
        p = Rec()
        r = handle_line(p, json.dumps({"jsonrpc": "2.0", "id": 1, "method": "describe"}))
        self.assertEqual(r["result"]["name"], "rec")
        none = handle_line(p, json.dumps({"jsonrpc": "2.0", "method": "apply", "params": {
            "device_id": "porch", "command": {"kind": "cue", "level": 40, "preset": None,
                                              "color": {"r": 255, "g": 255, "b": 255}}}}))
        self.assertIsNone(none)
        self.assertEqual(p.got[0][1].level_pct(), 40)
        self.assertEqual(p.got[0][1].mean(), (102, 102, 102))

    def test_errors(self):
        r = handle_line(Rec(), json.dumps({"jsonrpc": "2.0", "id": 2, "method": "pair", "params": {}}))
        self.assertIn("error", r)
        self.assertEqual(handle_line(Rec(), "{bad")["error"]["code"], -32700)

    def test_frame_mean(self):
        c = Command.from_json({"kind": "frame", "cells": [{"r": 255, "g": 0, "b": 0}, {"r": 0, "g": 0, "b": 255}]})
        self.assertEqual(c.mean(), (127, 0, 127))
        self.assertEqual(c.level_pct(), 50)


if __name__ == "__main__":
    unittest.main()
