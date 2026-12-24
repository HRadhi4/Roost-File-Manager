"""Talking to the Roost File Manager App with its private key."""

from __future__ import annotations

from collections.abc import Callable
from typing import Any

import aiohttp


class RoostError(Exception):
    """The App answered with a problem, or could not be reached."""


class RoostAuthError(RoostError):
    """The key was refused."""


class RoostClient:
    """A small client for the App's automation endpoints."""

    def __init__(self, session: aiohttp.ClientSession, url: str, key: str, base: Callable[[], str | None] = lambda: None, outside: Callable[[], str | None] = lambda: None) -> None:
        self._session = session
        self._url = url.rstrip("/")
        self._key = key
        self._base = base
        self._outside = outside

    async def _call(self, method: str, path: str, *, params: dict | None = None, json: dict | None = None, extra: dict | None = None) -> Any:
        headers = {"Authorization": f"Bearer {self._key}", "x-roost": "1", **(extra or {})}
        try:
            async with self._session.request(
                method, f"{self._url}/api/{path}", params=params, json=json, headers=headers, timeout=aiohttp.ClientTimeout(total=30)
            ) as resp:
                try:
                    data = await resp.json(content_type=None)
                except ValueError:
                    data = {}
                if resp.status == 401:
                    raise RoostAuthError(data.get("error", "The key was refused."))
                if resp.status >= 400:
                    raise RoostError(data.get("error", f"The App answered {resp.status}."))
                return data
        except (aiohttp.ClientError, TimeoutError) as err:
            raise RoostError(f"Couldn't reach the App: {err}") from err

    async def info(self) -> dict:
        return await self._call("GET", "svc/info")

    async def sensors(self) -> dict:
        return await self._call("GET", "svc/sensors")

    async def events(self, after: int | None) -> dict:
        # Home Assistant's own address goes along, so the App can give a TV an address it can reach.
        # "x-roost-share" says this integration can hand on share links, "x-roost-outside" where they open from anywhere.
        extra = {"x-roost-share": "1"}
        if base := self._base():
            extra["x-roost-base"] = base
        if outside := self._outside():
            extra["x-roost-outside"] = outside
        return await self._call("GET", "svc/events", params=None if after is None else {"after": after}, extra=extra)

    @staticmethod
    def _for(user: Any) -> dict[str, str]:
        """Say who is looking, so the App applies that person's own access."""
        return {"x-roost-for": user.id, "x-roost-admin": "1" if user.is_admin else "0"}

    async def card(self, user: Any, params: dict) -> dict:
        return await self._call("GET", "svc/card", params=params, extra=self._for(user))

    def picture(self, user: Any, path: str, size: int, piece: str | None):
        """The file itself (size 0) or a small picture; to be read inside "async with"."""
        headers = {"Authorization": f"Bearer {self._key}", "x-roost": "1", **self._for(user)}
        if piece:
            headers["Range"] = piece
        return self._session.get(
            f"{self._url}/api/svc/card/pic", params={"path": path, "s": size}, headers=headers, timeout=aiohttp.ClientTimeout(total=None, sock_connect=10, sock_read=60)
        )

    def cast(self, ticket: str, piece: str | None):
        """The file behind an address made for a TV; to be read inside "async with"."""
        headers = {"Authorization": f"Bearer {self._key}", "x-roost": "1", **({"Range": piece} if piece else {})}
        return self._session.get(f"{self._url}/api/svc/cast/{ticket}", headers=headers, timeout=aiohttp.ClientTimeout(total=None, sock_connect=10, sock_read=60))

    def share(self, method: str, rest: str, *, params: dict, headers: dict, body: bytes | None):
        """What a share link shows; to be read inside "async with". The App checks the link, its time and its PIN."""
        return self._session.request(
            method,
            f"{self._url}/api/svc/share/{rest}",
            params=params,
            data=body,
            headers={**headers, "Authorization": f"Bearer {self._key}", "x-roost": "1"},
            allow_redirects=False,
            # Packing a big folder into one ZIP takes a while before the first piece comes.
            timeout=aiohttp.ClientTimeout(total=None, sock_connect=10, sock_read=900),
        )

    async def post(self, path: str, body: dict) -> dict:
        return await self._call("POST", path, json=body)
