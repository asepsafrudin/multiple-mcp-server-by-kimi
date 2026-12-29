"""MCP long-term memory server entrypoint."""

from __future__ import annotations

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from datetime import UTC

from fastmcp import FastMCP
from starlette.requests import Request
from starlette.responses import JSONResponse

from servers.memory import engine, hindsight_engine
from shared.cli_bridge import register_cli_bridge
from shared.logging import configure_logging
from shared.models import MemoryEntry

configure_logging()

mcp = FastMCP(
    name="mcp-memory-server",
    instructions=(
        "Persistent long-term memory server. Store facts, decisions, errors, "
        "context, and patterns. Use memory_recall for semantic retrieval."
    ),
)


@mcp.custom_route("/hindsight/experience", methods=["POST"])
async def hindsight_experience(request: Request) -> JSONResponse:
    """HTTP hook for out-of-process servers (e.g. rust-fs-mcp) to retain
    octofs edit/patch outcomes as Hindsight experiences.

    Payload: {tool, path, root, result, action_taken}. Returns the same small
    status dict as `servers.octofs.hindsight.retain_experience_async`.
    """
    try:
        payload = await request.json()
    except Exception as exc:  # noqa: BLE001
        return JSONResponse({"status": "error", "error": f"invalid json: {exc}"}, status_code=400)
    try:
        from servers.octofs.hindsight import retain_experience_async

        info = await retain_experience_async(
            str(payload.get("tool", "")),
            str(payload.get("path", "")),
            payload.get("root"),
            payload.get("result") or {},
            action_taken=str(payload.get("action_taken", "")),
        )
        return JSONResponse(info)
    except Exception as exc:  # noqa: BLE001
        return JSONResponse({"status": "error", "error": str(exc)}, status_code=500)


@mcp.tool()
async def memory_store(
    namespace: str,
    content: str,
    category: str = "general",
    memory_type: str = "semantic",
    validation_status: str = "pending",
    source_task_id: str | None = None,
    tags: list[str] | None = None,
    importance: int = 5,
    summary: str | None = None,
    project: str | None = None,
    source: str | None = None,
    expires_in_days: int | None = None,
) -> dict:
    """Save a memory to long-term storage.

    category: general | decision | learning | context | error | pattern
    importance: 1-10
    expires_in_days: optional TTL after which the memory is auto-deleted.
    """
    from datetime import datetime, timedelta

    expires_at = None
    if expires_in_days is not None:
        expires_at = datetime.now(UTC) + timedelta(days=expires_in_days)

    entry = MemoryEntry(
        namespace=namespace,
        content=content,
        summary=summary,
        category=category,
        memory_type=memory_type,
        validation_status=validation_status,
        source_task_id=source_task_id,
        tags=tags or [],
        importance=importance,
        source=source,
        project=project,
        expires_at=expires_at,
    )
    memory_id = await engine.store(entry)
    return {"status": "stored", "id": memory_id, "category": category, "importance": importance}


@mcp.tool()
async def memory_extract_and_store(
    namespace: str,
    conversation_text: str,
    category: str = "context",
    project: str | None = None,
) -> dict:
    """
    Mengimplementasikan arsitektur Agentic Memory populer (seperti Mem0):
    Mengekstrak 'atomic facts' atau fakta-fakta spesifik dari percakapan kasar,
    kemudian mendistribusikannya sebagai ingatan pgvector yang terpisah (granular).
    """
    import json
    import os

    import httpx

    ollama_url = os.environ.get("OLLAMA_URL", "http://localhost:11434")
    model_name = os.environ.get("OLLAMA_CHAT_MODEL", "qwen2.5:0.5b")

    prompt = f"""
    Extract atomic, concise facts from the following transcript.
    Format your response AS A STRICT JSON ARRAY of strings, containing only the concrete facts inferred.
    Example: ["The user prefers React for frontend.", "The server uses PostgreSQL.", "User's name is John."]
    
    Transcript:
    "{conversation_text}"
    
    JSON Array Output:
    """
    try:
        async with httpx.AsyncClient(timeout=15.0) as client:
            response = await client.post(
                f"{ollama_url}/api/generate",
                json={"model": model_name, "prompt": prompt, "stream": False, "format": "json"},
            )
            response.raise_for_status()
            data = response.json()
            facts = json.loads(data.get("response", "[]"))

            if not isinstance(facts, list):
                return {"status": "error", "message": "Result is not a list of facts"}

            stored_ids = []
            for fact in facts:
                if isinstance(fact, str) and len(fact) > 5:
                    # Agentic deduplication pattern (Mem0/LangGraph-style)
                    # Recall existing memories to see if this fact already exists or contradicts
                    existing_memories = await engine.recall(
                        query=fact, namespace=namespace, limit=1
                    )

                    # If we find a very similar fact (vector distance likely < 1.0 depending on embedding)
                    # We can choose to update/overwrite it instead of adding duplicate bloat
                    is_duplicate = False
                    if existing_memories:
                        sim_entry = existing_memories[0]
                        # We use simple string match or content overlap check for safety
                        # (since exact Vector distance isn't exposed in the recall return dict safely)
                        if fact.lower() in sim_entry.content.lower():
                            is_duplicate = True
                            stored_ids.append(sim_entry.id)
                            # Extend significance by bumping importance or tags
                            if "consolidated" not in sim_entry.tags:
                                new_tags = sim_entry.tags + ["consolidated"]
                                await engine.update(sim_entry.id, namespace, {"tags": new_tags})

                    if not is_duplicate:
                        entry = MemoryEntry(
                            namespace=namespace,
                            content=fact,
                            summary=None,
                            category=category,
                            memory_type="semantic",
                            validation_status="verified",
                            source_task_id=None,
                            tags=["extracted_fact"],
                            importance=5,
                            source="llm_extraction",
                            project=project,
                            expires_at=None,
                        )
                        mem_id = await engine.store(entry)
                        stored_ids.append(mem_id)

            return {"status": "success", "extracted_count": len(stored_ids), "fact_ids": stored_ids}
    except Exception as exc:  # noqa: BLE001
        return {"status": "error", "message": str(exc)}


