"""Contract test: `cli-anything` parity vs MCP (`rust-fs-mcp` + `mcp-core-rs`).

- 35 filesystem operations: CLI `fs ...` vs MCP `octofs_*` on identical fixtures.
- Core `sys` parity: hash/validate/sanitize/info vs `mcp-core-rs`.
- Policy checks: readonly-agent / safe-agent (--force).
- Discovery: `list --json` count and `describe` schema.

Self-contained (no dependency on `operasional/`), so it can run in CI.
"""

from __future__ import annotations

import json
import os
import selectors
import shutil
import subprocess
import sys
import time
from pathlib import Path

ROOT = str(Path(__file__).resolve().parents[1])
CLI = f"{ROOT}/bin/cli-anything"
FS_BIN = f"{ROOT}/bin/rust-fs-mcp"
CORE_BIN = f"{ROOT}/bin/mcp-core-rs"
POLICY = f"{ROOT}/config/cli_anything_policy.json"

GIT_ENV = {
    "GIT_AUTHOR_NAME": "Contract",
    "GIT_AUTHOR_EMAIL": "contract@example.com",
    "GIT_COMMITTER_NAME": "Contract",
    "GIT_COMMITTER_EMAIL": "contract@example.com",
    "GIT_AUTHOR_DATE": "2020-01-01T00:00:00+00:00",
    "GIT_COMMITTER_DATE": "2020-01-01T00:00:00+00:00",
}


