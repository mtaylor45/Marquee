#!/usr/bin/env python3
"""Marquee driver: Home Assistant entity fallback (T3).

For any light Marquee has no native driver for. Each command becomes one
``light.turn_on`` / ``light.turn_off`` service call with a native
``transition``, so the scheduler sends *keyframes*, not frames.

Device:
  driver  = "plugin:ha-entity"
  address = "light.porch_lantern" or "switch.fog_machine" (entity id; a
            ZHA/Z2M *group* entity is best for Zigbee — one groupcast per change)
  config  = {"ha_url", "token"}      merged in at runtime from the Home
                                      Assistant connection (or HA_URL/HA_TOKEN env)
            {"min_interval_ms": 250,  per-integration spacing
             "integration": "zha",    shared budget key
             "kind": "generic_switch"} on/off devices use hysteresis and a
                                      2 s minimum between switches

Zigbee meshes do not rate-limit themselves; one busy 80-device mesh stayed
reliable only with <= 2 in-flight commands at 250 ms spacing, so the
default spacing is 250 ms per integration, shared by all its entities.
"""

from __future__ import annotations

import json
import os
import sys
import urllib.request

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "..", "sdk", "python"))

from marquee_sdk import Command, OnOffGate, Plugin, RateLimiter, serve  # noqa: E402


def service_call(entity_id: str, cmd: Command) -> tuple[str, dict]:
    """Map a Marquee command to (service, data) for a light."""
    if cmd.kind == "blackout":
        return "turn_off", {"entity_id": entity_id}
    r, g, b = cmd.mean()
    level = cmd.level_pct()
    if level == 0:
        data = {"entity_id": entity_id}
        if cmd.transition_ms:
            data["transition"] = round(cmd.transition_ms / 1000, 2)
        return "turn_off", data
    # Normalise colour to full value; brightness carries the level.
    peak = max(r, g, b) or 1
    data = {
        "entity_id": entity_id,
        "rgb_color": [round(r * 255 / peak), round(g * 255 / peak), round(b * 255 / peak)],
        "brightness_pct": level,
    }
    if cmd.transition_ms:
        data["transition"] = round(cmd.transition_ms / 1000, 2)
    return "turn_on", data


class HaEntity(Plugin):
    name = "ha-entity"

    def __init__(self):
        self.devices: dict[str, dict] = {}
        self.limiters: dict[str, RateLimiter] = {}
        self.gate = OnOffGate()

    def open(self, device):
        self.devices[device["id"]] = device
        return {}

    def capabilities(self, device):
        return {"tier": "T3", "capabilities": [{"kind": "onoff"}, {"kind": "dimmer"}, {"kind": "rgb"}],
                "timing": {"transport_latency_ms": 400, "device_response_ms": 0, "jitter_ms_p95": 200,
                           "max_rate_hz": 1.0, "max_inflight": 1, "coalesce": True,
                           "native_transition": {"supported": True, "min_ms": 0, "max_ms": 60000}}}

    def _cfg(self, device_id):
        return (self.devices.get(device_id) or {}).get("config") or {}

    def apply(self, device_id, address, cmd):
        cfg = self._cfg(device_id)
        domain = address.split(".", 1)[0]
        if domain == "switch" or cfg.get("kind") in ("generic_switch", "plug", "relay"):
            on = self.gate.decide(device_id, cmd)
            if on is None:
                return
            self._call(cfg, domain, "turn_on" if on else "turn_off", {"entity_id": address})
            return
        service, data = service_call(address, cmd)
        self._call(cfg, "light", service, data)

    def _call(self, cfg, domain, service, data):
        base = cfg.get("ha_url", os.environ.get("HA_URL", "http://homeassistant:8123")).rstrip("/")
        token = cfg.get("token") or os.environ.get(cfg.get("token_env", "HA_TOKEN"), "")
        key = cfg.get("integration", "default")
        lim = self.limiters.setdefault(key, RateLimiter(cfg.get("min_interval_ms", 250) / 1000))
        lim.wait(key)
        req = urllib.request.Request(
            f"{base}/api/services/{domain}/{service}", data=json.dumps(data).encode(), method="POST",
            headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"})
        with urllib.request.urlopen(req, timeout=5) as resp:  # noqa: S310 - configured HA URL
            resp.read()


if __name__ == "__main__":
    serve(HaEntity())
