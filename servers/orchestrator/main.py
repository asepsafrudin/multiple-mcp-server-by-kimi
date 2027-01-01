"""Orchestrator MAF (Master Agentic Framework) Server — fail-fast, no silent fallback.

TASK-143 — Audit Top 10 Critical Finding #1.

Previous behaviour (BUG): if `agent_framework` was missing, the server fell back
to mock classes that silently swallowed every request (no error, no log, no
response). This caused data corruption in production because clients received
"successful" responses that contained no real result.

New behaviour (FIX): the orchestrator now FAIL-FAST. If any required dependency
or environment variable is missing, the process exits with a clear error
message before binding the stdio transport.

Backward compatibility: set `ALLOW_MOCK_FALLBACK=1` to restore the legacy
mock behaviour. Default is OFF. This is intended only for local development
and tests; production deployments MUST run without the env var.
"""

from __future__ import annotations

import asyncio
import os
import sys
from urllib.parse import urlparse

DEFAULT_BASE_URL = "http://localhost:11434/v1"

# MCP Suite endpoints consumed by the MAF Orchestrator (Lapisan 1 -> Lapisan 5).
# Keep in sync with scripts/start-all.sh.
MCP_SERVER_ENDPOINTS: tuple[tuple[str, str], ...] = (
    ("memory", "http://127.0.0.1:8001/sse"),
    ("knowledge", "http://127.0.0.1:8002/sse"),
    ("skills", "http://127.0.0.1:8003/sse"),
    ("bridge_gmail", "http://127.0.0.1:8004/sse"),
    ("bridge_telegram", "http://127.0.0.1:8005/sse"),
    ("bridge_gemini", "http://127.0.0.1:8006/sse"),
    ("bridge_vision", "http://127.0.0.1:8007/sse"),
    ("bridge_mikrotik", "http://127.0.0.1:8008/sse"),
    ("octofs", "http://127.0.0.1:8010/mcp"),
    # Lapisan Keputusan (SemIf / JEV-CPU) berjalan di CPU
    ("semif_decision", "http://127.0.0.1:8080/mcp"),
)


def build_mcp_tools() -> list[object]:
    """Instantiate one MAF MCP tool per endpoint in MCP_SERVER_ENDPOINTS."""
    return [MCPStreamableHTTPTool(name=name, url=url) for name, url in MCP_SERVER_ENDPOINTS]


def _maybe_mock_dependencies() -> tuple[type, type, type]:
    """Return (Agent, MCPStreamableHTTPTool, OpenAIChatClient) — either real or legacy mock.

    Returns the real classes from `agent_framework` if available. If the import
    fails AND the operator explicitly opted in to legacy behaviour via the
    `ALLOW_MOCK_FALLBACK=1` environment variable, returns the deprecated mock
    classes and prints a loud warning to stderr. Otherwise raises RuntimeError
    so the orchestrator exits non-zero at startup.

    Raises:
        RuntimeError: if `agent_framework` is missing and ALLOW_MOCK_FALLBACK is not set.
    """
    try:
        from agent_framework import Agent, MCPStreamableHTTPTool  # type: ignore[import-not-found]
        from agent_framework.openai import OpenAIChatClient  # type: ignore[import-not-found]

        return Agent, MCPStreamableHTTPTool, OpenAIChatClient
    except ImportError as exc:
        if os.environ.get("ALLOW_MOCK_FALLBACK") == "1":
            sys.stderr.write(
                "WARNING: ALLOW_MOCK_FALLBACK=1 — using LEGACY mock classes. "
                "Server will not respond to requests. This mode is DEPRECATED and "
                "will be removed in v1.0. See TASK-143.\n"
            )

            class MCPStreamableHTTPTool:  # type: ignore[no-redef]
                def __init__(self, name: str, url: str) -> None:
                    self.name = name
                    self.url = url

            class OpenAIChatClient:  # type: ignore[no-redef]
                pass

            class Agent:  # type: ignore[no-redef]
                def __init__(
                    self,
                    client: object,
                    name: str,
                    instructions: str,
                    tools: list[object],
                ) -> None:
                    self.client = client
                    self.name = name
                    self.instructions = instructions
                    self.tools = tools

                def as_mcp_server(self) -> object:
                    class MockServer:
                        def create_initialization_options(self) -> dict[str, object]:
                            return {}

                        async def run(
                            self,
                            r: object,
                            w: object,
                            options: object,
                        ) -> None:
                            # Legacy silent fallback — kept only for backward
                            # compatibility under ALLOW_MOCK_FALLBACK=1.
                            return None

                    return MockServer()

            return Agent, MCPStreamableHTTPTool, OpenAIChatClient

        raise RuntimeError(
            "agent_framework is required but not installed.\n"
            "Install with one of:\n"
            '  pip install -e ".[agents]"   (uses pyproject.toml extras)\n'
            "  pip install agent-framework\n"
            f"Original ImportError: {exc}\n"
            "If you intentionally want the legacy silent mock for local dev, "
            "set ALLOW_MOCK_FALLBACK=1 (deprecated, will be removed in v1.0)."
        ) from exc


# Resolve dependencies once at module import — fail-fast at startup, not per-request.
Agent, MCPStreamableHTTPTool, OpenAIChatClient = _maybe_mock_dependencies()


def _resolve_base_url() -> str:
    """Return a validated OPENAI_BASE_URL.

    Returns:
        The configured base URL, or DEFAULT_BASE_URL when unset.

    Raises:
        RuntimeError: if the configured value is not a well-formed http(s) URL.
    """
    base_url = os.environ.get("OPENAI_BASE_URL", DEFAULT_BASE_URL)
    parsed = urlparse(base_url)
    if parsed.scheme not in {"http", "https"} or not parsed.netloc:
        raise RuntimeError(
            "Orchestrator preflight failed: OPENAI_BASE_URL is not a valid URL.\n"
            f"  got: {base_url!r}\n"
            "  expected e.g. http://localhost:11434/v1 (Ollama) or "
            "https://api.openai.com/v1\n"
            "Copy .env.example to .env and set a valid value, then retry."
        )
    return base_url


