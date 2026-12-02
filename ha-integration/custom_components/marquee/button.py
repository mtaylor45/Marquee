from homeassistant.components.button import ButtonEntity

from .const import DOMAIN
from .entity import MarqueeEntity


async def async_setup_entry(hass, entry, add):
    add([EmergencyStop(hass.data[DOMAIN][entry.entry_id], entry)])


class EmergencyStop(MarqueeEntity, ButtonEntity):
    """Stop the show and black out every light immediately."""

    _attr_translation_key = "emergency_stop"

    def __init__(self, c, e):
        super().__init__(c, e, "emergency_stop")

    async def async_press(self):
        await self.coordinator.client.blackout()
        await self.coordinator.async_request_refresh()
