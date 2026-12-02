import json
import os
import sys
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from marquee_ha_entity import HaEntity, service_call  # noqa: E402
from marquee_sdk import Command  # noqa: E402


class MapTest(unittest.TestCase):
    def test_keyframe_maps_to_turn_on_with_transition(self):
        c = Command.from_json({"kind": "keyframe", "transition_ms": 1500, "cells": [{"r": 128, "g": 0, "b": 0}]})
        svc, data = service_call("light.x", c)
        self.assertEqual(svc, "turn_on")
        self.assertEqual(data["rgb_color"], [255, 0, 0])
        self.assertEqual(data["brightness_pct"], 50)
        self.assertEqual(data["transition"], 1.5)

    def test_zero_level_turns_off(self):
        svc, _ = service_call("light.x", Command.from_json({"kind": "cue", "level": 0, "color": {"r": 1, "g": 1, "b": 1}}))
        self.assertEqual(svc, "turn_off")


class FakeHA(BaseHTTPRequestHandler):
    calls = []

    def do_POST(self):  # noqa: N802
        body = self.rfile.read(int(self.headers["Content-Length"]))
        FakeHA.calls.append((self.path, self.headers["Authorization"], json.loads(body)))
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b"[]")

    def log_message(self, *a):
        pass


class HttpTest(unittest.TestCase):
    def test_calls_ha_rest(self):
        srv = HTTPServer(("127.0.0.1", 0), FakeHA)
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        os.environ["HA_TEST_TOKEN"] = "abc"
        p = HaEntity()
        p.open({"id": "lantern", "config": {"ha_url": f"http://127.0.0.1:{srv.server_port}", "token_env": "HA_TEST_TOKEN", "min_interval_ms": 0}})
        p.apply("lantern", "light.lantern", Command.from_json({"kind": "blackout"}))
        srv.shutdown()
        path, auth, data = FakeHA.calls[0]
        self.assertEqual(path, "/api/services/light/turn_off")
        self.assertEqual(auth, "Bearer abc")
        self.assertEqual(data["entity_id"], "light.lantern")


if __name__ == "__main__":
    unittest.main()
