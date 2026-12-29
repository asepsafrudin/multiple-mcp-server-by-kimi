"""Tests for the Octofs engine and server wrappers."""

from __future__ import annotations

import json
import os
import shutil
import stat
import subprocess
from pathlib import Path

import pytest

from servers.octofs import engine
from servers.octofs.server import (
    octofs_edit,
    octofs_git,
    octofs_read,
    octofs_search,
    octofs_write,
)
from shared.config import get_settings
from shared.security import UnsafePathError


def test_tree_skips_ignored_dirs_and_hidden(tmp_path: Path, allowed_dir: Path) -> None:
    (tmp_path / "src").mkdir()
    (tmp_path / "src" / "main.py").write_text("print('hi')\n", encoding="utf-8")
    (tmp_path / "node_modules").mkdir()
    (tmp_path / "node_modules" / "pkg.js").write_text("x", encoding="utf-8")
    (tmp_path / ".git").mkdir()
    (tmp_path / ".git" / "HEAD").write_text("ref: refs/heads/main\n", encoding="utf-8")
    (tmp_path / ".hidden").write_text("secret", encoding="utf-8")

    result = engine.tree(str(tmp_path))

    assert result["status"] == "ok"
    paths = [entry["path"] for entry in result["entries"]]
    assert "src" in paths
    assert "src/main.py" in paths
    assert "node_modules" not in paths
    assert ".git" not in paths
    assert ".hidden" not in paths


def test_tree_respects_depth_and_max_entries(tmp_path: Path, allowed_dir: Path) -> None:
    deep = tmp_path / "a" / "b" / "c"
    deep.mkdir(parents=True)
    (deep / "leaf.txt").write_text("leaf", encoding="utf-8")

    shallow = engine.tree(str(tmp_path), max_depth=1)
    assert [e["path"] for e in shallow["entries"]] == ["a"]

    limited = engine.tree(str(tmp_path), max_entries=1)
    assert limited["truncated"] is True
    assert len(limited["entries"]) == 1


def test_read_line_numbers_and_ranges(tmp_path: Path, allowed_dir: Path) -> None:
    target = tmp_path / "code.py"
    target.write_text("one\ntwo\nthree\nfour\n", encoding="utf-8")

    result = engine.read(str(target), start_line=2, end_line=3)
    assert result["status"] == "ok"
    assert result["total_lines"] == 4
    assert result["content"] == "     2\ttwo\n     3\tthree"
    assert result["truncated"] is False

    limited = engine.read(str(target), max_chars=20)
    assert limited["truncated"] is True


def test_read_relative_to_root_and_limit(tmp_path: Path, allowed_dir: Path) -> None:
    target = tmp_path / "notes.txt"
    target.write_text("hello world\n", encoding="utf-8")

    result = engine.read("notes.txt", root=str(tmp_path))
    assert result["path"] == str(target)

    with pytest.raises(ValueError, match="too large"):
        engine.read("notes.txt", root=str(tmp_path), max_bytes=3)


def test_read_rejects_binary_and_outside_path(tmp_path: Path, allowed_dir: Path) -> None:
    (tmp_path / "blob.bin").write_bytes(b"\x00\x01\x02")
    with pytest.raises(ValueError, match="Binary"):
        engine.read(str(tmp_path / "blob.bin"))

    with pytest.raises(UnsafePathError):
        engine.read("/etc/passwd")


def test_write_creates_parents_and_overwrites(tmp_path: Path, allowed_dir: Path) -> None:
    target = tmp_path / "pkg" / "mod.py"
    first = engine.write(str(target), "a = 1\n")
    assert first["created"] is True
    assert target.read_text(encoding="utf-8") == "a = 1\n"

    second = engine.write(str(target), "a = 2\n")
    assert second["created"] is False
    assert target.read_text(encoding="utf-8") == "a = 2\n"


