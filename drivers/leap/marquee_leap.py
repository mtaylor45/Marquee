#!/usr/bin/env python3
"""Marquee driver: Lutron Caséta via LEAP (T4, scene-grade).

LEAP is JSON over TLS on :8081. Pairing needs the small button on the back
of the Smart Bridge and produces a client certificate; this plugin uses
``pylutron-caseta`` (``pip install pylutron-caseta``) for pairing and control.

Connection (stored by Marquee in connections.json and merged into each
device's config at runtime): ``{"bridge": ip, "ca": pem, "cert": pem, "key": pem}``.

Device address: ``device/<id>`` (from discovery) or ``zone/<n>``.
``config.kind``: ``plug``/``generic_switch`` → on/off with hysteresis and a
2 s minimum between switches; ``dimmer`` → level with native fade.

Users report 1–2 s event-to-action delays through integrations, so the
catalog profile assumes 1.5 s latency (the scheduler sends early).
Smart Bridge 2 allows 9 concurrent LEAP connections, so Marquee and Home
Assistant can both be connected.
"""

from __future__ import annotations

import asyncio
import os
import sys
import tempfile
import threading
from datetime import timedelta

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "..", "sdk", "python"))

from marquee_sdk import Command, OnOffGate, Plugin, serve  # noqa: E402

SWITCH_KINDS = {"plug", "generic_switch", "relay"}


def target_of(address: str) -> tuple[str, str]:
    kind, _, ident = address.removeprefix("leap:").partition("/")
    if kind not in ("zone", "device") or not ident:
        raise ValueError(f"bad LEAP address {address!r}")
    return kind, ident


def level_and_fade(cmd: Command) -> tuple[int, float]:
    fade = (cmd.transition_ms or 0) / 1000
    return (0 if cmd.kind == "blackout" else cmd.level_pct()), fade


def write_certs(conn: dict) -> tuple[str, str, str]:
    """Write PEMs from the connection to private temp files → (key, cert, ca) paths."""
    d = tempfile.mkdtemp(prefix="marquee-leap-")
    paths = []
    for name in ("key", "cert", "ca"):
        p = os.path.join(d, f"{name}.pem")
        with open(os.open(p, os.O_WRONLY | os.O_CREAT, 0o600), "w") as f:
            f.write(conn[name])
        paths.append(p)
    return paths[0], paths[1], paths[2]


class Leap(Plugin):
    name = "leap"

    def __init__(self):
        self.bridges = {}
        self.loop = asyncio.new_event_loop()
        threading.Thread(target=self.loop.run_forever, daemon=True).start()
        self.devices = {}
        self.gate = OnOffGate()

    def _run(self, coro, timeout=15):
        return asyncio.run_coroutine_threadsafe(coro, self.loop).result(timeout)

    # -- pairing and discovery (called by the server's ecosystem layer) --

    def pair(self, device, params):
        try:
            from pylutron_caseta.pairing import async_pair  # type: ignore
        except ImportError as e:
            raise RuntimeError("pylutron-caseta is not installed in the plugin's environment") from e
        assets = self._run(async_pair(params["bridge"]), timeout=190)
        return {"ca": assets["ca"], "cert": assets["cert"], "key": assets["key"]}

    def rpc_list_devices(self, params):
        br = self._bridge(params["connection"])
        out = []
        for dev_id, d in br.get_devices().items():
            if dev_id == "1":  # the bridge itself
                continue
            out.append({"device_id": dev_id, "name": d.get("name", dev_id), "type": d.get("type", ""), "zone": d.get("zone")})
        return out

    # -- control --

    def _bridge(self, conn):
        key = conn["bridge"]
        if key not in self.bridges:
            try:
                from pylutron_caseta.smartbridge import Smartbridge  # type: ignore
            except ImportError as e:
                raise RuntimeError("pylutron-caseta is not installed in the plugin's environment") from e
            keyfile, certfile, ca = write_certs(conn)
            br = Smartbridge.create_tls(conn["bridge"], keyfile, certfile, ca)
            self._run(br.connect())
            self.bridges[key] = br
        return self.bridges[key]

    def capabilities(self, device):
        return {"tier": "T4"}

    def open(self, device):
        self.devices[device["id"]] = device
        self._bridge(device.get("config") or {})
        return {}

    def apply(self, device_id, address, cmd):
        dev = self.devices.get(device_id) or {}
        cfg = dev.get("config") or {}
        br = self._bridge(cfg)
        kind, ident = target_of(address)
        if cfg.get("kind") in SWITCH_KINDS:
            on = self.gate.decide(device_id, cmd)
            if on is None:
                return
            if kind == "device":
                self._run(br.turn_on(ident) if on else br.turn_off(ident))
            else:
                self._zone_level(br, ident, 100 if on else 0)
            return
        level, fade = level_and_fade(cmd)
        if kind == "device":
            self._run(br.set_value(ident, level, fade_time=timedelta(seconds=fade) if fade else None))
        else:
            self._zone_level(br, ident, level)

    def _zone_level(self, br, zone, level):
        self._run(br._request("CreateRequest", f"/zone/{zone}/commandprocessor",
                              {"Command": {"CommandType": "GoToLevel", "Parameter": [{"Type": "Level", "Value": level}]}}))

    def close(self, device):
        self.devices.pop(device["id"], None)
        return {}


if __name__ == "__main__":
    serve(Leap())
