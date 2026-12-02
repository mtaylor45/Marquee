import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from marquee_leap import Leap, level_and_fade, target_of, write_certs  # noqa: E402
from marquee_sdk import Command  # noqa: E402


class FakeBridge:
    def __init__(self):
        self.calls = []

    async def turn_on(self, i):
        self.calls.append(("on", i))

    async def turn_off(self, i):
        self.calls.append(("off", i))

    async def set_value(self, i, level, fade_time=None):
        self.calls.append(("level", i, level))

    def get_devices(self):
        return {"1": {"name": "Smart Bridge"}, "7": {"name": "Porch plug", "type": "OutdoorPlugInSwitch"}}


def cue(level):
    return Command.from_json({"kind": "cue", "level": level, "color": {"r": 255, "g": 255, "b": 255}})


class LeapTest(unittest.TestCase):
    def test_addresses_and_levels(self):
        self.assertEqual(target_of("device/7"), ("device", "7"))
        with self.assertRaises(ValueError):
            target_of("leap:scene")
        self.assertEqual(level_and_fade(Command.from_json({"kind": "keyframe", "transition_ms": 2000, "cells": [{"r": 255, "g": 255, "b": 255}]})), (100, 2.0))

    def test_plug_switches_on_and_off(self):
        p = Leap()
        p.gate.min_interval_s = 0
        fake = FakeBridge()
        p.bridges["b"] = fake
        p.devices["plug"] = {"id": "plug", "config": {"bridge": "b", "kind": "plug"}}
        p.apply("plug", "device/7", cue(90))
        p.apply("plug", "device/7", cue(80))
        p.apply("plug", "device/7", Command.from_json({"kind": "blackout"}))
        self.assertEqual(fake.calls, [("on", "7"), ("off", "7")])

    def test_dimmer_and_listing(self):
        p = Leap()
        fake = FakeBridge()
        p.bridges["b"] = fake
        p.devices["d"] = {"id": "d", "config": {"bridge": "b", "kind": "dimmer"}}
        p.apply("d", "device/9", cue(40))
        self.assertEqual(fake.calls, [("level", "9", 40)])
        self.assertEqual(p.rpc_list_devices({"connection": {"bridge": "b"}}), [{"device_id": "7", "name": "Porch plug", "type": "OutdoorPlugInSwitch", "zone": None}])

    def test_cert_files_are_private(self):
        k, c, ca = write_certs({"key": "K", "cert": "C", "ca": "A"})
        self.assertEqual(open(k).read(), "K")
        self.assertEqual(oct(os.stat(k).st_mode & 0o777), "0o600")


if __name__ == "__main__":
    unittest.main()
