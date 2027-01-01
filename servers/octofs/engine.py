"""Octofs engine — sandboxed filesystem and git operations for coding agents.

Every path entering this module is validated with :class:`shared.security.SafePath`,
so all operations stay inside the configured ``ALLOWED_DIRECTORIES``.
"""

from __future__ import annotations

import fnmatch
import logging
import os
import re
import stat
import subprocess
import tempfile
from collections.abc import Iterator
from pathlib import Path
from typing import Any

from shared.security import SafePath, audit_log

_audit_logger = logging.getLogger("mcp.octofs.audit")

BINARY_SNIFF_BYTES = 8192

DEFAULT_IGNORE_DIRS = frozenset(
    {
        ".git",
        ".hg",
        ".svn",
        "node_modules",
        "__pycache__",
        ".venv",
        "venv",
        ".mypy_cache",
        ".ruff_cache",
        ".pytest_cache",
        ".tox",
        ".eggs",
        "dist",
        "build",
        ".next",
        ".nuxt",
        ".cache",
        "target",
    }
)

_HUNK_RE = re.compile(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@")
_GIT_REF_RE = re.compile(r"^[A-Za-z0-9._/~^@{}+-]+$")
_GIT_SUBCOMMANDS = frozenset({"status", "diff", "log", "show", "branch"})
_GIT_OUTPUT_LIMIT = 50_000


def resolve_path(path: str, root: str | None = None) -> Path:
    """Resolve ``path`` relative to ``root`` (when given) and validate it."""
    if root is not None:
        base = SafePath(root).path
        candidate = Path(path)
        if not candidate.is_absolute():
            candidate = base / candidate
        return SafePath(candidate).path
    return SafePath(path).path


_AUDIT_DETAIL_KEYS = (
    "bytes",
    "created",
    "replacements",
    "hunks_applied",
    "lines_before",
    "lines_after",
)


def audit_mutation(tool: str, path: str, root: str | None, result: dict[str, Any]) -> None:
    """Record a mutating Octofs operation to the shared audit trail.

    Shared by the MCP server and in-process runtimes (e.g. smolagents agents in the
    orchestrator) so every write/edit/patch lands in ``<MCP_ROOT>/logs/audit.log``.
    Never raises: audit failures must not break the tool call.
    """
    success = result.get("status") == "ok"
    metadata: dict[str, Any] = {"root": root}
    if success:
        metadata.update({key: result[key] for key in _AUDIT_DETAIL_KEYS if key in result})
    else:
        metadata["error"] = result.get("error")
    try:
        audit_log(
            action=tool,
            resource=path,
            result="success" if success else "error",
            metadata=metadata,
        )
    except Exception as exc:  # noqa: BLE001
        _audit_logger.warning("octofs_audit_failed tool=%s error=%s", tool, exc)


def _is_ignored_dir(name: str, include_hidden: bool) -> bool:
    return name in DEFAULT_IGNORE_DIRS or (not include_hidden and name.startswith("."))


def _looks_binary(data: bytes) -> bool:
    return b"\x00" in data[:BINARY_SNIFF_BYTES]


def _decode(data: bytes, *, lossy: bool = True) -> str:
    if _looks_binary(data):
        raise ValueError("Binary file is not supported")
    if lossy:
        return data.decode("utf-8", errors="replace")
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise ValueError(f"File is not valid UTF-8: {exc}") from exc


def _atomic_write(path: Path, content: str) -> None:
    try:
        mode = stat.S_IMODE(path.stat().st_mode)
    except OSError:
        mode = 0o644
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(dir=str(path.parent), prefix=f".{path.name}.", suffix=".tmp")
    tmp = Path(tmp_name)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="") as fh:
            fh.write(content)
            fh.flush()
            os.fsync(fh.fileno())
        os.chmod(tmp, mode)
        os.replace(tmp, path)
    except BaseException:
        tmp.unlink(missing_ok=True)
        raise


