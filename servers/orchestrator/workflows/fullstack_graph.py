import asyncio
import uuid
from dataclasses import dataclass, field
from typing import Literal

from servers.core.sandbox import PersistentDockerSandbox
from shared.logging import get_logger

logger = get_logger("mcp.orchestrator.workflows.fullstack")


@dataclass
class WorkflowState:
    task_description: str
    current_phase: Literal["ARCHITECT", "BACKEND", "FRONTEND", "QA", "WAITING_APPROVAL", "DONE"] = (
        "ARCHITECT"
    )
    hitl_approved: bool = False
    context_summaries: list[str] = field(default_factory=list)
    recent_errors: list[str] = field(default_factory=list)
    qa_retry_count: int = 0
    max_retries: int = 2
    # Observability & Cost Telemetry
    total_prompt_tokens: int = 0
    total_completion_tokens: int = 0
    total_execution_time_seconds: float = 0.0
    phase_metrics: dict = field(default_factory=dict)


class FullstackAgenticWorkflow:
    """
    Deterministic State Machine for Full-Stack App Development.
    Protects against Context Bloat, infinite loops, and RAG Poisoning.
    """

    def __init__(self, ui_mode: bool = False) -> None:
        self.ui_mode = ui_mode
        self.hitl_event: asyncio.Event | None = None
        self.hitl_decision: str | None = None
        self.hitl_feedback: str | None = None
        if self.ui_mode:
            self.hitl_event = asyncio.Event()
        self.latest_state: WorkflowState | None = None

    async def run_architect_phase(self, state: WorkflowState) -> WorkflowState:
        logger.info("Executing Architect Phase (RAG Retrieval & Planning)")
        from servers.orchestrator.workflows.fullstack_agents import (
            create_architect_agent,
            semif_validation_gate,
        )

        agent = create_architect_agent()
        # Ensure we run this async if needed. smolagents run() is synchronous.
        loop = asyncio.get_running_loop()
        try:
            # We pass the state to the agent
            blueprint = await loop.run_in_executor(
                None, agent.run, f"Tugas: {state.task_description}"
            )
            blueprint_str = str(blueprint)

            # SemIf Validation Gate (Mitigasi RAG Poisoning)
            is_valid = await semif_validation_gate(blueprint_str)
            if not is_valid:
                state.recent_errors.append(
                    "Architect blueprint failed validation gate (Poisoning Detected)."
                )
                state.current_phase = "DONE"
                return state

            state.context_summaries.append(f"Blueprint created: {blueprint_str[:200]}...")
            # We can store the full blueprint in context or state
            state.task_description += f"\n\nBLUEPRINT:\n{blueprint_str}"
            state.current_phase = "BACKEND"
        except Exception as exc:  # noqa: BLE001
            logger.error(f"Error in Architect Phase: {exc}")
            state.recent_errors.append(f"Architect Phase Error: {exc}")
            state.current_phase = "DONE"

        return state

    async def run_backend_phase(self, state: WorkflowState) -> WorkflowState:
        logger.info("Executing Backend Phase (Logic & API)")
        from servers.orchestrator.workflows.fullstack_agents import create_backend_agent

        agent = create_backend_agent()
        loop = asyncio.get_running_loop()
        try:
            result = await loop.run_in_executor(
                None,
                agent.run,
                f"Ikuti blueprint ini dan kerjakan bagian backend:\n{state.task_description}",
            )
            state.context_summaries.append(f"Backend logic implemented: {str(result)[:200]}...")
            state.current_phase = "FRONTEND"
        except Exception as exc:  # noqa: BLE001
            logger.error(f"Error in Backend Phase: {exc}")
            state.recent_errors.append(f"Backend Phase Error: {exc}")
            state.current_phase = "DONE"

        return state

    async def run_frontend_phase(self, state: WorkflowState) -> WorkflowState:
        logger.info("Executing Frontend Phase (UI Components)")
        from servers.orchestrator.workflows.fullstack_agents import create_frontend_agent

        agent = create_frontend_agent()
        loop = asyncio.get_running_loop()
        try:
            result = await loop.run_in_executor(
                None,
                agent.run,
                f"Ikuti blueprint ini dan kerjakan bagian frontend:\n{state.task_description}",
            )
            state.context_summaries.append(f"Frontend logic implemented: {str(result)[:200]}...")
            state.current_phase = "QA"
        except Exception as exc:  # noqa: BLE001
            logger.error(f"Error in Frontend Phase: {exc}")
            state.recent_errors.append(f"Frontend Phase Error: {exc}")
            state.current_phase = "DONE"

        return state

    async def run_qa_phase(
        self, state: WorkflowState, sandbox: PersistentDockerSandbox
    ) -> WorkflowState:
        logger.info(f"Executing QA Phase (Testing in Sandbox) - Retry: {state.qa_retry_count}")
        # Eksekusi QA dibatasi Regex Whitelist dan dilempar ke Persistent Docker
        result = await sandbox.execute("npm run test || pytest")

        is_success = result.get("success", False)

        if is_success:
            logger.info("QA Passed. Logging success to Hindsight Memory.")
            from servers.orchestrator.workflows.fullstack_agents import create_qa_agent

            agent = create_qa_agent()
            loop = asyncio.get_running_loop()
            try:
                await loop.run_in_executor(
                    None, agent.run, "Simpan success test_results ini ke memory."
                )
            except Exception as exc:  # noqa: BLE001
                logger.warning(f"Gagal menyimpan success test_results ke memory: {exc}")
            state.current_phase = "DONE"
        else:
            state.qa_retry_count += 1
            if state.qa_retry_count > state.max_retries:
                logger.error("Circuit Breaker Tripped! Max retries reached.")
                state.current_phase = "DONE"  # Halt execution
            else:
                logger.warning("QA failed. Routing back to BACKEND.")
                state.recent_errors.append(f"Test failed output: {result.get('stdout', '')[:200]}")
                state.current_phase = "BACKEND"

        return state

    async def run_hitl_approval_phase(self, state: WorkflowState) -> WorkflowState:
        logger.info("Executing HITL Approval Phase (Human-in-the-loop Gate)")

        if self.ui_mode:
            if self.hitl_event is None:
                raise RuntimeError("HITL event is not initialized")
            logger.info("Waiting for UI HITL Approval (Paused)...")
            self.hitl_event.clear()
            await self.hitl_event.wait()
            user_input = self.hitl_decision
            feedback = self.hitl_feedback
        else:
            print("\n" + "=" * 50)
            print("🚨 HUMAN-IN-THE-LOOP APPROVAL GATE 🚨")
            print(f"Task: {state.task_description}")
            print("Summary of actions:")
            for summary in state.context_summaries:
                print(f" - {summary}")
            print("=" * 50)
            user_input = input("Proceed with applying these changes? (y/n/steer): ").strip().lower()
            feedback = None

        if user_input in ["y", "yes", "approve"]:
            logger.info("Human approved the changes.")
            state.hitl_approved = True
            state.current_phase = "DONE"
        elif user_input == "steer":
            if not feedback:
                feedback = input("Provide steering feedback: ")
            logger.info(f"Human provided feedback: {feedback}")
            state.recent_errors.append(f"Human Feedback: {feedback}")
            state.qa_retry_count = 0  # reset retries
            state.current_phase = "ARCHITECT"  # go back to planner
        else:
            logger.info("Human rejected the changes. Workflow aborted.")
            state.hitl_approved = False
            state.current_phase = "DONE"

        return state

    # Hooks for broadcasting
    async def _broadcast_state(self, state: WorkflowState) -> None:
        if not self.ui_mode:
            return
        # A simple hook to let FastAPI know the state has updated
        # In actual prod, we might push to redis pubsub
        self.latest_state = state

    async def execute(self, task_description: str) -> WorkflowState:
        state = WorkflowState(task_description=task_description)

        # Inisiasi Lifecycle Sandbox Persisten (Dibangun sekali per sesi)
        sandbox = PersistentDockerSandbox(session_id=str(uuid.uuid4())[:8])
        await sandbox.start()

        import time

        start_time_total = time.time()
        try:
            while state.current_phase != "DONE":
                phase_start = time.time()
                current_p = state.current_phase

                if state.current_phase == "ARCHITECT":
                    state = await self.run_architect_phase(state)
                elif state.current_phase == "BACKEND":
                    state = await self.run_backend_phase(state)
                elif state.current_phase == "FRONTEND":
                    state = await self.run_frontend_phase(state)
                elif state.current_phase == "QA":
                    state = await self.run_qa_phase(state, sandbox)
                    if state.current_phase == "DONE":
                        # Require HITL approval before actually finishing
                        state.current_phase = "WAITING_APPROVAL"
                elif state.current_phase == "WAITING_APPROVAL":
                    state = await self.run_hitl_approval_phase(state)

                phase_duration = time.time() - phase_start
                state.phase_metrics[current_p] = (
                    state.phase_metrics.get(current_p, 0.0) + phase_duration
                )
                logger.info(f"Phase {current_p} execution took {phase_duration:.2f}s")
                await self._broadcast_state(state)
        finally:
            # Hancurkan sandbox setelah tugas selesai (mencegah memory leak / dangling container)
            await sandbox.stop()

        state.total_execution_time_seconds = time.time() - start_time_total

        # Log Final Telemetry (OpenTelemetry / LangSmith Integration Placeholder)
        logger.info(f"Workflow completed. Total time: {state.total_execution_time_seconds:.2f}s.")
        logger.info(
            f"Telemetry -> Prompt Tokens: {state.total_prompt_tokens}, Completion: {state.total_completion_tokens}"
        )
        logger.info(f"Phase Breakdown: {state.phase_metrics}")

        return state


if __name__ == "__main__":
    import asyncio

    workflow = FullstackAgenticWorkflow()
    asyncio.run(workflow.execute("Build a simple CRUD API and a To-Do UI."))
