"""Folders, newest pictures and albums for dashboard cards (Roost Cards).

Every answer is for the person who is looking: the App applies its own access rules to them. Pictures get a short-lived
signed address, so nothing opens without being signed in to Home Assistant.
"""

from __future__ import annotations

from datetime import timedelta
import re
from typing import Any
from urllib.parse import urlencode

from aiohttp import ClientError, web
import voluptuous as vol

from homeassistant.components import websocket_api
from homeassistant.components.http import KEY_HASS_USER, HomeAssistantView
from homeassistant.components.http.auth import async_sign_path
from homeassistant.core import HomeAssistant, callback

from .api import RoostClient, RoostError
from .const import DOMAIN

PIC_URL = "/api/roost_file_manager/file"
SIGNED_FOR = timedelta(hours=12)
# What a file answer may tell the browser; everything else stays behind.
PASS_HEADERS = (
    "Content-Type",
    "Content-Length",
    "Content-Range",
    "Accept-Ranges",
    "Content-Disposition",
    "Content-Security-Policy",
    "X-Content-Type-Options",
    "Last-Modified",
    "ETag",
)


def _client(hass: HomeAssistant) -> RoostClient | None:
    entries = hass.config_entries.async_loaded_entries(DOMAIN)
    return entries[0].runtime_data.client if entries else None


@websocket_api.websocket_command(
    {
        vol.Required("type"): "roost_file_manager/files",
        vol.Required("kind"): vol.In(["folder", "newest", "album", "places"]),
        vol.Optional("path", default=""): vol.All(str, vol.Length(max=4000)),
        vol.Optional("album", default=""): vol.All(str, vol.Length(max=40)),
        vol.Optional("limit", default=60): vol.All(int, vol.Range(min=1, max=500)),
    }
)
@websocket_api.async_response
async def ws_files(hass: HomeAssistant, connection: websocket_api.ActiveConnection, msg: dict[str, Any]) -> None:
    """What a card shows, for the person looking at it."""
    if (client := _client(hass)) is None:
        connection.send_error(msg["id"], "not_connected", "Roost File Manager is not connected.")
        return
    try:
        res = await client.card(connection.user, {k: msg[k] for k in ("kind", "path", "album", "limit")})
    except RoostError as err:
        connection.send_error(msg["id"], "roost_error", str(err))
        return

    def sign(**params: Any) -> str:
        return async_sign_path(hass, f"{PIC_URL}?{urlencode(params)}", SIGNED_FOR, refresh_token_id=connection.refresh_token_id)

    for item in res.get("items", []):
        if item["dir"]:
            continue
        item["url"] = sign(path=item["path"])
        if item["kind"] == "image":
            item["thumb"] = sign(path=item["path"], s=512, m=item["modified"])
    connection.send_result(msg["id"], res)


class RoostFileView(HomeAssistantView):
    """Hands on one file or small picture from the App."""

    url = PIC_URL
    name = "api:roost_file_manager:file"

    async def get(self, request: web.Request) -> web.StreamResponse:
        """Send the file, a piece at a time."""
        hass: HomeAssistant = request.app["hass"]
        if (client := _client(hass)) is None:
            return web.Response(status=503, text="Roost File Manager is not connected.")
        try:
            size = min(max(int(request.query.get("s", "0")), 0), 1024)
        except ValueError:
            size = 0
        return await _hand_on(request, client.picture(request[KEY_HASS_USER], request.query.get("path", ""), size, request.headers.get("Range")), "private, max-age=43200")


async def _hand_on(request: web.Request, asked: Any, cache: str) -> web.StreamResponse:
    """Pass the App's answer on, a piece at a time."""
    try:
        async with asked as src:
            if src.status not in (200, 206):
                return web.Response(status=src.status if src.status == 416 else 404 if src.status < 500 else 502)
            res = web.StreamResponse(status=src.status, headers={k: src.headers[k] for k in PASS_HEADERS if k in src.headers})
            res.headers.setdefault("X-Content-Type-Options", "nosniff")
            res.headers["Cache-Control"] = cache
            await res.prepare(request)
            if request.method != "HEAD":
                async for piece in src.content.iter_chunked(65536):
                    await res.write(piece)
            await res.write_eof()
            return res
    except (ClientError, TimeoutError):
        return web.Response(status=502)


class RoostCastView(HomeAssistantView):
    """One photo, video or song for a TV or speaker, which cannot sign in.

    The address holds 256 random bits the App made for that one file after checking the person may open it. It ends
    after six hours, and at once when that person may no longer open the file.
    """

    url = "/api/roost_file_manager/cast/{ticket}/{name}"
    name = "api:roost_file_manager:cast"
    requires_auth = False

    async def get(self, request: web.Request, ticket: str, name: str) -> web.StreamResponse:
        """Send the file, a piece at a time."""
        client = _client(request.app["hass"])
        if client is None or not re.fullmatch(r"[A-Za-z0-9_-]{43}", ticket):
            return web.Response(status=404)
        return await _hand_on(request, client.cast(ticket, request.headers.get("Range")), "private, no-store")

    async def head(self, request: web.Request, ticket: str, name: str) -> web.StreamResponse:
        """Some TVs ask what it is before they play it."""
        return await self.get(request, ticket, name)


@callback
def async_register(hass: HomeAssistant) -> None:
    """Make the cards' questions known to Home Assistant."""
    websocket_api.async_register_command(hass, ws_files)
    hass.http.register_view(RoostFileView())
    hass.http.register_view(RoostCastView())
