"""HTTP bridge for out-of-process CLI clients (``cli-anything``).

Exposes two custom routes on a FastMCP server:

- ``GET  /cli/health`` -> ``{"status": "ok", "server": <name>, "tools": [...]}``
- ``POST /cli/call``   -> ``{"tool": "...", "arguments": {...}}``

The bridge dispatches directly to the same async tool functions registered on
the FastMCP instance, so CLI results stay in parity with MCP tool calls.
"""

from __future__ import annotations

import inspect
from collections.abc import Awaitable, Callable
from typing import Any

from fastmcp import FastMCP
from starlette.requests import Request
from starlette.responses import JSONResponse

ToolFn = Callable[..., Awaitable[Any]]


def register_cli_bridge(mcp: FastMCP, tools: dict[str, ToolFn]) -> None:
    """Register ``/cli/health`` and ``/cli/call`` routes on ``mcp``."""

    @mcp.custom_route("/cli/health", methods=["GET"])
    async def cli_health(_request: Request) -> JSONResponse:
        return JSONResponse({"status": "ok", "server": mcp.name, "tools": sorted(tools)})

    @mcp.custom_route("/cli/call", methods=["POST"])
    async def cli_call(request: Request) -> JSONResponse:
        try:
            payload = await request.json()
        except Exception as exc:  # noqa: BLE001
            return JSONResponse(
                {"status": "error", "error": f"invalid json: {exc}"}, status_code=400
            )
        if not isinstance(payload, dict):
            return JSONResponse(
                {"status": "error", "error": "payload must be an object"}, status_code=400
            )
        tool = payload.get("tool")
        arguments = payload.get("arguments") or {}
        if not isinstance(tool, str) or tool not in tools:
            return JSONResponse(
                {"status": "error", "error": f"unknown tool: {tool}"}, status_code=404
            )
        if not isinstance(arguments, dict):
            return JSONResponse(
                {"status": "error", "error": "arguments must be an object"}, status_code=400
            )
        try:
            result = tools[tool](**arguments)
            if inspect.isawaitable(result):
                result = await result
        except TypeError as exc:
            return JSONResponse(
                {"status": "error", "error": f"invalid arguments: {exc}"}, status_code=400
            )
        except Exception as exc:  # noqa: BLE001
            return JSONResponse({"status": "error", "error": str(exc)}, status_code=500)
        return JSONResponse({"status": "ok", "result": result})