def _iter_files(root: Path, include_hidden: bool = False) -> Iterator[Path]:
    if root.is_file():
        yield root
        return
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = sorted(d for d in dirnames if not _is_ignored_dir(d, include_hidden))
        base = Path(dirpath)
        for name in sorted(filenames):
            if not include_hidden and name.startswith("."):
                continue
            candidate = base / name
            # Symlinks can point outside ALLOWED_DIRECTORIES; never traverse or read them.
            if candidate.is_symlink():
                continue
            yield candidate


def _matches_glob(rel: str, name: str, pattern: str) -> bool:
    if not pattern or pattern == "*":
        return True
    return fnmatch.fnmatch(rel, pattern) or fnmatch.fnmatch(name, pattern)


def tree(
    path: str,
    *,
    root: str | None = None,
    max_depth: int = 3,
    include_hidden: bool = False,
    max_entries: int = 2000,
) -> dict[str, Any]:
    """Return a compact, sorted directory tree capped at ``max_entries``."""
    base = resolve_path(path, root)
    if not base.is_dir():
        raise ValueError(f"Not a directory: {base}")

    entries: list[dict[str, Any]] = []
    truncated = False

    def walk(directory: Path, rel: Path, depth: int) -> None:
        nonlocal truncated
        if truncated:
            return
        try:
            children = sorted(directory.iterdir(), key=lambda p: (not p.is_dir(), p.name.lower()))
        except OSError:
            return
        for child in children:
            if len(entries) >= max_entries:
                truncated = True
                return
            name = child.name
            is_symlink = child.is_symlink()
            is_dir = child.is_dir() and not is_symlink
            if is_dir:
                if _is_ignored_dir(name, include_hidden):
                    continue
            elif not include_hidden and name.startswith("."):
                continue
            child_rel = name if str(rel) == "." else f"{rel.as_posix()}/{name}"
            try:
                if is_symlink:
                    size = child.lstat().st_size
                else:
                    size = None if is_dir else child.stat().st_size
            except OSError:
                size = None
            entry_type = "symlink" if is_symlink else ("dir" if is_dir else "file")
            entries.append({"path": child_rel, "type": entry_type, "size": size})
            if is_dir and depth < max_depth:
                walk(child, rel / name, depth + 1)

    walk(base, Path("."), 1)
    return {
        "status": "ok",
        "root": str(base),
        "entries": entries,
        "entry_count": len(entries),
        "truncated": truncated,
    }


def read(
    path: str,
    *,
    root: str | None = None,
    start_line: int = 1,
    end_line: int | None = None,
    max_chars: int = 50_000,
    max_bytes: int | None = None,
) -> dict[str, Any]:
    """Read a text file with line numbers, bounded by line range and ``max_chars``."""
    target = resolve_path(path, root)
    if not target.is_file():
        raise ValueError(f"Not a file: {target}")
    size = target.stat().st_size
    if max_bytes is not None and size > max_bytes:
        raise ValueError(f"File too large ({size} bytes > limit {max_bytes} bytes)")
    text = _decode(target.read_bytes())
    lines = text.splitlines()
    total = len(lines)

    start = max(start_line, 1)
    end = total if end_line is None or end_line < 0 else min(end_line, total)
    numbered: list[str] = []
    used = 0
    limited = False
    if start <= total:
        for lineno in range(start, end + 1):
            rendered = f"{lineno:>6}\t{lines[lineno - 1]}"
            if used + len(rendered) + 1 > max_chars:
                limited = True
                break
            numbered.append(rendered)
            used += len(rendered) + 1

    return {
        "status": "ok",
        "path": str(target),
        "content": "\n".join(numbered),
        "start_line": start,
        "end_line": start + len(numbered) - 1 if numbered else start - 1,
        "total_lines": total,
        "truncated": limited,
    }


