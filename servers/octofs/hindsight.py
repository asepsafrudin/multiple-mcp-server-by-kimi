"""Hindsight (Lapisan 4) retention for Octofs edit/patch experiences.

Every ``octofs_edit`` / ``octofs_patch`` operation stores a
:class:`HindsightExperience` (success or failure). Failures also trigger automatic
reflection into a :class:`HindsightLearning` with actionable advice, so future
``hindsight_search_advice`` calls can prevent repeating the same mistake.

Retention is best-effort: it is bounded by ``OCTOFS_HINDSIGHT_TIMEOUT_SECONDS`` and
never fails the underlying file operation. Disable with
``OCTOFS_HINDSIGHT_ENABLED=false``.
"""

from __future__ import annotations

import asyncio
import concurrent.futures
from typing import Any

from shared.config import get_settings
from shared.logging import get_logger

logger = get_logger("mcp.octofs.hindsight")

_OUTCOME_KEYS = (
    "replacements",
    "lines_before",
    "lines_after",
    "hunks_applied",
    "bytes",
)


def _truncate(text: str, limit: int) -> str:
    cleaned = " ".join(str(text).split())
    if len(cleaned) <= limit:
        return cleaned
    return cleaned[: max(limit - 3, 0)] + "..."


def _failure_guidance(tool: str, error: str) -> tuple[str, str]:
    """Map common Octofs error patterns to (lesson, advice_for_future)."""
    lowered = error.lower()
    if "not found" in lowered:
        return (
            f"{tool} gagal karena teks target tidak ditemukan",
            (
                "Baca file dengan octofs_read lalu salin old_text persis (termasuk spasi "
                "dan indentasi) sebelum memanggil octofs_edit."
            ),
        )
    if "matched" in lowered and "times" in lowered:
        return (
            f"{tool} gagal karena old_text cocok lebih dari satu kali",
            (
                "Tambahkan konteks unik di sekitar old_text, atau set replace_all=True "
                "jika memang ingin mengganti semua kemunculan."
            ),
        )
    if "context mismatch" in lowered:
        return (
            f"{tool} gagal karena context line tidak cocok",
            (
                "Baca ulang file dengan octofs_read (isi file mungkin sudah berubah) lalu "
                "buat unified diff baru dari kondisi terbaru."
            ),
        )
    if "malformed hunk" in lowered:
        return (
            f"{tool} gagal karena format hunk tidak valid",
            "Pastikan header hunk (@@ -a,b +c,d @@) dan jumlah baris context/+/- sesuai.",
        )
    if "not allowed" in lowered or "traversal" in lowered or "unsafe" in lowered:
        return (
            f"{tool} ditolak oleh sandbox path",
            (
                "Pastikan path berada di dalam ALLOWED_DIRECTORIES/workspace root dan "
                "tidak mengandung '..'."
            ),
        )
    if "binary" in lowered or "utf-8" in lowered:
        return (
            f"{tool} gagal karena file bukan teks UTF-8",
            (
                "Gunakan octofs_read untuk memeriksa jenis file; jangan edit file biner "
                "dengan octofs_edit/octofs_patch."
            ),
        )
    return (
        f"{tool} gagal: {_truncate(error, 120)}",
        f"Periksa pesan error {tool}, baca ulang file dengan octofs_read, lalu ulangi.",
    )


def _build_records(
    tool: str,
    path: str,
    root: str | None,
    result: dict[str, Any],
    action_taken: str,
) -> tuple[bool, str, str, str]:
    success = result.get("status") == "ok"
    task = f"{tool} pada file {path}" + (f" (root={root})" if root else "")
    action = action_taken or f"{tool}({path})"
    if success:
        details = [f"{key}={result[key]}" for key in _OUTCOME_KEYS if key in result]
        outcome = "success" + (": " + ", ".join(details) if details else "")
    else:
        outcome = f"error: {result.get('error', 'unknown error')}"
    return (
        success,
        _truncate(task, 300),
        _truncate(action, 300),
        _truncate(outcome, 400),
    )


async def retain_experience_async(
    tool: str,
    path: str,
    root: str | None,
    result: dict[str, Any],
    *,
    action_taken: str = "",
) -> dict[str, Any]:
    """Store an edit/patch experience in Hindsight and reflect failures.

    Returns a small status dict suitable to attach to the MCP tool response,
    e.g. ``{"status": "retained", "experience_id": "...", "learning_id": "..."}``.
    """
    settings = get_settings()
    if not settings.octofs_hindsight_enabled:
        return {"status": "disabled"}

    try:
        from servers.memory import hindsight_engine
    except Exception as exc:  # noqa: BLE001
        logger.warning("octofs_hindsight_import_failed", tool=tool, error=str(exc))
        return {"status": "skipped", "reason": str(exc)}

    timeout = settings.octofs_hindsight_timeout_seconds
    success, task, action, outcome = _build_records(tool, path, root, result, action_taken)
    try:
        experience = await asyncio.wait_for(
            hindsight_engine.store_experience(task, action, outcome, success),
            timeout=timeout,
        )
    except Exception as exc:  # noqa: BLE001
        logger.warning("octofs_hindsight_store_failed", tool=tool, error=str(exc))
        return {"status": "error", "error": str(exc)}

    info: dict[str, Any] = {"status": "retained", "experience_id": experience.id}
    if not success:
        lesson, advice = _failure_guidance(tool, str(result.get("error", "")))
        try:
            learning = await asyncio.wait_for(
                hindsight_engine.reflect_and_learn(experience.id, lesson, advice),
                timeout=timeout,
            )
        except Exception as exc:  # noqa: BLE001
            logger.warning("octofs_hindsight_reflect_failed", tool=tool, error=str(exc))
            info["reflection"] = "failed"
        else:
            info["learning_id"] = learning.id
            info["reflection"] = "learned"
    return info


def retain_experience(
    tool: str,
    path: str,
    root: str | None,
    result: dict[str, Any],
    *,
    action_taken: str = "",
) -> dict[str, Any]:
    """Synchronous bridge for smolagents tools running outside the MCP server."""
    try:
        asyncio.get_running_loop()
    except RuntimeError:
        try:
            return asyncio.run(
                retain_experience_async(tool, path, root, result, action_taken=action_taken)
            )
        except Exception as exc:  # noqa: BLE001
            logger.warning("octofs_hindsight_sync_failed", tool=tool, error=str(exc))
            return {"status": "error", "error": str(exc)}

    # Called from inside a running loop (e.g. synchronous tool invoked on the event
    # loop thread): offload to a worker thread with its own loop.
    executor = concurrent.futures.ThreadPoolExecutor(max_workers=1)
    try:
        timeout = get_settings().octofs_hindsight_timeout_seconds * 2 + 2
        future = executor.submit(
            asyncio.run,
            retain_experience_async(tool, path, root, result, action_taken=action_taken),
        )
        return future.result(timeout=timeout)
    except Exception as exc:  # noqa: BLE001
        logger.warning("octofs_hindsight_sync_failed", tool=tool, error=str(exc))
        return {"status": "error", "error": str(exc)}
    finally:
        executor.shutdown(wait=False)