def preflight_check() -> None:
    """Validate required environment variables before the server starts.

    Checks performed:
      * ``OPENAI_BASE_URL`` must be a well-formed ``http(s)`` URL.
      * ``OPENAI_API_KEY`` must be set, unless a local Ollama base URL is in
        use — in which case a placeholder is injected automatically.

    Raises:
        RuntimeError: if a required environment variable is missing or invalid.
    """
    required: dict[str, str] = {
        # Ollama default is acceptable for local dev. For hosted providers,
        # operators must set the corresponding key (e.g. OPENAI_API_KEY).
        "OPENAI_API_KEY": (
            "Chat model API key. For local Ollama set to 'ollama'. "
            "For hosted providers set the provider-specific key."
        ),
    }

    # Validate OPENAI_BASE_URL up-front so a typo fails at startup rather than
    # surfacing later as an opaque connection error on the first LLM call.
    base_url = _resolve_base_url()

    # If using Ollama locally, OPENAI_API_KEY is not strictly required.
    if ("localhost:11434" in base_url or "127.0.0.1:11434" in base_url) and not os.environ.get(
        "OPENAI_API_KEY"
    ):
        # Local Ollama — API key may be any non-empty placeholder.
        os.environ["OPENAI_API_KEY"] = "ollama"

    missing = [(k, desc) for k, desc in required.items() if not os.environ.get(k)]
    if missing:
        details = "\n".join(f"  - {k}: {desc}" for k, desc in missing)
        raise RuntimeError(
            f"Orchestrator preflight failed. Missing environment variables:\n{details}\n"
            "Copy .env.example to .env and set the required values, then retry."
        )


async def run_maf_server() -> None:
    """Menjalankan Orchestrator agen MAF menggunakan koneksi stdio."""

    # Run preflight checks first — fail-fast at startup, not per-request.
    preflight_check()

    # Import stdio_server AFTER preflight so we don't bind the transport if
    # configuration is invalid. This keeps error reporting on stderr clean.
    from mcp.server.stdio import stdio_server

    # Inisialisasi Tools untuk connect ke server eksisting (SSE)
    # Server kita jalan di port tersebut sesuai skema
    tools = build_mcp_tools()

    # Inisiasi MAF Agent (Lapisan 1: Orkestrasi)
    agent = Agent(
        client=OpenAIChatClient(
            model=os.environ.get("ORCHESTRATOR_MODEL", "llama3.2"),
            base_url=_resolve_base_url(),
            api_key=os.environ["OPENAI_API_KEY"],
        ),
        name="MAF_Orchestrator",
        instructions=(
            "Anda adalah node Orchestrator (MAF) di puncak Arsitektur 5-Lapis.\n"
            "Alur kerja Anda (Triage -> Coding -> Hindsight):\n"
            "1. Triage: Panggil 'semif_decision' untuk routing, guardrails, & klasifikasi "
            "tugas awal. Jika Qwen3-0.6B ragu (confidence < 0.5), eskalasi ke Human-in-the-loop.\n"
            "2. Memori: Akses Hindsight Memory melalui server 'memory' (retain, reflect, "
            "search_advice) untuk memanggil Mental Models & Observations.\n"
            "   - At the start of each phase, inject relevant hindsight advice using "
            "`hindsight_search_advice(task=\"...\", limit=3)` to inform the agent of "
            "relevant lessons and patterns.\n"
            "3. Execution: Delegasikan instruksi koding kepada `smolagents CodeAgent` murni "
            "via run_shell python atau serahkan pada e2b sandbox. Panduan cara koding dapat "
            "dibaca dari folder `skills/` (Hugging Face SKILL.md). Gunakan MCP Bridge untuk "
            "kapabilitas eksternal (Mis. MikroTik).\n"
            "4. File & Git: gunakan server 'octofs' (octofs_tree, octofs_read, octofs_write, "
            "octofs_edit, octofs_patch, octofs_search, octofs_find, octofs_git) untuk operasi "
            "file yang sandboxed ke ALLOWED_DIRECTORIES dan teraudit. Panduan: "
            "skills/octofs_coding_agent/SKILL.md atau skill_recall('octofs')."
        ),
        tools=tools,
    )

    # Bungkus sebagai MCP Server
    server = agent.as_mcp_server()

    # Startup banner — useful for log-based detection of orchestrator readiness.
    sys.stderr.write(
        f"[MAF_Orchestrator] starting: model={os.environ.get('ORCHESTRATOR_MODEL', 'llama3.2')}, "
        f"tools={len(tools)}, mock_fallback={'on' if os.environ.get('ALLOW_MOCK_FALLBACK') == '1' else 'off'}\n"
    )

    # Jalankan stdio loop
    async with stdio_server() as (read_stream, write_stream):
        await server.run(read_stream, write_stream, server.create_initialization_options())


def main() -> None:
    """Entry point — convert startup failures into non-zero exit codes."""
    try:
        asyncio.run(run_maf_server())
    except RuntimeError as exc:
        sys.stderr.write(f"FATAL: Orchestrator failed to start: {exc}\n")
        sys.exit(1)
    except KeyboardInterrupt:
        sys.stderr.write("[MAF_Orchestrator] interrupted, shutting down.\n")
        sys.exit(0)


if __name__ == "__main__":
    main()