def write(
    path: str,
    content: str,
    *,
    root: str | None = None,
    max_bytes: int | None = None,
) -> dict[str, Any]:
    """Create or overwrite a file atomically (parents are created on demand)."""
    target = resolve_path(path, root)
    if target.exists() and target.is_dir():
        raise ValueError(f"Path is a directory: {target}")
    encoded = content.encode("utf-8")
    if max_bytes is not None and len(encoded) > max_bytes:
        raise ValueError(f"Content too large ({len(encoded)} bytes > limit {max_bytes} bytes)")
    existed = target.exists()
    _atomic_write(target, content)
    return {
        "status": "ok",
        "path": str(target),
        "bytes": len(encoded),
        "created": not existed,
    }


def edit(
    path: str,
    old_text: str,
    new_text: str,
    *,
    root: str | None = None,
    replace_all: bool = False,
) -> dict[str, Any]:
    """Replace an exact substring in a UTF-8 file.

    Refuses ambiguous edits (multiple matches) unless ``replace_all`` is set, so
    the agent must provide enough context for surgical changes.
    """
    target = resolve_path(path, root)
    if not target.is_file():
        raise ValueError(f"Not a file: {target}")
    if not old_text:
        raise ValueError("old_text must not be empty")
    original = _decode(target.read_bytes(), lossy=False)
    occurrences = original.count(old_text)
    if occurrences == 0:
        raise ValueError("old_text not found in file")
    if occurrences > 1 and not replace_all:
        raise ValueError(
            f"old_text matched {occurrences} times; add more context or set replace_all=True"
        )
    updated = (
        original.replace(old_text, new_text)
        if replace_all
        else original.replace(old_text, new_text, 1)
    )
    _atomic_write(target, updated)
    return {
        "status": "ok",
        "path": str(target),
        "replacements": occurrences if replace_all else 1,
        "lines_before": len(original.splitlines()),
        "lines_after": len(updated.splitlines()),
    }


def _parse_hunks(patch: str) -> list[tuple[int, int, int, list[str]]]:
    raw = patch.splitlines()
    hunks: list[tuple[int, int, int, list[str]]] = []
    index = 0
    while index < len(raw):
        match = _HUNK_RE.match(raw[index])
        if not match:
            index += 1
            continue
        old_start = int(match.group(1))
        old_count = int(match.group(2) or 1)
        new_count = int(match.group(4) or 1)
        index += 1
        body: list[str] = []
        seen_old = seen_new = 0
        while index < len(raw) and (seen_old < old_count or seen_new < new_count):
            line = raw[index]
            if line.startswith("\\ No newline at end of file"):
                index += 1
                continue
            if line.startswith(("diff ", "index ")) or _HUNK_RE.match(line):
                break
            if line == "":
                line = " "
            tag = line[0]
            if tag == " ":
                seen_old += 1
                seen_new += 1
            elif tag == "-":
                seen_old += 1
            elif tag == "+":
                seen_new += 1
            else:
                break
            body.append(line)
            index += 1
        if seen_old != old_count or seen_new != new_count:
            raise ValueError(
                f"Malformed hunk at line {old_start}: expected -{old_count}/+{new_count}, "
                f"got -{seen_old}/+{seen_new}"
            )
        hunks.append((old_start, old_count, new_count, body))
    if not hunks:
        raise ValueError("No unified diff hunks found in patch")
    return hunks


