"""Tests for the shared JSONL audit log helper."""

from __future__ import annotations

import json
from pathlib import Path

from shared.security import audit_log


def test_audit_log_appends_jsonl_entry(tmp_path: Path) -> None:
    entry_id = audit_log(
        "memory_delete",
        "memory:abc123",
        result="success",
        metadata={"namespace": "agent-alpha"},
        mcp_root=tmp_path,
    )

    assert len(entry_id) == 8
    log_path = tmp_path / "logs" / "audit.log"
    lines = log_path.read_text(encoding="utf-8").splitlines()
    assert len(lines) == 1
    entry = json.loads(lines[0])
    assert entry["id"] == entry_id
    assert entry["action"] == "memory_delete"
    assert entry["resource"] == "memory:abc123"
    assert entry["result"] == "success"
    assert entry["metadata"] == {"namespace": "agent-alpha"}
    assert entry["timestamp"].endswith("Z")


def test_audit_log_entries_are_append_only_and_unique(tmp_path: Path) -> None:
    first = audit_log("octofs_write", "a.txt", mcp_root=tmp_path)
    second = audit_log("octofs_edit", "a.txt", result="error", mcp_root=tmp_path)

    assert first != second
    lines = (tmp_path / "logs" / "audit.log").read_text(encoding="utf-8").splitlines()
    assert len(lines) == 2
    assert json.loads(lines[1])["result"] == "error"