class Client:
    """Minimal JSON-RPC stdio client for Rust MCP binaries."""

    def __init__(self, binary: str, args: list[str], cwd: str, env_extra: dict[str, str]):
        env = os.environ.copy()
        env.update(env_extra)
        self.proc = subprocess.Popen(
            [binary, *args],
            cwd=cwd,
            env=env,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        self.next_id = 0
        self.buf = b""

    def send(self, method: str, params: dict | None = None, notify: bool = False) -> int | None:
        msg: dict = {"jsonrpc": "2.0", "method": method}
        if params is not None:
            msg["params"] = params
        if not notify:
            self.next_id += 1
            msg["id"] = self.next_id
        assert self.proc.stdin is not None
        self.proc.stdin.write((json.dumps(msg) + "\n").encode())
        self.proc.stdin.flush()
        return None if notify else self.next_id

    def read_response(self, want_id: int, timeout: float = 30.0) -> dict:
        sel = selectors.DefaultSelector()
        sel.register(self.proc.stdout, selectors.EVENT_READ)
        deadline = time.monotonic() + timeout
        try:
            while time.monotonic() < deadline:
                if b"\n" in self.buf:
                    line, _, self.buf = self.buf.partition(b"\n")
                    if not line.strip():
                        continue
                    obj = json.loads(line)
                    if obj.get("id") == want_id:
                        return obj
                    continue
                if sel.select(timeout=0.2):
                    chunk = os.read(self.proc.stdout.fileno(), 65536)
                    if not chunk:
                        break
                    self.buf += chunk
            raise TimeoutError(f"no response for id {want_id}")
        finally:
            sel.close()

    def request(self, method: str, params: dict | None = None) -> dict:
        msg_id = self.send(method, params)
        assert msg_id is not None
        return self.read_response(msg_id)

    def initialize(self) -> None:
        self.request(
            "initialize",
            {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {"name": "cli-contract", "version": "0"},
            },
        )
        self.send("notifications/initialized", notify=True)

    def call(self, name: str, arguments: dict) -> dict:
        resp = self.request("tools/call", {"name": name, "arguments": arguments})
        if "error" in resp:
            return {"__mcp_error__": resp["error"]}
        content = resp["result"]["content"]
        return json.loads(content[0]["text"])

    def call_text(self, name: str, arguments: dict) -> str | None:
        resp = self.request("tools/call", {"name": name, "arguments": arguments})
        if "error" in resp:
            return None
        return resp["result"]["content"][0]["text"]

    def close(self) -> None:
        try:
            self.proc.terminate()
            self.proc.wait(timeout=3)
        except Exception:  # noqa: BLE001
            self.proc.kill()


def check(cond: bool, label: str) -> None:
    if not cond:
        print(f"FAIL: {label}")
        sys.exit(1)
    print(f"ok   {label}")


def reset_workspace(ws: Path) -> None:
    shutil.rmtree(ws, ignore_errors=True)
    ws.mkdir(parents=True)
    fixture = {
        "a.txt": b"alpha\nbeta\ngamma\ndelta\n",
        "b.py": b"def foo():\n    return 'foo'\n",
        "sub/c.py": b"print('FOO')\n",
        "sub/deep/note.md": b"# note\n",
        ".hidden.py": b"hidden = True\n",
        "node_modules/pkg.js": b"ignored\n",
        "bin.dat": b"abc\x00def",
        "nonutf8.txt": b"\xff\xfeA",
        "amb.txt": b"x x\n",
    }
    for rel, data in fixture.items():
        p = ws / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(data)
    env = {**os.environ, **GIT_ENV}
    subprocess.run(["git", "init", "-q", str(ws)], check=True, env=env)
    subprocess.run(
        ["git", "-C", str(ws), "symbolic-ref", "HEAD", "refs/heads/main"], check=True, env=env
    )
    (ws / ".git" / "info" / "exclude").write_text("nonutf8.txt\n", encoding="utf-8")
    subprocess.run(["git", "-C", str(ws), "config", "user.name", "Contract"], check=True, env=env)
    subprocess.run(
        ["git", "-C", str(ws), "config", "user.email", "contract@example.com"], check=True, env=env
    )
    subprocess.run(["git", "-C", str(ws), "add", "-A"], check=True, env=env)
    subprocess.run(
        ["git", "-C", str(ws), "commit", "-q", "-m", "fixture", "--no-gpg-sign"],
        check=True,
        env=env,
    )


def normalize_error(err: str) -> str:
    for prefix in ("File is not valid UTF-8", "Invalid regex", "Unsafe git ref"):
        if err.startswith(prefix):
            return prefix
    return err


def normalize(value, ws: str):
    if isinstance(value, str):
        return value.replace(ws, "<WS>")
    if isinstance(value, list):
        return [normalize(v, ws) for v in value]
    if isinstance(value, dict):
        out = {}
        for key, val in value.items():
            if key == "error" and isinstance(val, str):
                out[key] = normalize_error(val)
            else:
                out[key] = normalize(val, ws)
        return out
    return value


RUST_OPS: list[tuple[str, dict]] = [
    ("octofs_tree", {"path": ".", "root": "{WS}"}),
    ("octofs_tree", {"path": ".", "root": "{WS}", "max_depth": 1}),
    (
        "octofs_tree",
        {"path": ".", "root": "{WS}", "max_depth": 2, "include_hidden": True, "max_entries": 3},
    ),
    ("octofs_read", {"path": "a.txt", "root": "{WS}"}),
    ("octofs_read", {"path": "a.txt", "root": "{WS}", "start_line": 2, "end_line": 3}),
    (
        "octofs_read",
        {"path": "a.txt", "root": "{WS}", "start_line": 1, "end_line": -1, "max_chars": 30},
    ),
    ("octofs_read", {"path": "missing.txt", "root": "{WS}"}),
    ("octofs_read", {"path": "bin.dat", "root": "{WS}"}),
    ("octofs_read", {"path": "nonutf8.txt", "root": "{WS}"}),
    ("octofs_write", {"path": "new.txt", "content": "line1\nline2\n", "root": "{WS}"}),
    ("octofs_write", {"path": "nested/dir/deep.txt", "content": "deep\n", "root": "{WS}"}),
    ("octofs_edit", {"path": "new.txt", "old_text": "line2", "new_text": "LINE2", "root": "{WS}"}),
    ("octofs_edit", {"path": "amb.txt", "old_text": "x", "new_text": "y", "root": "{WS}"}),
    (
        "octofs_edit",
        {"path": "amb.txt", "old_text": "x", "new_text": "y", "root": "{WS}", "replace_all": True},
    ),
    ("octofs_edit", {"path": "new.txt", "old_text": "nope", "new_text": "z", "root": "{WS}"}),
    ("octofs_edit", {"path": "nonutf8.txt", "old_text": "A", "new_text": "B", "root": "{WS}"}),
    ("octofs_patch", {"path": "a.txt", "patch": "@@ -2,1 +2,1 @@\n-beta\n+BETA\n", "root": "{WS}"}),
    ("octofs_patch", {"path": "a.txt", "patch": "@@ -2,1 +2,1 @@\n-WRONG\n+X\n", "root": "{WS}"}),
    ("octofs_patch", {"path": "a.txt", "patch": "@@ -2,2 +2,2 @@\n-beta\n+BETA\n", "root": "{WS}"}),
    ("octofs_patch", {"path": "a.txt", "patch": "no hunks", "root": "{WS}"}),
    ("octofs_search", {"pattern": "foo", "path": ".", "root": "{WS}"}),
    (
        "octofs_search",
        {
            "pattern": "FOO",
            "path": ".",
            "root": "{WS}",
            "glob": "*.py",
            "case_sensitive": True,
            "max_results": 1,
        },
    ),
    ("octofs_search", {"pattern": "(unclosed", "path": ".", "root": "{WS}"}),
    ("octofs_search", {"pattern": "foo", "path": "nope", "root": "{WS}"}),
    ("octofs_find", {"pattern": "*.py", "path": ".", "root": "{WS}"}),
    ("octofs_find", {"pattern": "sub/*", "path": ".", "root": "{WS}"}),
    ("octofs_find", {"pattern": "*", "path": ".", "root": "{WS}", "max_results": 2}),
    ("octofs_tree", {"path": "a.txt", "root": "{WS}"}),
    ("octofs_git", {"root": "{WS}", "subcommand": "status"}),
    ("octofs_git", {"root": "{WS}", "subcommand": "log", "limit": 5}),
    ("octofs_git", {"root": "{WS}", "subcommand": "branch"}),
    ("octofs_git", {"root": "{WS}", "subcommand": "show", "ref": "HEAD"}),
    ("octofs_git", {"root": "{WS}", "subcommand": "diff"}),
    ("octofs_git", {"root": "{WS}", "subcommand": "push"}),
    ("octofs_git", {"root": "{WS}", "subcommand": "log", "ref": "-c"}),
]


def run_cli(args: list[str], env_extra: dict[str, str]) -> tuple[int, dict]:
    env = os.environ.copy()
    env.update(env_extra)
    proc = subprocess.run(
        [CLI, *args],
        cwd=ROOT,
        env=env,
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )
    out = proc.stdout.strip() or proc.stderr.strip()
    try:
        value = json.loads(out)
    except json.JSONDecodeError:
        value = {"status": "error", "error": out}
    return proc.returncode, value


def mcp_to_cli(tool: str, args: dict) -> list[str]:
    a = dict(args)
    root = a.pop("root", None)
    if tool == "octofs_tree":
        argv = ["fs", "tree", a.pop("path", ".")]
        if root:
            argv += ["--root", root]
        if "max_depth" in a:
            argv += ["--max-depth", str(a["max_depth"])]
        if a.get("include_hidden"):
            argv.append("--include-hidden")
        if "max_entries" in a:
            argv += ["--max-entries", str(a["max_entries"])]
        return argv
    if tool == "octofs_read":
        argv = ["fs", "read", a.pop("path")]
        if root:
            argv += ["--root", root]
        if "start_line" in a:
            argv += ["--start-line", str(a["start_line"])]
        if "end_line" in a:
            argv += ["--end-line", str(a["end_line"])]
        if "max_chars" in a:
            argv += ["--max-chars", str(a["max_chars"])]
        return argv
    if tool == "octofs_write":
        argv = ["fs", "write", a.pop("path"), "--content", a.pop("content")]
        if root:
            argv += ["--root", root]
        return argv
    if tool == "octofs_edit":
        argv = [
            "fs",
            "edit",
            a.pop("path"),
            "--old-text",
            a.pop("old_text"),
            "--new-text",
            a.pop("new_text"),
        ]
        if root:
            argv += ["--root", root]
        if a.get("replace_all"):
            argv.append("--replace-all")
        return argv
    if tool == "octofs_patch":
        argv = ["fs", "patch", a.pop("path"), "--patch", a.pop("patch")]
        if root:
            argv += ["--root", root]
        return argv
    if tool == "octofs_search":
        argv = ["fs", "search", a.pop("pattern"), a.pop("path")]
        if root:
            argv += ["--root", root]
        if "glob" in a:
            argv += ["--glob", a["glob"]]
        if a.get("case_sensitive"):
            argv.append("--case-sensitive")
        if "max_results" in a:
            argv += ["--max-results", str(a["max_results"])]
        if a.get("include_hidden"):
            argv.append("--include-hidden")
        return argv
    if tool == "octofs_find":
        argv = ["fs", "find", a.pop("pattern"), a.pop("path")]
        if root:
            argv += ["--root", root]
        if "max_results" in a:
            argv += ["--max-results", str(a["max_results"])]
        if a.get("include_hidden"):
            argv.append("--include-hidden")
        return argv
    if tool == "octofs_git":
        argv = ["fs", "git", "--root", root or "."]
        if "subcommand" in a:
            argv += ["--subcommand", a["subcommand"]]
        if "ref" in a:
            argv += ["--ref", a["ref"]]
        if "path" in a:
            argv += ["--path", a["path"]]
        if "limit" in a:
            argv += ["--limit", str(a["limit"])]
        if a.get("staged"):
            argv.append("--staged")
        return argv
    raise AssertionError(f"unmapped tool: {tool}")


def run_cli_ops(ws: Path, audit_dir: Path) -> list[dict]:
    env = {"MCP_ROOT": str(audit_dir), "ALLOWED_DIRECTORIES": json.dumps([str(ws)])}
    out: list[dict] = []
    for tool, template in RUST_OPS:
        args = json.loads(json.dumps(template).replace("{WS}", str(ws)))
        _rc, value = run_cli([*mcp_to_cli(tool, args), "--json"], env)
        out.append(value)
    return out


def run_mcp_ops(ws: Path, audit_dir: Path) -> list[dict]:
    env = {"MCP_ROOT": str(audit_dir), "ALLOWED_DIRECTORIES": json.dumps([str(ws)])}
    client = Client(FS_BIN, ["--toolset", "octofs"], cwd=str(ws), env_extra=env)
    try:
        client.initialize()
        out: list[dict] = []
        for tool, template in RUST_OPS:
            args = json.loads(json.dumps(template).replace("{WS}", str(ws)))
            result = client.call(tool, args)
            result.pop("hindsight", None)
            out.append(result)
        return out
    finally:
        client.close()


def core_parity() -> None:
    env = {"MCP_ROOT": "/tmp/cli-anything-contract-audit", "ALLOWED_DIRECTORIES": '["/tmp"]'}
    client = Client(CORE_BIN, [], cwd=ROOT, env_extra=env)
    try:
        client.initialize()

        _rc, cli_hash = run_cli(["sys", "hash", "hello", "--json"], env)
        mcp_hash = client.call_text("hash_string", {"text": "hello", "algorithm": "sha256"})
        check(cli_hash.get("hash") == mcp_hash, "sys hash parity")

        _rc, cli_val = run_cli(
            ["sys", "validate", "a@b.com", "--schema-type", "email", "--json"], env
        )
        mcp_val = client.call("validate_input", {"value": "a@b.com", "schema_type": "email"})
        check(cli_val == mcp_val, "sys validate parity")

        _rc, cli_san = run_cli(["sys", "sanitize", "a<b>c", "--json"], env)
        mcp_san = client.call_text("sanitize_string", {"text": "a<b>c"})
        check(cli_san.get("sanitized") == mcp_san, "sys sanitize parity")

        _rc, cli_info = run_cli(["sys", "info", "--json"], env)
        mcp_info = client.call("get_system_info", {})
        for key in ("os", "architecture", "hostname", "cpu_cores"):
            check(cli_info.get(key) == mcp_info.get(key), f"sys info parity: {key}")
    finally:
        client.close()


def policy_checks(ws: Path, audit_dir: Path) -> None:
    env = {
        "MCP_ROOT": str(audit_dir),
        "ALLOWED_DIRECTORIES": json.dumps([str(ws)]),
        "CLI_ANYTHING_POLICY": POLICY,
    }
    target = str(ws / "policy.txt")

    rc, value = run_cli(
        ["--agent", "readonly-agent", "fs", "write", target, "--content", "x", "--json"], env
    )
    check(
        rc != 0 and "not allowed by policy" in value.get("error", ""),
        "policy readonly-agent denies write",
    )

    rc, value = run_cli(
        ["--agent", "safe-agent", "fs", "write", target, "--content", "x", "--json"], env
    )
    check(
        rc != 0 and "requires --force" in value.get("error", ""),
        "policy safe-agent requires --force",
    )

    rc, value = run_cli(
        ["--agent", "safe-agent", "--force", "fs", "write", target, "--content", "x", "--json"],
        env,
    )
    check(rc == 0 and value.get("status") == "ok", "policy safe-agent allows write with --force")

    rc, value = run_cli(
        ["--agent", "safe-agent", "bridge", "mikrotik", "identity", "--json"], env
    )
    check(
        rc != 0 and "denied by policy" in value.get("error", ""),
        "policy safe-agent denies bridge",
    )


def discovery_checks() -> None:
    rc, value = run_cli(["list", "--json"], {})
    check(rc == 0 and value.get("command_count") == 56, "discovery list has 56 commands")

    rc, value = run_cli(["describe", "fs tree", "--json"], {})
    check(
        rc == 0 and value.get("name") == "fs tree" and value.get("schema_version") == "1",
        "discovery describe fs tree",
    )


def main() -> None:
    ws = Path(f"/tmp/cli-anything-contract-{os.getpid()}")
    audit_dir = Path(f"/tmp/cli-anything-contract-audit-{os.getpid()}")
    shutil.rmtree(audit_dir, ignore_errors=True)
    audit_dir.mkdir(parents=True, exist_ok=True)

    reset_workspace(ws)
    mcp_raw = run_mcp_ops(ws, audit_dir)
    mcp = [normalize(item, str(ws)) for item in mcp_raw]

    reset_workspace(ws)
    cli_raw = run_cli_ops(ws, audit_dir)
    cli = [normalize(item, str(ws)) for item in cli_raw]

    mismatches = 0
    for idx, (tool, _args) in enumerate(RUST_OPS):
        if mcp[idx] != cli[idx]:
            mismatches += 1
            print(f"FAIL [{idx}] {tool}")
            print("  mcp:", json.dumps(mcp[idx], ensure_ascii=False))
            print("  cli:", json.dumps(cli[idx], ensure_ascii=False))
        else:
            print(f"ok   [{idx:02d}] {tool}")

    core_parity()
    policy_checks(ws, audit_dir)
    discovery_checks()

    shutil.rmtree(ws, ignore_errors=True)
    shutil.rmtree(audit_dir, ignore_errors=True)
    if mismatches:
        print(f"CLI CONTRACT FAILED: {mismatches}/{len(RUST_OPS)} mismatches")
        sys.exit(1)
    print(f"CLI CONTRACT OK ({len(RUST_OPS)} fs operations identical + core/policy/discovery)")


if __name__ == "__main__":
    main()
