"""Tests for Hindsight retention of Octofs edit/patch experiences."""

from __future__ import annotations

from pathlib import Path

from servers.memory import hindsight_engine
from servers.octofs.server import octofs_edit, octofs_patch


async def test_edit_success_is_retained_in_hindsight(tmp_path: Path, allowed_dir: Path) -> None:
    target = tmp_path / "app.py"
    target.write_text("x = 1\n", encoding="utf-8")

    result = await octofs_edit("app.py", "x = 1", "x = 2", root=str(tmp_path))

    assert result["status"] == "ok"
    hint = result["hindsight"]
    assert hint["status"] == "retained"
    experience = await hindsight_engine.get_experience(hint["experience_id"])
    assert experience is not None
    assert experience.success is True
    assert "octofs_edit" in experience.task_description
    assert "app.py" in experience.task_description
    assert "replacements=1" in experience.outcome


async def test_edit_failure_creates_learning_advice(tmp_path: Path, allowed_dir: Path) -> None:
    (tmp_path / "app.py").write_text("x = 1\n", encoding="utf-8")

    result = await octofs_edit("app.py", "missing", "x = 2", root=str(tmp_path))

    assert result["status"] == "error"
    hint = result["hindsight"]
    assert hint["status"] == "retained"
    assert hint["reflection"] == "learned"
    assert "learning_id" in hint

    learnings = await hindsight_engine.search_advice("octofs_edit old_text not found", limit=5)
    matching = next(item for item in learnings if item.id == hint["learning_id"])
    assert "octofs_read" in matching.advice_for_future


async def test_patch_context_mismatch_creates_learning_advice(
    tmp_path: Path, allowed_dir: Path
) -> None:
    (tmp_path / "app.txt").write_text("a\nb\n", encoding="utf-8")

    result = await octofs_patch("app.txt", "@@ -1,1 +1,1 @@\n-nope\n+yes\n", root=str(tmp_path))

    assert result["status"] == "error"
    hint = result["hindsight"]
    assert hint["status"] == "retained"
    assert "learning_id" in hint

    learnings = await hindsight_engine.search_advice("octofs_patch context mismatch", limit=5)
    matching = next(item for item in learnings if item.id == hint["learning_id"])
    assert "Baca ulang file" in matching.advice_for_future
