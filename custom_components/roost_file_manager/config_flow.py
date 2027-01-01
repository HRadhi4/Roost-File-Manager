"""Connect Roost File Manager: found by itself as a Home Assistant App, or by address and key."""

from __future__ import annotations

from collections.abc import Mapping
from typing import Any

import voluptuous as vol

from homeassistant.config_entries import ConfigFlow, ConfigFlowResult
from homeassistant.const import CONF_URL
from homeassistant.helpers.aiohttp_client import async_get_clientsession
from homeassistant.helpers.selector import TextSelector, TextSelectorConfig, TextSelectorType
from homeassistant.helpers.service_info.hassio import HassioServiceInfo

from .api import RoostAuthError, RoostClient, RoostError
from .const import CONF_KEY, DOMAIN

# The key is a secret: it shows as dots while it is typed.
KEY_FIELD = TextSelector(TextSelectorConfig(type=TextSelectorType.PASSWORD))


class RoostConfigFlow(ConfigFlow, domain=DOMAIN):
    """Set up the connection."""

    VERSION = 1

    def __init__(self) -> None:
        self._found: dict[str, str] = {}

    async def _check(self, url: str, key: str) -> str | None:
        try:
            await RoostClient(async_get_clientsession(self.hass), url, key).info()
        except RoostAuthError:
            return "invalid_auth"
        except RoostError:
            return "cannot_connect"
        return None

    async def async_step_hassio(self, discovery_info: HassioServiceInfo) -> ConfigFlowResult:
        """The App told Home Assistant it is here."""
        cfg = discovery_info.config
        url = f"http://{cfg['host']}:{cfg['port']}"
        await self.async_set_unique_id(DOMAIN)
        # A new key or address from the App replaces the old one.
        self._abort_if_unique_id_configured(updates={CONF_URL: url, CONF_KEY: cfg["token"]})
        self._found = {CONF_URL: url, CONF_KEY: cfg["token"]}
        # The name shown on the Discovered card.
        self.context["title_placeholders"] = {"name": "Roost File Manager"}
        return await self.async_step_hassio_confirm()

    async def async_step_hassio_confirm(self, user_input: dict[str, Any] | None = None) -> ConfigFlowResult:
        errors: dict[str, str] = {}
        if user_input is not None:
            err = await self._check(self._found[CONF_URL], self._found[CONF_KEY])
            if err is None:
                return self.async_create_entry(title="Roost File Manager", data=self._found)
            errors["base"] = err
        return self.async_show_form(step_id="hassio_confirm", errors=errors)

    async def async_step_user(self, user_input: dict[str, Any] | None = None) -> ConfigFlowResult:
        """Connect by hand: the App's address and the key from its Settings."""
        await self.async_set_unique_id(DOMAIN)
        self._abort_if_unique_id_configured()
        errors: dict[str, str] = {}
        if user_input is not None:
            url = user_input[CONF_URL].strip().rstrip("/")
            key = user_input[CONF_KEY].strip()
            err = await self._check(url, key)
            if err is None:
                return self.async_create_entry(title="Roost File Manager", data={CONF_URL: url, CONF_KEY: key})
            errors["base"] = err
        schema = vol.Schema({vol.Required(CONF_URL, default=(user_input or {}).get(CONF_URL, "http://")): str, vol.Required(CONF_KEY): KEY_FIELD})
        return self.async_show_form(step_id="user", data_schema=schema, errors=errors)

    async def async_step_reauth(self, entry_data: Mapping[str, Any]) -> ConfigFlowResult:
        """The key stopped working (a new one was made in the App)."""
        return await self.async_step_reauth_confirm()

    async def async_step_reauth_confirm(self, user_input: dict[str, Any] | None = None) -> ConfigFlowResult:
        entry = self._get_reauth_entry()
        errors: dict[str, str] = {}
        if user_input is not None:
            key = user_input[CONF_KEY].strip()
            err = await self._check(entry.data[CONF_URL], key)
            if err is None:
                return self.async_update_reload_and_abort(entry, data_updates={CONF_KEY: key})
            errors["base"] = err
        return self.async_show_form(step_id="reauth_confirm", data_schema=vol.Schema({vol.Required(CONF_KEY): KEY_FIELD}), errors=errors)
