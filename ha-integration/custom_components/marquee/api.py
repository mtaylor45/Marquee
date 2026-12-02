"""Async client for the Marquee REST API (aiohttp, provided by Home Assistant)."""

from __future__ import annotations

from typing import Any

import aiohttp


class MarqueeError(Exception):
    pass


class MarqueeClient:
    def __init__(self, session: aiohttp.ClientSession, url: str, token: str | None = None):
        self._s = session
        self._url = url.rstrip("/")
        self._headers = {"Authorization": f"Bearer {token}"} if token else {}

    async def _req(self, method: str, path: str, json: Any = None) -> Any:
        try:
            async with self._s.request(method, f"{self._url}{path}", json=json, headers=self._headers, timeout=aiohttp.ClientTimeout(total=10)) as r:
                data = await r.json(content_type=None)
                if r.status >= 400:
                    raise MarqueeError((data or {}).get("error", f"HTTP {r.status}"))
                return data
        except aiohttp.ClientError as e:
            raise MarqueeError(str(e)) from e

    async def health(self) -> dict:
        return await self._req("GET", "/api/health")

    async def status(self) -> dict:
        return await self._req("GET", "/api/status")

    async def sequences(self) -> list[str]:
        return await self._req("GET", "/api/sequences")

    async def playlists(self) -> list[dict]:
        return await self._req("GET", "/api/playlists")

    async def schedules(self) -> list[dict]:
        return await self._req("GET", "/api/schedules")

    async def save_schedules(self, s: list[dict]) -> None:
        await self._req("PUT", "/api/schedules", s)

    async def settings(self) -> dict:
        return await self._req("GET", "/api/settings")

    async def save_settings(self, s: dict) -> None:
        await self._req("PUT", "/api/settings", s)

    async def play(self, sequence: str, player: str | None = None) -> None:
        """Start a sequence; with a Music Assistant player, in show mode (with its song)."""
        await self._req("POST", "/api/play", {"sequence": sequence, "player": player})

    async def stop(self) -> None:
        await self._req("POST", "/api/stop", {})

    async def blackout(self) -> None:
        await self._req("POST", "/api/blackout", {})
