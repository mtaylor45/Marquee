"""Marquee plugin SDK (Python). See docs/plugin-sdk.md.

Subclass :class:`Plugin`, implement :meth:`describe` and :meth:`apply`
(plus whatever else your driver supports), then call :func:`serve`.
``apply`` runs on a worker thread with latest-wins coalescing per device,
so a slow device never blocks the protocol loop.
"""

from __future__ import annotations

import json
import sys
import threading
import time
from dataclasses import dataclass
from typing import Any, Callable, Optional

__all__ = ["Plugin", "Command", "RateLimiter", "OnOffGate", "serve", "handle_line"]


@dataclass
class Command:
    kind: str
    cells: list[tuple[int, int, int]]
    transition_ms: int = 0
    level: Optional[int] = None
    preset: Optional[int] = None
    color: Optional[tuple[int, int, int]] = None

    @classmethod
    def from_json(cls, d: dict) -> "Command":
        rgb = lambda c: (int(c["r"]), int(c["g"]), int(c["b"]))  # noqa: E731
        cells = [rgb(c) for c in d.get("cells", [])]
        color = rgb(d["color"]) if d.get("color") else None
        return cls(kind=d["kind"], cells=cells, transition_ms=int(d.get("transition_ms", 0)),
                   level=d.get("level"), preset=d.get("preset"), color=color)

    def mean(self) -> tuple[int, int, int]:
        """Single colour for whole-light devices (cue colour scaled by level)."""
        if self.kind == "blackout":
            return (0, 0, 0)
        if self.kind == "cue":
            k = (self.level or 0) / 100.0
            c = self.color or (255, 255, 255)
            return tuple(round(x * k) for x in c)  # type: ignore[return-value]
        if not self.cells:
            return (0, 0, 0)
        n = len(self.cells)
        return tuple(sum(c[i] for c in self.cells) // n for i in range(3))  # type: ignore[return-value]

    def level_pct(self) -> int:
        """Dimmer level 0..100 for single-channel devices."""
        if self.kind == "cue":
            return int(self.level or 0)
        r, g, b = self.mean()
        return round(max(r, g, b) * 100 / 255)


class RateLimiter:
    """Minimum spacing between sends (e.g. 250 ms for a busy Zigbee mesh)."""

    def __init__(self, min_interval_s: float):
        self.min_interval_s = min_interval_s
        self._last: dict[str, float] = {}

    def wait(self, key: str) -> None:
        last = self._last.get(key, 0.0)
        delay = last + self.min_interval_s - time.monotonic()
        if delay > 0:
            time.sleep(delay)
        self._last[key] = time.monotonic()


class OnOffGate:
    """Turns levels into on/off for plugs, relays and switches.

    Hysteresis (on at ``on_at`` %, off below ``off_at`` %) stops flicker
    around a threshold, and ``min_interval_s`` spares mechanical relays:
    a change that comes too soon waits until the interval has passed.
    """

    def __init__(self, on_at: int = 30, off_at: int = 15, min_interval_s: float = 2.0, clock=time.monotonic, sleep=time.sleep):
        self.on_at, self.off_at, self.min_interval_s = on_at, off_at, min_interval_s
        self.state: dict[str, bool] = {}
        self.changed_at: dict[str, float] = {}
        self.clock, self.sleep = clock, sleep

    def decide(self, key: str, cmd: "Command") -> Optional[bool]:
        """New state to send, or None when nothing should change."""
        level = 0 if cmd.kind == "blackout" else cmd.level_pct()
        cur = self.state.get(key)
        if cur is None:
            want = level >= self.on_at
        elif cur:
            want = level >= self.off_at
        else:
            want = level >= self.on_at
        if want == cur:
            return None
        if cmd.kind != "blackout" and key in self.changed_at:
            wait = self.changed_at[key] + self.min_interval_s - self.clock()
            if wait > 0:
                self.sleep(wait)
        self.state[key] = want
        self.changed_at[key] = self.clock()
        return want


class Plugin:
    name = "plugin"
    version = "0.1.0"

    def describe(self) -> dict:
        return {"name": self.name, "version": self.version}

    def apply(self, device_id: str, address: str, cmd: Command) -> None:
        raise NotImplementedError

    def discover(self, timeout_ms: int) -> list:
        return []

    def pair(self, device: dict, params: dict) -> dict:
        raise RuntimeError("pairing not supported")

    def capabilities(self, device: dict) -> dict:
        return {}

    def open(self, device: dict) -> dict:
        return {}

    def close(self, device: dict) -> dict:
        return {}

    def snapshot(self, device: dict) -> Any:
        return None

    def restore(self, device: dict, state: Any) -> dict:
        return {}

    def health(self, device: Optional[dict]) -> dict:
        return {"ok": True}

    def measure(self, device: dict, pattern: Any) -> dict:
        raise RuntimeError("measure not supported")


class _Applier:
    """Latest-wins per device: newer commands replace undelivered ones."""

    def __init__(self, plugin: Plugin, emit: Callable[[dict], None]):
        self.plugin = plugin
        self.emit = emit
        self.pending: dict[str, tuple[str, Command]] = {}
        self.cv = threading.Condition()
        threading.Thread(target=self._run, daemon=True).start()

    def submit(self, device_id: str, address: str, cmd: Command) -> None:
        with self.cv:
            self.pending[device_id] = (address, cmd)
            self.cv.notify()

    def _run(self) -> None:
        while True:
            with self.cv:
                while not self.pending:
                    self.cv.wait()
                device_id = next(iter(self.pending))
                address, cmd = self.pending.pop(device_id)
            try:
                self.plugin.apply(device_id, address, cmd)
                self.emit({"jsonrpc": "2.0", "method": "event",
                           "params": {"type": "sent", "device_id": device_id,
                                      "at_ms": time.monotonic() * 1000}})
            except Exception as e:  # noqa: BLE001 - report, never die
                print(f"apply {device_id} failed: {e}", file=sys.stderr)


def handle_line(plugin: Plugin, line: str, applier: Optional[_Applier] = None) -> Optional[dict]:
    try:
        req = json.loads(line)
    except ValueError as e:
        return {"jsonrpc": "2.0", "id": None, "error": {"code": -32700, "message": str(e)}}
    rid = req.get("id")
    method = req.get("method", "")
    p = req.get("params") or {}
    dev = p.get("device")
    try:
        if method == "apply":
            cmd = Command.from_json(p["command"])
            if applier:
                applier.submit(p.get("device_id", ""), p.get("address", ""), cmd)
            else:
                plugin.apply(p.get("device_id", ""), p.get("address", ""), cmd)
            result: Any = None
        elif method == "describe":
            result = plugin.describe()
        elif method == "discover":
            result = plugin.discover(int(p.get("timeout_ms", 3000)))
        elif method == "pair":
            result = plugin.pair(dev, p.get("params") or {})
        elif method in ("capabilities", "open", "close", "snapshot"):
            result = getattr(plugin, method)(dev)
        elif method == "restore":
            result = plugin.restore(dev, p.get("state"))
        elif method == "health":
            result = plugin.health(dev)
        elif method == "measure":
            result = plugin.measure(dev, p.get("pattern"))
        elif hasattr(plugin, "rpc_" + method.replace("/", "_")):
            # Plugin-specific methods, e.g. `list_devices` → rpc_list_devices(params).
            result = getattr(plugin, "rpc_" + method.replace("/", "_"))(p)
        else:
            raise LookupError(f"method not found: {method}")
    except Exception as e:  # noqa: BLE001
        if rid is None:
            print(f"{method} failed: {e}", file=sys.stderr)
            return None
        return {"jsonrpc": "2.0", "id": rid, "error": {"code": -32000, "message": str(e)}}
    if rid is None:
        return None
    return {"jsonrpc": "2.0", "id": rid, "result": result}


def serve(plugin: Plugin, stdin=None, stdout=None) -> None:
    stdin = stdin or sys.stdin
    stdout = stdout or sys.stdout
    lock = threading.Lock()

    def emit(msg: dict) -> None:
        with lock:
            stdout.write(json.dumps(msg) + "\n")
            stdout.flush()

    applier = _Applier(plugin, emit)
    for line in stdin:
        if not line.strip():
            continue
        resp = handle_line(plugin, line, applier)
        if resp is not None:
            emit(resp)
