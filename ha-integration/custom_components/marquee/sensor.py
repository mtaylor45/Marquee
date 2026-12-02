from homeassistant.components.sensor import SensorEntity

from .const import DOMAIN
from .entity import MarqueeEntity


async def async_setup_entry(hass, entry, add):
    c = hass.data[DOMAIN][entry.entry_id]
    add([NowPlaying(c, entry), NextSchedule(c, entry)])


class NowPlaying(MarqueeEntity, SensorEntity):
    _attr_translation_key = "now_playing"

    def __init__(self, c, e):
        super().__init__(c, e, "now_playing")

    @property
    def native_value(self):
        return self.status.get("sequence") if self.status.get("state") == "playing" else "idle"

    @property
    def extra_state_attributes(self):
        return {"position_ms": self.status.get("position_ms"), "errors": self.status.get("errors", [])[-5:]}


class NextSchedule(MarqueeEntity, SensorEntity):
    _attr_translation_key = "next_schedule"

    def __init__(self, c, e):
        super().__init__(c, e, "next_schedule")

    @property
    def native_value(self):
        enabled = [s for s in self.coordinator.data.get("schedules", []) if s.get("enabled")]
        if not enabled:
            return "none"
        s = max(enabled, key=lambda x: x.get("priority", 0))
        a = s["start"]
        when = a.get("hhmm") or f"{a['kind']} {a.get('offset_min', 0):+d} min"
        return f"{s['playlist']} at {when}"
