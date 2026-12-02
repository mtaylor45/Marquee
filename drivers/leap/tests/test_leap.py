import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from marquee_leap import level_and_fade, target_of  # noqa: E402
from marquee_sdk import Command  # noqa: E402


class LeapTest(unittest.TestCase):
    def test_addresses(self):
        self.assertEqual(target_of("leap:zone/3"), ("zone", "3"))
        with self.assertRaises(ValueError):
            target_of("leap:scene")

    def test_levels(self):
        self.assertEqual(level_and_fade(Command.from_json({"kind": "cue", "level": 60, "color": {"r": 1, "g": 1, "b": 1}})), (60, 0))
        self.assertEqual(level_and_fade(Command.from_json({"kind": "keyframe", "transition_ms": 2000, "cells": [{"r": 255, "g": 255, "b": 255}]})), (100, 2.0))
        self.assertEqual(level_and_fade(Command.from_json({"kind": "blackout"}))[0], 0)


if __name__ == "__main__":
    unittest.main()
