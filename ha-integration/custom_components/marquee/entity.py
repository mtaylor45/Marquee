from homeassistant.helpers.device_registry import DeviceInfo
from homeassistant.helpers.update_coordinator import CoordinatorEntity

from .const import DOMAIN


class MarqueeEntity(CoordinatorEntity):
    _attr_has_entity_name = True

    def __init__(self, coord, entry, key: str):
        super().__init__(coord)
        self._entry = entry
        self._attr_unique_id = f"{entry.entry_id}_{key}"
        self._attr_device_info = DeviceInfo(identifiers={(DOMAIN, entry.entry_id)}, name="Marquee", manufacturer="Marquee", model="Show server")

    @property
    def status(self) -> dict:
        return (self.coordinator.data or {}).get("status", {})
