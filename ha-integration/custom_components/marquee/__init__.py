"""Marquee light show server integration.

Entities: media_player (now playing, play/stop), select (sequence, playlist),
switch (scheduled shows on/off), number (master brightness), sensors
(now playing, next schedule) and an emergency-stop button.
"""

from __future__ import annotations

from datetime import timedelta
import logging

from homeassistant.config_entries import ConfigEntry
from homeassistant.core import HomeAssistant
from homeassistant.helpers.aiohttp_client import async_get_clientsession
from homeassistant.helpers.update_coordinator import DataUpdateCoordinator, UpdateFailed

from .api import MarqueeClient, MarqueeError
from .const import CONF_TOKEN, CONF_URL, DOMAIN, PLATFORMS

_LOGGER = logging.getLogger(__name__)


class MarqueeCoordinator(DataUpdateCoordinator[dict]):
    def __init__(self, hass: HomeAssistant, client: MarqueeClient):
        super().__init__(hass, _LOGGER, name=DOMAIN, update_interval=timedelta(seconds=2))
        self.client = client
        self._slow_tick = 0
        self._slow: dict = {}

    async def _async_update_data(self) -> dict:
        try:
            status = await self.client.status()
            # Content lists change rarely: refresh every ~30 s.
            if self._slow_tick % 15 == 0:
                self._slow = {
                    "sequences": await self.client.sequences(),
                    "playlists": await self.client.playlists(),
                    "schedules": await self.client.schedules(),
                    "settings": await self.client.settings(),
                }
            self._slow_tick += 1
            return {"status": status["engine"], **self._slow}
        except MarqueeError as e:
            raise UpdateFailed(str(e)) from e

    @property
    def show_player(self) -> str | None:
        """Music Assistant player that scheduled shows use, if set in Marquee."""
        ma = (self._slow.get("settings") or {}).get("music_assistant") or {}
        return ma.get("player_id")

    async def refresh_slow(self) -> None:
        self._slow_tick = 0
        await self.async_request_refresh()


async def async_setup_entry(hass: HomeAssistant, entry: ConfigEntry) -> bool:
    client = MarqueeClient(async_get_clientsession(hass), entry.data[CONF_URL], entry.data.get(CONF_TOKEN))
    coord = MarqueeCoordinator(hass, client)
    await coord.async_config_entry_first_refresh()
    hass.data.setdefault(DOMAIN, {})[entry.entry_id] = coord
    await hass.config_entries.async_forward_entry_setups(entry, PLATFORMS)
    return True


async def async_unload_entry(hass: HomeAssistant, entry: ConfigEntry) -> bool:
    ok = await hass.config_entries.async_unload_platforms(entry, PLATFORMS)
    if ok:
        hass.data[DOMAIN].pop(entry.entry_id)
    return ok