def test_edit_single_ambiguous_and_replace_all(tmp_path: Path, allowed_dir: Path) -> None:
    target = tmp_path / "app.py"
    target.write_text("x = 1\nx = 1\n", encoding="utf-8")

    with pytest.raises(ValueError, match="matched 2 times"):
        engine.edit(str(target), "x = 1", "x = 2")

    result = engine.edit(str(target), "x = 1", "x = 2", replace_all=True)
    assert result["replacements"] == 2
    assert target.read_text(encoding="utf-8") == "x = 2\nx = 2\n"

    with pytest.raises(ValueError, match="not found"):
        engine.edit(str(target), "missing", "y")


def test_patch_applies_and_validates_context(tmp_path: Path, allowed_dir: Path) -> None:
    target = tmp_path / "calc.py"
    target.write_text("def add(a, b):\n    return a - b\n\nprint(add(1, 2))\n", encoding="utf-8")
    diff = (
        "--- a/calc.py\n"
        "+++ b/calc.py\n"
        "@@ -1,4 +1,5 @@\n"
        " def add(a, b):\n"
        "-    return a - b\n"
        "+    return a + b\n"
        " \n"
        "-print(add(1, 2))\n"
        "+result = add(1, 2)\n"
        "+print(result)\n"
    )
    result = engine.patch(str(target), diff)
    assert result["hunks_applied"] == 1
    assert "return a + b" in target.read_text(encoding="utf-8")
    assert "result = add(1, 2)" in target.read_text(encoding="utf-8")

    bad = "@@ -1,1 +1,1 @@\n-nope\n+yes\n"
    with pytest.raises(ValueError, match="Context mismatch"):
        engine.patch(str(target), bad)

    with pytest.raises(ValueError, match="No unified diff hunks"):
        engine.patch(str(target), "not a patch")


def test_patch_supports_pure_insertion(tmp_path: Path, allowed_dir: Path) -> None:
    target = tmp_path / "lines.txt"
    target.write_text("a\nb\nc\n", encoding="utf-8")
    diff = "@@ -1,0 +2,1 @@\n+inserted\n"
    engine.patch(str(target), diff)
    assert target.read_text(encoding="utf-8") == "a\ninserted\nb\nc\n"


def test_search_filters_glob_and_ignores_vendor(tmp_path: Path, allowed_dir: Path) -> None:
    (tmp_path / "src").mkdir()
    (tmp_path / "src" / "one.py").write_text("TODO: refactor\nvalue = 1\n", encoding="utf-8")
    (tmp_path / "src" / "two.ts").write_text("// TODO: typed\n", encoding="utf-8")
    (tmp_path / "node_modules").mkdir()
    (tmp_path / "node_modules" / "lib.js").write_text("// TODO ignored\n", encoding="utf-8")

    result = engine.search("todo", path=str(tmp_path), glob="*.py")
    assert result["match_count"] == 1
    assert result["matches"][0]["file"] == "src/one.py"
    assert result["matches"][0]["line"] == 1


def test_search_respects_max_results_and_invalid_regex(tmp_path: Path, allowed_dir: Path) -> None:
    (tmp_path / "many.txt").write_text("hit\n" * 10, encoding="utf-8")
    result = engine.search("hit", path=str(tmp_path), max_results=3)
    assert result["match_count"] == 3
    assert result["truncated"] is True

    with pytest.raises(ValueError, match="Invalid regex"):
        engine.search("(", path=str(tmp_path))


def test_find_matches_relative_or_name(tmp_path: Path, allowed_dir: Path) -> None:
    (tmp_path / "pkg").mkdir()
    (tmp_path / "pkg" / "server.py").write_text("", encoding="utf-8")
    (tmp_path / "pkg" / "engine.py").write_text("", encoding="utf-8")

    result = engine.find("server.py", path=str(tmp_path))
    assert [m["path"] for m in result["matches"]] == ["pkg/server.py"]

    nested = engine.find("pkg/*.py", path=str(tmp_path))
    assert nested["match_count"] == 2


