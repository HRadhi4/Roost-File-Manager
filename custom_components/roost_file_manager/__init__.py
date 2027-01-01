"""Roost File Manager: file work, storage sensors and file events for automations."""

from __future__ import annotations

from dataclasses import dataclass
from datetime import timedelta
import logging

import voluptuous as vol

from homeassistant.config_entries import ConfigEntry
from homeassistant.const import CONF_URL, Platform
from homeassistant.core import HomeAssistant, ServiceCall, ServiceResponse, SupportsResponse, callback
from homeassistant.exceptions import ConfigEntryAuthFailed, ConfigEntryNotReady, HomeAssistantError, ServiceValidationError
from homeassistant.helpers import config_validation as cv
from homeassistant.helpers.aiohttp_client import async_get_clientsession
from homeassistant.helpers.event import async_track_time_interval
from homeassistant.helpers.network import NoURLAvailableError, get_url
from homeassistant.helpers.service import async_register_admin_service
from homeassistant.helpers.update_coordinator import DataUpdateCoordinator, UpdateFailed

from .api import RoostAuthError, RoostClient, RoostError
from .cards import async_register as async_register_cards
from .const import CONF_KEY, DOMAIN, EVENT_INTERVAL, EVENT_PREFIX, EVENT_TYPES, SENSOR_INTERVAL

_LOGGER = logging.getLogger(__name__)
PLATFORMS = [Platform.SENSOR]
CONFIG_SCHEMA = cv.config_entry_only_config_schema(DOMAIN)


@dataclass
class RoostData:
    """What one connection to the App keeps."""

    client: RoostClient
    coordinator: DataUpdateCoordinator
    last_event: int | None = None


type RoostConfigEntry = ConfigEntry[RoostData]


async def async_setup(hass: HomeAssistant, config: dict) -> bool:
    """Register the actions once."""
    _register_services(hass)
    async_register_cards(hass)
    return True


def _own_address(hass: HomeAssistant) -> str | None:
    """Where TVs and speakers in this home reach Home Assistant."""
    try:
        return get_url(hass)
    except NoURLAvailableError:
        return None


def _outside_address(hass: HomeAssistant) -> str | None:
    """Where Home Assistant is reached from anywhere (Nabu Casa, or the address set in its Network settings)."""
    try:
        return get_url(hass, allow_internal=False, prefer_external=True)
    except NoURLAvailableError:
        return None


async def async_setup_entry(hass: HomeAssistant, entry: RoostConfigEntry) -> bool:
    """Connect to the App."""
    client = RoostClient(async_get_clientsession(hass), entry.data[CONF_URL], entry.data[CONF_KEY], lambda: _own_address(hass), lambda: _outside_address(hass))
    try:
        await client.info()
    except RoostAuthError as err:
        raise ConfigEntryAuthFailed(str(err)) from err
    except RoostError as err:
        raise ConfigEntryNotReady(str(err)) from err

    async def _update() -> dict:
        try:
            return await client.sensors()
        except RoostAuthError as err:
            raise ConfigEntryAuthFailed(str(err)) from err
        except RoostError as err:
            raise UpdateFailed(str(err)) from err

    coordinator = DataUpdateCoordinator(
        hass, _LOGGER, config_entry=entry, name=DOMAIN, update_method=_update, update_interval=timedelta(seconds=SENSOR_INTERVAL)
    )
    await coordinator.async_config_entry_first_refresh()
    data = RoostData(client, coordinator)
    entry.runtime_data = data

    # Start the event feed from now: older events are not replayed.
    try:
        data.last_event = (await client.events(None)).get("last", 0)
    except RoostError:
        data.last_event = None

    async def _poll_events(_now=None) -> None:
        try:
            if data.last_event is None:
                data.last_event = (await client.events(None)).get("last", 0)
                return
            res = await client.events(data.last_event)
        except RoostError as err:
            _LOGGER.debug("event check failed: %s", err)
            return
        for ev in res.get("events", []):
            kind = ev.get("type")
            if kind in EVENT_TYPES:
                hass.bus.async_fire(f"{EVENT_PREFIX}{kind}", {k: v for k, v in ev.items() if k not in ("type", "id")})
        data.last_event = res.get("last", data.last_event)

    entry.async_on_unload(async_track_time_interval(hass, _poll_events, timedelta(seconds=EVENT_INTERVAL)))
    await hass.config_entries.async_forward_entry_setups(entry, PLATFORMS)
    return True


