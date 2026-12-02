from homeassistant.components.switch import SwitchEntity

from .const import DOMAIN
from .entity import MarqueeEntity


async def async_setup_entry(hass, entry, add):
    add([ShowMode(hass.data[DOMAIN][entry.entry_id], entry)])


class ShowMode(MarqueeEntity, SwitchEntity):
    """On: scheduled shows run. Off: schedules disabled (manual only)."""

    _attr_translation_key = "show_mode"

    def __init__(self, c, e):
        super().__init__(c, e, "show_mode")

    @property
    def is_on(self):
        return any(s.get("enabled") for s in self.coordinator.data.get("schedules", []))

    async def _set(self, on: bool):
        scheds = self.coordinator.data.get("schedules", [])
        for s in scheds:
            s["enabled"] = on
        await self.coordinator.client.save_schedules(scheds)
        if not on:
            await self.coordinator.client.stop()
        await self.coordinator.refresh_slow()

    async def async_turn_on(self, **kw):
        await self._set(True)

    async def async_turn_off(self, **kw):
        await self._set(False)
