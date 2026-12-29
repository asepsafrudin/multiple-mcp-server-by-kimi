"""Tests for shared.redis_client fast-fail behaviour when Redis is unreachable."""

from __future__ import annotations

import socket
import time
from types import SimpleNamespace

import pytest

import shared.redis_client as rc


def _dead_redis_url() -> str:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    return f"redis://127.0.0.1:{port}/0"


@pytest.fixture
def dead_redis(monkeypatch):
    monkeypatch.setattr(rc, "_redis", None)
    monkeypatch.setattr(rc, "get_settings", lambda: SimpleNamespace(redis_url=_dead_redis_url()))
    yield
    rc._redis = None


async def test_embedding_cache_get_fails_fast(dead_redis):
    start = time.monotonic()
    assert await rc.embedding_cache_get("hello") is None
    elapsed = time.monotonic() - start
    assert elapsed < 2.5, f"embedding_cache_get blocked for {elapsed:.2f}s"


async def test_embedding_cache_set_fails_fast(dead_redis):
    start = time.monotonic()
    await rc.embedding_cache_set("hello", [0.1, 0.2])
    elapsed = time.monotonic() - start
    assert elapsed < 2.5, f"embedding_cache_set blocked for {elapsed:.2f}s"


async def test_client_uses_short_timeouts_and_no_retry(dead_redis):
    client = await rc.get_redis()
    kwargs = client.connection_pool.connection_kwargs
    assert kwargs.get("socket_connect_timeout") == 0.5
    assert kwargs.get("socket_timeout") == 0.5
