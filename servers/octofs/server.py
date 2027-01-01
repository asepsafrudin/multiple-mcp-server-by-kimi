"""MCP server for Octofs — filesystem and git tools tuned for AI coding agents."""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from fastmcp import FastMCP

from servers.octofs import engine
from servers.octofs.hindsight import retain_experience_async
from shared.config import get_settings
from shared.logging import configure_logging, get_logger

configure_logging()
logger = get_logger("mcp.octofs")

mcp = FastMCP(
    name="mcp-octofs-server",
    instructions=(
        "Octofs provides 8 filesystem/git tools tuned for AI coding agents: tree, read, "
        "write, edit, patch, search, find, and read-only git. Every path is sandboxed to "
        "ALLOWED_DIRECTORIES. Prefer octofs_read (line-numbered), octofs_edit (exact string "
        "replace with uniqueness check), and octofs_patch (unified diff) for code changes. "
        "Edit/patch outcomes are retained to Hindsight memory (Lapisan 4) for learning."
    ),
)


def _max_bytes() -> int:
    return get_settings().max_file_size_mb * 1024 * 1024


def _handle(tool_name: str, func: Any, *args: Any, **kwargs: Any) -> dict[str, Any]:
    try:
        result: dict[str, Any] = func(*args, **kwargs)
        return result
    except Exception as exc:  # noqa: BLE001
        logger.error("octofs_tool_failed", tool=tool_name, error=str(exc))
        return {"status": "error", "error": str(exc)}


@mcp.tool()
def octofs_tree(
    path: str,
    root: str | None = None,
    max_depth: int = 3,
    include_hidden: bool = False,
    max_entries: int = 2000,
) -> dict[str, Any]:
    """List a directory tree (sorted, compact), ignoring .git/node_modules/caches."""
    return _handle(
        "octofs_tree",
        engine.tree,
        path,
        root=root,
        max_depth=max_depth,
        include_hidden=include_hidden,
        max_entries=max_entries,
    )


@mcp.tool()
def octofs_read(
    path: str,
    root: str | None = None,
    start_line: int = 1,
    end_line: int | None = None,
    max_chars: int = 50000,
) -> dict[str, Any]:
    """Read a UTF-8 text file with line numbers; supports line ranges and char cap."""
    return _handle(
        "octofs_read",
        engine.read,
        path,
        root=root,
        start_line=start_line,
        end_line=end_line,
        max_chars=max_chars,
        max_bytes=_max_bytes(),
    )


@mcp.tool()
def octofs_write(
    path: str,
    content: str,
    root: str | None = None,
) -> dict[str, Any]:
    """Create or overwrite a file atomically (parent directories are created)."""
    result = _handle("octofs_write", engine.write, path, content, root=root, max_bytes=_max_bytes())
    engine.audit_mutation("octofs_write", path, root, result)
    return result


@mcp.tool()
async def octofs_edit(
    path: str,
    old_text: str,
    new_text: str,
    root: str | None = None,
    replace_all: bool = False,
) -> dict[str, Any]:
    """Replace an exact substring; fails when old_text is ambiguous or missing.

    Outcome (success/failure) is retained to Hindsight memory for future advice.
    """
    result = _handle(
        "octofs_edit",
        engine.edit,
        path,
        old_text,
        new_text,
        root=root,
        replace_all=replace_all,
    )
    engine.audit_mutation("octofs_edit", path, root, result)
    result["hindsight"] = await retain_experience_async(
        "octofs_edit",
        path,
        root,
        result,
        action_taken=(
            f"edit {path}: replace {len(old_text)} chars with {len(new_text)} chars "
            f"(replace_all={replace_all})"
        ),
    )
    return result


@mcp.tool()
async def octofs_patch(
    path: str,
    patch: str,
    root: str | None = None,
) -> dict[str, Any]:
    """Apply a unified diff to a single file; validates context before writing.

    Outcome (success/failure) is retained to Hindsight memory for future advice.
    """
    result = _handle("octofs_patch", engine.patch, path, patch, root=root)
    engine.audit_mutation("octofs_patch", path, root, result)
    result["hindsight"] = await retain_experience_async(
        "octofs_patch",
        path,
        root,
        result,
        action_taken=f"patch {path}: apply unified diff ({len(patch)} chars)",
    )
    return result


@mcp.tool()
def octofs_search(
    pattern: str,
    path: str,
    root: str | None = None,
    glob: str = "*",
    case_sensitive: bool = False,
    max_results: int = 200,
    include_hidden: bool = False,
) -> dict[str, Any]:
    """Regex search over text files with glob filter and line numbers."""
    return _handle(
        "octofs_search",
        engine.search,
        pattern,
        path=path,
        root=root,
        glob=glob,
        case_sensitive=case_sensitive,
        max_results=max_results,
        max_file_bytes=_max_bytes(),
        include_hidden=include_hidden,
    )


@mcp.tool()
def octofs_find(
    pattern: str,
    path: str,
    root: str | None = None,
    max_results: int = 500,
    include_hidden: bool = False,
) -> dict[str, Any]:
    """Find files whose relative path or filename matches a glob pattern."""
    return _handle(
        "octofs_find",
        engine.find,
        pattern,
        path=path,
        root=root,
        max_results=max_results,
        include_hidden=include_hidden,
    )


@mcp.tool()
def octofs_git(
    root: str,
    subcommand: str = "status",
    ref: str | None = None,
    path: str | None = None,
    limit: int = 20,
    staged: bool = False,
) -> dict[str, Any]:
    """Run a read-only git subcommand: status, diff, log, show, or branch."""
    return _handle(
        "octofs_git",
        engine.git,
        root,
        subcommand,
        ref=ref,
        path=path,
        limit=limit,
        staged=staged,
        timeout=get_settings().octofs_git_timeout_seconds,
    )


@mcp.tool()
async def octofs_symbol(
    path: str,
    name: str | None = None,
    root: str | None = None,
) -> dict[str, Any]:
    """Extract AST symbol definition from a Rust/Octofs file.

    Returns symbol info (name, type, location, lines_before, lines_after).
    Requires syn/rust-analyzer for full AST; falls back to regex-based grep.
    """
    return _handle(
        "octofs_symbol",
        engine.octofs_symbol,
        path,
        name=name,
        root=root,
    )


def main() -> None:
    from shared.server_runner import run

    run(mcp, default_port=8010)


if __name__ == "__main__":
    main()
