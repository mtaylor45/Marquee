from homeassistant.components.media_player import MediaPlayerEntity, MediaPlayerEntityFeature, MediaPlayerState

from .const import DOMAIN
from .entity import MarqueeEntity


async def async_setup_entry(hass, entry, add):
    add([MarqueeShow(hass.data[DOMAIN][entry.entry_id], entry)])


class MarqueeShow(MarqueeEntity, MediaPlayerEntity):
    _attr_name = None
    _attr_supported_features = MediaPlayerEntityFeature.PLAY | MediaPlayerEntityFeature.STOP | MediaPlayerEntityFeature.SELECT_SOURCE

    def __init__(self, coord, entry):
        super().__init__(coord, entry, "show")

    @property
    def state(self):
        return MediaPlayerState.PLAYING if self.status.get("state") == "playing" else MediaPlayerState.IDLE

    @property
    def media_title(self):
        return self.status.get("sequence")

    @property
    def media_position(self):
        return (self.status.get("position_ms") or 0) / 1000

    @property
    def media_duration(self):
        return (self.status.get("duration_ms") or 0) / 1000

    @property
    def source_list(self):
        return self.coordinator.data.get("sequences", [])

    @property
    def source(self):
        return self.status.get("sequence")

    async def async_select_source(self, source):
        await self.coordinator.client.play(source, self.coordinator.show_player)
        await self.coordinator.async_request_refresh()

    async def async_media_play(self):
        seqs = self.source_list
        if seqs:
            await self.coordinator.client.play(self.status.get("sequence") or seqs[0], self.coordinator.show_player)
        await self.coordinator.async_request_refresh()

    async def async_media_stop(self):
        await self.coordinator.client.stop()
        await self.coordinator.async_request_refresh()