@pytest.mark.skipif(shutil.which("git") is None, reason="git not installed")
def test_git_readonly_commands(tmp_path: Path, allowed_dir: Path) -> None:
    def run(*args: str) -> None:
        subprocess.run(args, cwd=tmp_path, check=True, capture_output=True, text=True)

    run("git", "init", "-q")
    run("git", "config", "user.email", "test@example.com")
    run("git", "config", "user.name", "Test")
    (tmp_path / "file.txt").write_text("v1\n", encoding="utf-8")
    run("git", "add", "file.txt")
    run("git", "commit", "-q", "-m", "initial")

    status = engine.git(str(tmp_path), "status")
    assert status["status"] == "ok"
    assert "main" in status["output"] or "master" in status["output"]

    log = engine.git(str(tmp_path), "log", limit=5)
    assert "initial" in log["output"]

    with pytest.raises(ValueError, match="Unsupported git subcommand"):
        engine.git(str(tmp_path), "push")

    with pytest.raises(ValueError, match="Unsafe git ref"):
        engine.git(str(tmp_path), "diff", ref="--output=/tmp/x")


async def test_server_wrappers_return_errors_as_dicts(tmp_path: Path, allowed_dir: Path) -> None:
    (tmp_path / "hello.txt").write_text("hello\n", encoding="utf-8")

    read = octofs_read("hello.txt", root=str(tmp_path))
    assert read["status"] == "ok"

    edit = await octofs_edit("missing.txt", "a", "b", root=str(tmp_path))
    assert edit["status"] == "error"

    search = octofs_search("hello", path=str(tmp_path))
    assert search["status"] == "ok"

    git_result = octofs_git(str(tmp_path), "status")
    assert git_result["status"] == "error"


def test_symlinks_to_outside_are_not_traversed(tmp_path: Path, allowed_dir: Path) -> None:
    outside = tmp_path.parent / f"{tmp_path.name}-outside-secret"
    outside.mkdir(exist_ok=True)
    (outside / "secret.txt").write_text("TOP_SECRET_TOKEN\n", encoding="utf-8")
    link = tmp_path / "leak.txt"
    link.symlink_to(outside / "secret.txt")

    with pytest.raises(UnsafePathError):
        engine.read(str(link))

    found = engine.search("TOP_SECRET_TOKEN", path=str(tmp_path))
    assert found["match_count"] == 0
    assert found["files_scanned"] == 0

    files = engine.find("*.txt", path=str(tmp_path))
    assert files["match_count"] == 0

    tree_result = engine.tree(str(tmp_path))
    entry = next(e for e in tree_result["entries"] if e["path"] == "leak.txt")
    assert entry["type"] == "symlink"
    assert isinstance(entry["size"], int)


def test_edit_preserves_file_mode(tmp_path: Path, allowed_dir: Path) -> None:
    target = tmp_path / "run.sh"
    target.write_text("echo old\n", encoding="utf-8")
    target.chmod(0o640)
    engine.edit(str(target), "old", "new")
    if os.name != "nt":
        assert stat.S_IMODE(target.stat().st_mode) == 0o640
    assert target.read_text(encoding="utf-8") == "echo new\n"


def test_patch_preserves_crlf_line_endings(tmp_path: Path, allowed_dir: Path) -> None:
    target = tmp_path / "win.txt"
    target.write_bytes(b"a\r\nb\r\n")
    engine.patch(str(target), "@@ -1,2 +1,2 @@\n a\n-b\n+c\n")
    assert target.read_bytes() == b"a\r\nc\r\n"


async def test_server_mutations_are_audited(tmp_path: Path, allowed_dir: Path) -> None:
    result = octofs_write("audit-me.txt", "hello\n", root=str(tmp_path))
    assert result["status"] == "ok"

    audit_path = get_settings().mcp_root / "logs" / "audit.log"
    entries = [json.loads(line) for line in audit_path.read_text(encoding="utf-8").splitlines()]
    entry = entries[-1]
    assert entry["action"] == "octofs_write"
    assert entry["resource"] == "audit-me.txt"
    assert entry["result"] == "success"
    assert entry["metadata"]["root"] == str(tmp_path)
    assert len(entry["id"]) == 8

    failed = await octofs_edit("missing.txt", "a", "b", root=str(tmp_path))
    assert failed["status"] == "error"
    entries = [json.loads(line) for line in audit_path.read_text(encoding="utf-8").splitlines()]
    assert entries[-1]["action"] == "octofs_edit"
    assert entries[-1]["result"] == "error"