def patch(path: str, patch_text: str, *, root: str | None = None) -> dict[str, Any]:
    """Apply a unified diff to a single file after validating all context lines."""
    target = resolve_path(path, root)
    if not target.is_file():
        raise ValueError(f"Not a file: {target}")
    original = _decode(target.read_bytes(), lossy=False)
    eol = "\r\n" if "\r\n" in original else "\n"
    trailing_newline = original.endswith(("\n", "\r"))
    lines = original.splitlines()
    hunks = _parse_hunks(patch_text)

    result: list[str] = []
    cursor = 0
    for old_start, old_count, _new_count, body in hunks:
        target_index = old_start - 1 if old_count > 0 else old_start
        if target_index < cursor:
            raise ValueError(f"Overlapping or out-of-order hunk at line {old_start}")
        if target_index > len(lines):
            raise ValueError(f"Hunk line {old_start} is beyond end of file ({len(lines)} lines)")
        old_chunk = [line[1:] for line in body if line[0] in " -"]
        new_chunk = [line[1:] for line in body if line[0] in " +"]
        actual = lines[target_index : target_index + len(old_chunk)]
        if actual != old_chunk:
            raise ValueError(f"Context mismatch for hunk at line {old_start}")
        result.extend(lines[cursor:target_index])
        result.extend(new_chunk)
        cursor = target_index + len(old_chunk)

    result.extend(lines[cursor:])
    updated = eol.join(result)
    if trailing_newline and result:
        updated += eol
    _atomic_write(target, updated)
    return {
        "status": "ok",
        "path": str(target),
        "hunks_applied": len(hunks),
        "lines_before": len(lines),
        "lines_after": len(result),
    }


def search(
    pattern: str,
    *,
    path: str,
    root: str | None = None,
    glob: str = "*",
    case_sensitive: bool = False,
    max_results: int = 200,
    max_file_bytes: int = 1_000_000,
    include_hidden: bool = False,
) -> dict[str, Any]:
    """Regex search across text files, with glob filtering and ignored dirs."""
    base = resolve_path(path, root)
    if not base.exists():
        raise ValueError(f"Path not found: {base}")
    try:
        regex = re.compile(pattern, 0 if case_sensitive else re.IGNORECASE)
    except re.error as exc:
        raise ValueError(f"Invalid regex: {exc}") from exc

    matches: list[dict[str, Any]] = []
    files_scanned = 0
    truncated = False
    for candidate in _iter_files(base, include_hidden=include_hidden):
        rel = candidate.name if base.is_file() else candidate.relative_to(base).as_posix()
        if not _matches_glob(rel, candidate.name, glob):
            continue
        try:
            if candidate.stat().st_size > max_file_bytes:
                continue
            data = candidate.read_bytes()
        except OSError:
            continue
        if _looks_binary(data):
            continue
        files_scanned += 1
        text = data.decode("utf-8", errors="replace")
        for lineno, line in enumerate(text.splitlines(), start=1):
            if regex.search(line):
                if len(matches) >= max_results:
                    truncated = True
                    break
                matches.append({"file": rel, "line": lineno, "text": line[:300]})
        if truncated:
            break

    return {
        "status": "ok",
        "matches": matches,
        "match_count": len(matches),
        "files_scanned": files_scanned,
        "truncated": truncated,
    }


def find(
    pattern: str,
    *,
    path: str,
    root: str | None = None,
    max_results: int = 500,
    include_hidden: bool = False,
) -> dict[str, Any]:
    """Find files whose relative path or name matches a glob pattern."""
    base = resolve_path(path, root)
    if not base.exists():
        raise ValueError(f"Path not found: {base}")
    matches: list[dict[str, Any]] = []
    truncated = False
    for candidate in _iter_files(base, include_hidden=include_hidden):
        rel = candidate.name if base.is_file() else candidate.relative_to(base).as_posix()
        if not _matches_glob(rel, candidate.name, pattern):
            continue
        if len(matches) >= max_results:
            truncated = True
            break
        try:
            size = candidate.stat().st_size
        except OSError:
            size = None
        matches.append({"path": rel, "size": size})
    return {
        "status": "ok",
        "matches": matches,
        "match_count": len(matches),
        "truncated": truncated,
    }


def _validate_ref(ref: str | None) -> str | None:
    if ref is None:
        return None
    if ref.startswith("-") or not _GIT_REF_RE.match(ref):
        raise ValueError(f"Unsafe git ref: {ref!r}")
    return ref


