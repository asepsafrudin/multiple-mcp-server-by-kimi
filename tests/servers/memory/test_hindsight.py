"""Tests for the Hindsight memory engine (SQLite + sqlite-vec)."""

from __future__ import annotations

from servers.memory import hindsight_engine as engine


async def test_store_experience_roundtrip() -> None:
    exp = await engine.store_experience(
        "edit file app.py", "octofs_edit(...)", "error: missing", False
    )

    loaded = await engine.get_experience(exp.id)

    assert loaded is not None
    assert loaded.task_description == "edit file app.py"
    assert loaded.action_taken == "octofs_edit(...)"
    assert loaded.success is False


async def test_reflect_and_search_advice() -> None:
    exp = await engine.store_experience(
        "edit file app.py", "octofs_edit(...)", "error: old_text not found", False
    )
    learning = await engine.reflect_and_learn(
        exp.id,
        "old_text tidak ditemukan",
        "Baca file dengan octofs_read terlebih dahulu.",
    )

    results = await engine.search_advice("octofs_edit old_text", limit=3)

    assert results
    assert results[0].id == learning.id
    assert "octofs_read" in results[0].advice_for_future


async def test_ensure_db_migrates_legacy_vec_dimension() -> None:
    """A legacy FLOAT[1536] vector table must be rebuilt to the configured dimension."""
    await engine.ensure_db()
    async with engine._connect() as db:
        await db.execute("DROP TABLE hindsight_vec")
        await db.execute(
            "CREATE VIRTUAL TABLE hindsight_vec USING vec0("
            "learning_id TEXT PRIMARY KEY, embedding FLOAT[1536])"
        )
        await db.commit()

    exp = await engine.store_experience("t", "a", "o", False)
    learning = await engine.reflect_and_learn(exp.id, "lesson", "advice for legacy migration")

    results = await engine.search_advice("advice for legacy migration", limit=1)

    assert results
    assert results[0].id == learning.id
