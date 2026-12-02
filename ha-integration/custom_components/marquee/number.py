from homeassistant.components.number import NumberEntity, NumberMode
from homeassistant.const import PERCENTAGE

from .const import DOMAIN
from .entity import MarqueeEntity


async def async_setup_entry(hass, entry, add):
    add([MasterBrightness(hass.data[DOMAIN][entry.entry_id], entry)])


class MasterBrightness(MarqueeEntity, NumberEntity):
    """Global dimmer applied when the next sequence starts."""

    _attr_translation_key = "master_brightness"
    _attr_native_min_value = 0
    _attr_native_max_value = 100
    _attr_native_step = 5
    _attr_native_unit_of_measurement = PERCENTAGE
    _attr_mode = NumberMode.SLIDER

    def __init__(self, c, e):
        super().__init__(c, e, "master_brightness")

    @property
    def native_value(self):
        return round(100 * self.coordinator.data.get("settings", {}).get("master_brightness", 1.0))

    async def async_set_native_value(self, value):
        s = dict(self.coordinator.data.get("settings", {}))
        s["master_brightness"] = value / 100
        await self.coordinator.client.save_settings(s)
        await self.coordinator.refresh_slow()
