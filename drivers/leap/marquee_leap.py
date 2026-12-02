#!/usr/bin/env python3
"""Marquee driver: Lutron Caséta via LEAP (T4 scene-grade).

LEAP is JSON over TLS on :8081 (mDNS ``_lutron._tcp``). Pairing needs the
bridge's link button and produces a client certificate; this plugin uses
``pylutron-caseta`` for both when installed (``pip install pylutron-caseta``).

Device:
  driver  = "plugin:leap"
  address = "leap:zone/<n>" or "leap:device/<n>"
  config  = {"bridge": "192.168.40.5", "keyfile": "/data/caseta.key",
             "certfile": "/data/caseta.crt", "ca_certs": "/data/caseta-bridge.crt"}

Users report 1–2 s event-to-action delays through integrations, so the
default profile assumes 1.5 s latency (the scheduler sends early) and
<= 0.5 changes/s. Smart Bridge 2 allows 9 concurrent LEAP connections, so
Marquee and Home Assistant can both be connected.
"""

from __future__ import annotations

import asyncio
import os
import sys
import threading

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "..", "sdk", "python"))

from marquee_sdk import Command, Plugin, serve  # noqa: E402


def target_of(address: str) -> tuple[str, str]:
    kind, _, ident = address.removeprefix("leap:").partition("/")
    if kind not in ("zone", "device") or not ident:
        raise ValueError(f"bad LEAP address {address!r}")
    return kind, ident


def level_and_fade(cmd: Command) -> tuple[int, float]:
    fade = (cmd.transition_ms or 0) / 1000
    return (0 if cmd.kind == "blackout" else cmd.level_pct()), fade


class Leap(Plugin):
    name = "leap"

    def __init__(self):
        self.bridges = {}
        self.loop = asyncio.new_event_loop()
        threading.Thread(target=self.loop.run_forever, daemon=True).start()
        self.devices = {}

    def capabilities(self, device):
        return {"tier": "T4", "capabilities": [{"kind": "onoff"}, {"kind": "dimmer"}],
                "timing": {"transport_latency_ms": 1500, "device_response_ms": 0, "jitter_ms_p95": 500,
                           "max_rate_hz": 0.5, "max_inflight": 1, "coalesce": True,
                           "native_transition": {"supported": True, "min_ms": 0, "max_ms": 60000}}}

    def _bridge(self, cfg):
        key = cfg["bridge"]
        if key not in self.bridges:
            try:
                from pylutron_caseta.smartbridge import Smartbridge  # type: ignore
            except ImportError as e:
                raise RuntimeError("pylutron-caseta is not installed") from e
            br = Smartbridge.create_tls(cfg["bridge"], cfg["keyfile"], cfg["certfile"], cfg["ca_certs"])
            asyncio.run_coroutine_threadsafe(br.connect(), self.loop).result(15)
            self.bridges[key] = br
        return self.bridges[key]

    def open(self, device):
        self.devices[device["id"]] = device
        self._bridge(device.get("config") or {})
        return {}

    def apply(self, device_id, address, cmd):
        cfg = (self.devices.get(device_id) or {}).get("config") or {}
        br = self._bridge(cfg)
        kind, ident = target_of(address)
        level, fade = level_and_fade(cmd)
        if kind == "device":
            # pylutron-caseta addresses dimmers by device id.
            from datetime import timedelta
            coro = br.set_value(ident, level, fade_time=timedelta(seconds=fade) if fade else None)
        else:
            coro = br._request("CreateRequest", f"/zone/{ident}/commandprocessor",
                               {"Command": {"CommandType": "GoToLevel",
                                            "Parameter": [{"Type": "Level", "Value": level}]}})
        asyncio.run_coroutine_threadsafe(coro, self.loop).result(10)

    def close(self, device):
        self.devices.pop(device["id"], None)
        return {}


if __name__ == "__main__":
    serve(Leap())