async def async_unload_entry(hass: HomeAssistant, entry: RoostConfigEntry) -> bool:
    """Disconnect."""
    return await hass.config_entries.async_unload_platforms(entry, PLATFORMS)


# ---------- actions ----------

PATH = cv.string
PATHS = vol.All(cv.ensure_list, [cv.string])
CONFLICT = vol.In(["keep_both", "replace", "skip"])

SCHEMAS = {
    "copy": vol.Schema({vol.Required("source"): PATHS, vol.Required("destination"): PATH, vol.Optional("if_exists", default="keep_both"): CONFLICT}),
    "move": vol.Schema({vol.Required("source"): PATHS, vol.Required("destination"): PATH, vol.Optional("if_exists", default="keep_both"): CONFLICT}),
    "delete": vol.Schema({vol.Required("path"): PATHS}),
    "create_folder": vol.Schema({vol.Required("path"): PATH, vol.Required("name"): cv.string}),
    "rename": vol.Schema({vol.Required("path"): PATH, vol.Required("new_name"): cv.string}),
    "make_archive": vol.Schema(
        {
            vol.Required("source"): PATHS,
            vol.Required("destination"): PATH,
            vol.Required("name"): cv.string,
            vol.Optional("format", default="zip"): vol.In(["zip", "7z", "tar.gz"]),
        }
    ),
    "extract": vol.Schema({vol.Required("path"): PATH, vol.Required("destination"): PATH, vol.Optional("new_folder", default=True): cv.boolean}),
    "clean_folder": vol.Schema(
        {
            vol.Required("path"): PATH,
            vol.Optional("older_than_days"): vol.All(vol.Coerce(int), vol.Range(min=1, max=3650)),
            vol.Optional("keep_newest"): vol.All(vol.Coerce(int), vol.Range(min=1, max=100000)),
            vol.Optional("inside_folders", default=False): cv.boolean,
        }
    ),
    "run_rule": vol.Schema({vol.Required("rule"): cv.string}),
}


def _request(action: str, d: dict) -> tuple[str, dict]:
    """The App endpoint and body for an action."""
    if action in ("copy", "move"):
        return "transfer", {"op": action, "sources": d["source"], "dest": d["destination"], "conflict": d["if_exists"]}
    if action == "delete":
        return "delete", {"paths": d["path"]}
    if action == "create_folder":
        return "mkdir", {"path": d["path"], "name": d["name"]}
    if action == "rename":
        return "rename", {"path": d["path"], "name": d["new_name"]}
    if action == "make_archive":
        return "archive/create", {"paths": d["source"], "dest": d["destination"], "name": d["name"], "format": d["format"]}
    if action == "extract":
        return "archive/extract", {"path": d["path"], "dest": d["destination"], "new_folder": d["new_folder"]}
    if action == "clean_folder":
        if "older_than_days" not in d and "keep_newest" not in d:
            raise ServiceValidationError(translation_domain=DOMAIN, translation_key="clean_needs_limit")
        body = {"path": d["path"], "inside_folders": d["inside_folders"]}
        body.update({k: d[k] for k in ("older_than_days", "keep_newest") if k in d})
        return "svc/clean", body
    raise ServiceValidationError(f"Unknown action {action}")


@callback
def _register_services(hass: HomeAssistant) -> None:
    async def handle(call: ServiceCall) -> ServiceResponse:
        entries = hass.config_entries.async_loaded_entries(DOMAIN)
        if not entries:
            raise ServiceValidationError(translation_domain=DOMAIN, translation_key="not_connected")
        data: RoostData = entries[0].runtime_data
        if call.service == "run_rule":
            rule = call.data["rule"]
            rules = (data.coordinator.data or {}).get("rules", [])
            found = next((r for r in rules if r["id"] == rule or r["name"].casefold() == rule.casefold()), None)
            if not found:
                raise ServiceValidationError(translation_domain=DOMAIN, translation_key="no_rule", translation_placeholders={"rule": rule})
            path, body = f"rules/{found['id']}/run", {}
        else:
            path, body = _request(call.service, dict(call.data))
        try:
            res = await data.client.post(path, body)
        except RoostError as err:
            raise HomeAssistantError(str(err)) from err
        return res if call.return_response else None

    # The App does this work as an admin, so only admins may ask for it. Automations carry no person and keep working.
    for name, schema in SCHEMAS.items():
        async_register_admin_service(hass, DOMAIN, name, handle, schema=schema, supports_response=SupportsResponse.OPTIONAL)
