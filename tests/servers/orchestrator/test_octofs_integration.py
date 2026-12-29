"""Tests for Octofs integration in the orchestrator (MAF + smolagents workflow)."""

from __future__ import annotations

import json
from pathlib import Path

from servers.orchestrator import main as orch_main
from servers.orchestrator.workflows import fullstack_agents as fa
from shared.config import get_settings


def _json(result: str) -> dict:
    assert not result.startswith("ERROR:"), result
    return json.loads(result)


def test_smolagents_octofs_write_read_edit_search_tree(tmp_path: Path, allowed_dir: Path) -> None:
    write = _json(fa.octofs_write("src/app.py", "x = 1\nprint(x)\n"))
    assert write["status"] == "ok"
    assert (tmp_path / "src" / "app.py").read_text(encoding="utf-8") == "x = 1\nprint(x)\n"

    read = _json(fa.octofs_read("src/app.py"))
    assert "1\tx = 1" in read["content"]
    assert read["total_lines"] == 2

    edit = _json(fa.octofs_edit("src/app.py", "x = 1", "x = 2"))
    assert edit["replacements"] == 1
    assert "x = 2" in (tmp_path / "src" / "app.py").read_text(encoding="utf-8")

    patch = _json(
        fa.octofs_patch(
            "src/app.py",
            "@@ -1,2 +1,2 @@\n-x = 2\n+x = 3\n print(x)\n",
        )
    )
    assert patch["hunks_applied"] == 1
    assert "x = 3" in (tmp_path / "src" / "app.py").read_text(encoding="utf-8")

    search = _json(fa.octofs_search("x = 3", glob="*.py"))
    assert search["match_count"] == 1
    assert search["matches"][0]["file"] == "src/app.py"

    tree = _json(fa.octofs_tree(".", max_depth=2))
    assert "src/app.py" in [entry["path"] for entry in tree["entries"]]

    found = _json(fa.octofs_find("*.py"))
    assert [m["path"] for m in found["matches"]] == ["src/app.py"]


def test_smolagents_octofs_respects_sandbox_and_audits(tmp_path: Path, allowed_dir: Path) -> None:
    escaped = fa.octofs_write("../escape.txt", "bad\n")
    assert escaped.startswith("ERROR:")

    alias = fa.core_filesystem_write("src/alias.py", "alias = True\n")
    assert "berhasil ditulis" in alias
    assert (tmp_path / "src" / "alias.py").exists()

    blocked_alias = fa.core_filesystem_write("../escape2.txt", "bad\n")
    assert blocked_alias.startswith("ERROR:")

    audit_path = get_settings().mcp_root / "logs" / "audit.log"
    entries = [json.loads(line) for line in audit_path.read_text(encoding="utf-8").splitlines()]
    actions = [entry["action"] for entry in entries[-3:]]
    assert "octofs_write" in actions
    assert any(entry["result"] == "error" for entry in entries[-3:])


def test_smolagents_edit_and_patch_retain_hindsight(tmp_path: Path, allowed_dir: Path) -> None:
    (tmp_path / "a.py").write_text("x = 1\n", encoding="utf-8")

    edit = _json(fa.octofs_edit("a.py", "x = 1", "x = 2"))
    assert edit["status"] == "ok"
    assert edit["hindsight"]["status"] == "retained"
    assert edit["hindsight"]["experience_id"]

    patch = _json(fa.octofs_patch("a.py", "@@ -1,1 +1,1 @@\n-x = 2\n+x = 3\n"))
    assert patch["hindsight"]["status"] == "retained"


def test_smolagents_edit_failure_reflects_advice(tmp_path: Path, allowed_dir: Path) -> None:
    import asyncio

    from servers.memory import hindsight_engine

    (tmp_path / "a.py").write_text("x = 1\n", encoding="utf-8")

    result = fa.octofs_edit("a.py", "missing", "x = 2")
    assert result.startswith("ERROR:")

    learnings = asyncio.run(
        hindsight_engine.search_advice("octofs_edit old_text not found", limit=5)
    )
    assert any("octofs_read" in item.advice_for_future for item in learnings)


def test_fullstack_agents_expose_octofs_tools() -> None:
    architect = fa.create_architect_agent()
    backend = fa.create_backend_agent()
    frontend = fa.create_frontend_agent()
    qa = fa.create_qa_agent()

    assert {"octofs_tree", "octofs_search", "octofs_read"} <= set(architect.tools)
    assert {
        "octofs_write",
        "octofs_read",
        "octofs_edit",
        "octofs_patch",
        "octofs_search",
        "octofs_find",
        "octofs_git",
        "core_filesystem_write",
    } <= set(backend.tools)
    assert {"octofs_write", "octofs_read", "octofs_edit", "octofs_git"} <= set(frontend.tools)
    assert {"octofs_tree", "octofs_read", "octofs_git"} <= set(qa.tools)


def test_orchestrator_main_binds_octofs_endpoint() -> None:
    endpoints = dict(orch_main.MCP_SERVER_ENDPOINTS)
    assert endpoints["octofs"] == "http://127.0.0.1:8010/mcp"

    tools = orch_main.build_mcp_tools()
    names = {getattr(tool, "name", None) for tool in tools}
    assert "octofs" in names
    assert len(tools) == len(orch_main.MCP_SERVER_ENDPOINTS)