@mcp.tool()
async def memory_recall(
    namespace: str,
    query: str,
    limit: int = 5,
    category: str | None = None,
    project: str | None = None,
    min_importance: int = 1,
) -> list[dict]:
    """Recall relevant memories using hybrid semantic + keyword search."""
    limit = min(limit, 20)
    results = await engine.recall(
        query=query,
        namespace=namespace,
        limit=limit,
        category=category,
        project=project,
        min_importance=min_importance,
    )
    if not results:
        return [{"status": "no_results", "message": f"No memories match: '{query}'"}]
    return [r.to_compact() for r in results]


@mcp.tool()
async def memory_search(
    namespace: str,
    tags: list[str] | None = None,
    category: str | None = None,
    project: str | None = None,
    since_days: int | None = None,
    limit: int = 10,
) -> list[dict]:
    """Search memories using structured filters (tags, category, project, recency)."""
    limit = min(limit, 50)
    results = await engine.search_by_filters(
        namespace=namespace,
        tags=tags,
        category=category,
        project=project,
        since_days=since_days,
        limit=limit,
    )
    if not results:
        return [{"status": "no_results", "message": "No memories match the filters."}]
    return [r.to_compact() for r in results]


@mcp.tool()
async def memory_forget(namespace: str, id: str) -> dict:
    """Delete a memory by ID."""
    deleted = await engine.delete(id, namespace)
    if deleted:
        return {"status": "deleted", "id": id}
    return {"status": "not_found", "id": id}


@mcp.tool()
async def memory_update(
    namespace: str,
    id: str,
    updates: dict,
) -> dict:
    """Update specific fields of an existing memory."""
    success = await engine.update(id, namespace, updates)
    return {"status": "updated" if success else "not_found", "id": id}


@mcp.tool()
async def memory_quantize(namespace: str, id: str, level: str = "summary") -> dict:
    """Compress a memory to 'summary' or 'compressed' level."""
    if level not in {"summary", "compressed"}:
        raise ValueError("level must be 'summary' or 'compressed'")
    success = await engine.quantize(id, namespace, level)
    return {"status": "quantized" if success else "not_found", "id": id, "level": level}


@mcp.tool()
async def memory_evaluate(namespace: str, id: str, new_status: str) -> dict:
    """Change validation status: pending | verified | rejected."""
    success = await engine.update(id, namespace, {"validation_status": new_status})
    return {"status": "evaluated" if success else "not_found", "id": id, "new_status": new_status}


@mcp.tool()
async def memory_stats(namespace: str | None = None) -> dict:
    """Return memory statistics, optionally filtered by namespace."""
    cleaned = await engine.cleanup_expired()
    stats = await engine.get_stats(namespace)
    stats["cleaned_expired"] = cleaned
    return stats


@mcp.tool()
async def hindsight_store_experience(
    task_description: str, action_taken: str, outcome: str, success: bool
) -> dict:
    """Store an agent's experience after attempting a task. Useful for learning what works and what doesn't."""
    exp = await hindsight_engine.store_experience(task_description, action_taken, outcome, success)
    return {"status": "stored", "experience_id": exp.id}


@mcp.tool()
async def hindsight_reflect_and_learn(
    experience_id: str, lesson: str, advice_for_future: str
) -> dict:
    """Derive learning from a past experience and save it as advice for similar future tasks."""
    try:
        learning = await hindsight_engine.reflect_and_learn(
            experience_id, lesson, advice_for_future
        )
        return {"status": "learned", "learning_id": learning.id}
    except Exception as e:  # noqa: BLE001
        return {"status": "error", "message": str(e)}


@mcp.tool()
async def hindsight_search_advice(current_task: str, limit: int = 3) -> list[dict]:
    """Retrieve relevant past advice and learnings when facing a new task."""
    learnings = await hindsight_engine.search_advice(current_task, limit)
    return [
        {
            "id": learning.id,
            "lesson": learning.lesson,
            "advice": learning.advice_for_future,
            "experience_id": learning.experience_id,
        }
        for learning in learnings
    ]


register_cli_bridge(
    mcp,
    {
        "memory_store": memory_store,
        "memory_extract_and_store": memory_extract_and_store,
        "memory_recall": memory_recall,
        "memory_search": memory_search,
        "memory_forget": memory_forget,
        "memory_update": memory_update,
        "memory_quantize": memory_quantize,
        "memory_evaluate": memory_evaluate,
        "memory_stats": memory_stats,
        "hindsight_store_experience": hindsight_store_experience,
        "hindsight_reflect_and_learn": hindsight_reflect_and_learn,
        "hindsight_search_advice": hindsight_search_advice,
    },
)


def main() -> None:
    from shared.server_runner import run

    run(mcp)


if __name__ == "__main__":
    main()
