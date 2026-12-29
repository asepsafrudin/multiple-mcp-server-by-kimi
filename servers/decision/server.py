"""MCP SemIf (JEV-CPU) Decision Server entrypoint."""

from __future__ import annotations

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

import time

from fastmcp import FastMCP

from shared.logging import configure_logging

configure_logging()

mcp = FastMCP(
    name="mcp-decision-server",
    instructions=(
        "Node keputusan SemIf. Lakukan triage, berikan level keamanan, "
        "dan skor kepastian (confidence) sebelum task diberikan ke Orchestrator."
    ),
)

# Placeholder untuk model ringan (Qwen3-0.6B) yang akan jalan murni di CPU.
# Untuk saat ini, menggunakan heuristik simulasi latensi (1.1 - 1.2 detik)
# dan memanggil Ollama fallback bila dibutuhkan.


import os
import httpx
import json
import asyncio

@mcp.tool()
async def decision_triage(task_description: str) -> dict:
    """
    Menganalisis instruksi/tugas dan mengembalikan klasifikasi, tipe routing agen,
    dan confidence score. Menghubungi Ollama API untuk keputusan berbasis LLM.
    """
    start_time = time.time()
    
    # 1. Panggil LLM via Ollama untuk mendapatkan klasifikasi terstruktur
    ollama_url = os.environ.get("OLLAMA_URL", "http://localhost:11434")
    decision_model = os.environ.get("DECISION_MODEL", "qwen2.5:0.5b") # Qwen3-0.6B equivalent
    
    prompt = f"""
    Analyze the following user task and provide a JSON response. 
    You must classify the task for an autonomous agent framework.
    Task: "{task_description}"
    
    The JSON must have the following structure:
    {{
        "agent_target": "omp_coding_agent" | "human_escalation" | "maf_review_agent" | "mcp_bridge_agent",
        "risk_level": "low" | "medium" | "high",
        "confidence": <float between 0.0 and 1.0>,
        "needs_clarification": <boolean>,
        "clarification_questions": [<list of string questions if clarification is needed>]
    }}
    """
    
    try:
        async with httpx.AsyncClient(timeout=10.0) as client:
            response = await client.post(
                f"{ollama_url}/api/generate",
                json={
                    "model": decision_model,
                    "prompt": prompt,
                    "stream": False,
                    "format": "json"
                }
            )
            response.raise_for_status()
            data = response.json()
            parsed = json.loads(data["response"])
            
            agent_target = parsed.get("agent_target", "omp_coding_agent")
            risk_level = parsed.get("risk_level", "low")
            confidence = float(parsed.get("confidence", 0.5))
            needs_clarification = bool(parsed.get("needs_clarification", False))
            clarification_questions = parsed.get("clarification_questions", [])
            model_used = decision_model
            
    except Exception as exc:
        # Fallback to heuristics mode if LLM is unavailable or fails
        description_lower = task_description.lower()
        agent_target = "omp_coding_agent"
        risk_level = "low"
        confidence = 0.85
        needs_clarification = False
        clarification_questions = []
        model_used = "heuristic_fallback"

        if len(description_lower.split()) < 5 or "buat web" in description_lower or "bikin aplikasi" in description_lower:
            confidence = 0.4
            needs_clarification = True
            clarification_questions.append("Framework Frontend apa yang ingin Anda gunakan?")
            clarification_questions.append("Teknologi Backend/Database apa yang Anda preferensikan?")
            agent_target = "human_escalation"
        elif any(kw in description_lower for kw in ["rm -rf", "delete database", "drop table", "format"]):
            risk_level = "high"
            confidence = 0.99
            agent_target = "human_escalation"
        elif any(kw in description_lower for kw in ["review", "check pr", "audit"]):
            agent_target = "maf_review_agent"
            confidence = 0.92
        elif any(kw in description_lower for kw in ["routeros", "mikrotik", "gmail", "telegram"]):
            agent_target = "mcp_bridge_agent"
            confidence = 0.88

    latency = time.time() - start_time

    return {
        "status": "clarification_needed" if needs_clarification else "triaged",
        "agent_target": agent_target,
        "risk_level": risk_level,
        "confidence": confidence,
        "needs_clarification": needs_clarification,
        "clarification_questions": clarification_questions,
        "latency_seconds": round(latency, 2),
        "model": model_used,
    }


def main() -> None:
    from shared.server_runner import run

    # Standar port untuk decision (SemIf) adalah 8080 di Arsitektur
    run(mcp)


if __name__ == "__main__":
    main()
