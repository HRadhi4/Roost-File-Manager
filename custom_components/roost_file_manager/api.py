"""Talking to the Roost File Manager App with its private key."""

from __future__ import annotations

from typing import Any

import aiohttp


class RoostError(Exception):
    """The App answered with a problem, or could not be reached."""


class RoostAuthError(RoostError):
    """The key was refused."""


class RoostClient:
    """A small client for the App's automation endpoints."""

    def __init__(self, session: aiohttp.ClientSession, url: str, key: str) -> None:
        self._session = session
        self._url = url.rstrip("/")
        self._key = key

    async def _call(self, method: str, path: str, *, params: dict | None = None, json: dict | None = None) -> Any:
        headers = {"Authorization": f"Bearer {self._key}", "x-roost": "1"}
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
        return await self._call("GET", "svc/events", params=None if after is None else {"after": after})

    async def post(self, path: str, body: dict) -> dict:
        return await self._call("POST", path, json=body)
