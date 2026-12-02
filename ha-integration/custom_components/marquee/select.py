from homeassistant.components.select import SelectEntity

from .const import DOMAIN
from .entity import MarqueeEntity


async def async_setup_entry(hass, entry, add):
    c = hass.data[DOMAIN][entry.entry_id]
    add([SequenceSelect(c, entry), PlaylistSelect(c, entry)])


class SequenceSelect(MarqueeEntity, SelectEntity):
    _attr_translation_key = "sequence"

    def __init__(self, c, e):
        super().__init__(c, e, "sequence")

    @property
    def options(self):
        return self.coordinator.data.get("sequences", []) or ["(none)"]

    @property
    def current_option(self):
        return self.status.get("sequence")

    async def async_select_option(self, option):
        await self.coordinator.client.play(option, self.coordinator.show_player)
        await self.coordinator.async_request_refresh()


class PlaylistSelect(MarqueeEntity, SelectEntity):
    """Which playlist the scheduled shows use."""

    _attr_translation_key = "playlist"

    def __init__(self, c, e):
        super().__init__(c, e, "playlist")

    @property
    def options(self):
        return [p["id"] for p in self.coordinator.data.get("playlists", [])] or ["(none)"]

    @property
    def current_option(self):
        s = self.coordinator.data.get("schedules", [])
        return s[0]["playlist"] if s else None

    async def async_select_option(self, option):
        scheds = self.coordinator.data.get("schedules", [])
        for s in scheds:
            s["playlist"] = option
        await self.coordinator.client.save_schedules(scheds)
        await self.coordinator.refresh_slow()
