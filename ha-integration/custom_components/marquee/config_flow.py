from __future__ import annotations

import voluptuous as vol

from homeassistant import config_entries
from homeassistant.helpers.aiohttp_client import async_get_clientsession

from .api import MarqueeClient, MarqueeError
from .const import CONF_TOKEN, CONF_URL, DOMAIN


class MarqueeConfigFlow(config_entries.ConfigFlow, domain=DOMAIN):
    VERSION = 1

    async def async_step_user(self, user_input=None):
        errors = {}
        if user_input is not None:
            client = MarqueeClient(async_get_clientsession(self.hass), user_input[CONF_URL], user_input.get(CONF_TOKEN))
            try:
                await client.health()
                await client.status()
            except MarqueeError:
                errors["base"] = "cannot_connect"
            else:
                await self.async_set_unique_id(user_input[CONF_URL].rstrip("/"))
                self._abort_if_unique_id_configured()
                return self.async_create_entry(title="Marquee", data=user_input)
        schema = vol.Schema({vol.Required(CONF_URL, default="http://marquee:8070"): str, vol.Optional(CONF_TOKEN): str})
        return self.async_show_form(step_id="user", data_schema=schema, errors=errors)