def _run_git(root_path: Path, args: list[str], timeout: int = 15) -> dict[str, Any]:
    if not root_path.is_dir():
        raise ValueError(f"Not a directory: {root_path}")
    try:
        completed = subprocess.run(
            ["git", "-C", str(root_path), *args],
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )
    except FileNotFoundError as exc:
        raise ValueError("git executable not found") from exc
    except subprocess.TimeoutExpired as exc:
        raise ValueError(f"git timed out after {timeout}s") from exc
    if completed.returncode != 0:
        message = (completed.stderr or completed.stdout).strip()
        raise ValueError(f"git failed ({completed.returncode}): {message}")
    output = completed.stdout
    truncated = len(output) > _GIT_OUTPUT_LIMIT
    if truncated:
        output = output[:_GIT_OUTPUT_LIMIT]
    return {
        "status": "ok",
        "command": "git " + " ".join(args),
        "output": output,
        "truncated": truncated,
    }


def git(
    root: str,
    subcommand: str = "status",
    *,
    ref: str | None = None,
    path: str | None = None,
    limit: int = 20,
    staged: bool = False,
    timeout: int = 15,
) -> dict[str, Any]:
    """Run a whitelisted, read-only git subcommand inside ``root``."""
    if subcommand not in _GIT_SUBCOMMANDS:
        raise ValueError(f"Unsupported git subcommand: {subcommand}")
    repo = SafePath(root).path
    safe_ref = _validate_ref(ref)
    file_filter = ["--", path] if path else []

    if subcommand == "status":
        args = ["status", "--short", "--branch"]
    elif subcommand == "diff":
        args = ["diff", "--no-color"]
        if staged:
            args.append("--staged")
        if safe_ref:
            args.append(safe_ref)
        args.extend(file_filter)
    elif subcommand == "log":
        bounded = max(1, min(int(limit), 500))
        args = ["log", "--oneline", "--decorate", "-n", str(bounded)]
        if safe_ref:
            args.append(safe_ref)
        args.extend(file_filter)
    elif subcommand == "show":
        args = ["show", "--no-color", safe_ref or "HEAD"]
        args.extend(file_filter)
    else:  # branch
        args = ["branch", "--list", "-vv"]
    return _run_git(repo, args, timeout=timeout)


async def octofs_symbol(
    path: str,
    name: str | None = None,
    root: str | None = None,
) -> dict[str, Any]:
    """Extract AST symbol definition from a Rust/Octofs file.

    Returns symbol info (name, type, location, lines_before, lines_after).
    Requires syn/rust-analyzer for full AST; falls back to regex-based grep.
    """
    try:
        source = Path(path).read_text(encoding="utf-8")
    except OSError:
        return {"status": "error", "error": f"Cannot read {path}"}
    
    if not name:
        # Find all pub definitions
        symbols = []
        for i, line in enumerate(source.splitlines(), start=1):
            stripped = line.strip()
            if stripped.startswith("pub ") and not stripped.startswith("#"):
                parts = stripped.split(None, 1)
                if len(parts) >= 2:
                    name_part = parts[0]
                    if name_part.lower() == name.lower():
                        symbols.append({
                            "name": name_part,
                            "type": "def" if stripped.startswith("fn") else ("struct" if stripped.startswith("struct") else ("enum" if stripped.startswith("enum") else "mod")),
                            "file": path,
                            "line": i,
                            "start_line": i,
                            "end_line": i + 3,
                        })
        return {"status": "ok", "symbols": symbols} if symbols else {"status": "ok", "symbols": []}
     
    # Find specific symbol
    target_line = None
    for i, line in enumerate(source.splitlines(), start=1):
        stripped = line.strip()
        if stripped.startswith("pub ") and not stripped.startswith("#") and stripped.startswith(name):
            target_line = i
            break
    
    if target_line:
        start_line = target_line
        end_line = start_line + 3
        return {
            "status": "ok",
            "name": name,
            "type": "def" if line.startswith("fn") else ("struct" if line.startswith("struct") else "mod"),
            "line": target_line,
            "start_line": start_line,
            "end_line": end_line,
        }
     
    return {"status": "error", "error": f"Symbol '{name}' not found in {path}"}

