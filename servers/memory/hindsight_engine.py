"""Hindsight memory engine for agent learning (SQLite + sqlite-vec)."""

from __future__ import annotations

import uuid
from contextlib import asynccontextmanager

import aiosqlite
import sqlite_vec

from shared.config import get_settings
from shared.embeddings import get_embedding
from shared.logging import get_logger
from shared.models import HindsightExperience, HindsightLearning

logger = get_logger("mcp.memory.hindsight")

_SCHEMA_SQL = """
CREATE TABLE IF NOT EXISTS hindsight_experiences (
    id                TEXT PRIMARY KEY,
    task_description  TEXT NOT NULL,
    action_taken      TEXT NOT NULL,
    outcome           TEXT NOT NULL,
    success           INTEGER NOT NULL,
    created_at        TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS hindsight_learnings (
    id                TEXT PRIMARY KEY,
    experience_id     TEXT NOT NULL,
    lesson            TEXT NOT NULL,
    advice_for_future TEXT NOT NULL,
    created_at        TEXT NOT NULL,
    FOREIGN KEY(experience_id) REFERENCES hindsight_experiences(id) ON DELETE CASCADE
);
"""


def _vec_schema_sql(dimension: int) -> str:
    return f"""
CREATE VIRTUAL TABLE IF NOT EXISTS hindsight_vec USING vec0(
    learning_id TEXT PRIMARY KEY,
    embedding FLOAT[{dimension}]
);
"""


_db = None


@asynccontextmanager
async def _connect():
    global _db
    settings = get_settings()
    db_path = settings.hindsight_db_path
    db_path.parent.mkdir(parents=True, exist_ok=True)

    if _db is None:
        _db = await aiosqlite.connect(str(db_path), check_same_thread=False)
        _db.row_factory = aiosqlite.Row
        await _db.execute("PRAGMA foreign_keys = ON;")

        # Load extensions directly on core connection
        _db._conn.enable_load_extension(True)
        sqlite_vec.load(_db._conn)
        _db._conn.enable_load_extension(False)

    yield _db


async def _backfill_vec(db: aiosqlite.Connection, dimension: int) -> None:
    """(Re)build missing vector rows for existing learnings after a schema change."""
    cur = await db.execute("SELECT learning_id FROM hindsight_vec")
    existing = {row["learning_id"] for row in await cur.fetchall()}
    cur = await db.execute("SELECT id, advice_for_future FROM hindsight_learnings")
    rows = list(await cur.fetchall())
    rebuilt = 0
    for row in rows:
        if row["id"] in existing:
            continue
        try:
            embedding = await get_embedding(row["advice_for_future"])
        except Exception as exc:  # noqa: BLE001
            logger.warning(
                "hindsight_backfill_embedding_failed",
                learning_id=row["id"],
                error=str(exc),
            )
            continue
        if not embedding or len(embedding) != dimension:
            logger.warning(
                "hindsight_backfill_dimension_mismatch",
                learning_id=row["id"],
                got=len(embedding or []),
                expected=dimension,
            )
            continue
        await db.execute(
            "INSERT INTO hindsight_vec (learning_id, embedding) VALUES (?, ?)",
            (row["id"], sqlite_vec.serialize_float32(embedding)),
        )
        rebuilt += 1
    await db.commit()
    logger.info("hindsight_vec_checked", total_learnings=len(rows), backfilled=rebuilt)


async def ensure_db():
    dimension = get_settings().ollama_embedding_dimension
    async with _connect() as db:
        await db.executescript(_SCHEMA_SQL)
        await db.commit()

        cur = await db.execute(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'hindsight_vec'"
        )
        row = await cur.fetchone()
        existing_sql = row["sql"] if row and row["sql"] else None
        normalized = (existing_sql or "").lower().replace(" ", "")
        if existing_sql is None or f"float[{dimension}]" not in normalized:
            if existing_sql is not None:
                logger.warning(
                    "hindsight_vec_rebuild",
                    reason="embedding dimension changed",
                    dimension=dimension,
                )
                await db.execute("DROP TABLE hindsight_vec")
            await db.execute(_vec_schema_sql(dimension).strip())
            await db.commit()
            await _backfill_vec(db, dimension)


async def store_experience(
    task_description: str, action_taken: str, outcome: str, success: bool
) -> HindsightExperience:
    await ensure_db()
    exp = HindsightExperience(
        id=str(uuid.uuid4()),
        task_description=task_description,
        action_taken=action_taken,
        outcome=outcome,
        success=success,
    )
    async with _connect() as db:
        await db.execute(
            """INSERT INTO hindsight_experiences (id, task_description, action_taken, outcome, success, created_at)
               VALUES (?, ?, ?, ?, ?, ?)""",
            (
                exp.id,
                exp.task_description,
                exp.action_taken,
                exp.outcome,
                1 if exp.success else 0,
                exp.created_at.isoformat(),
            ),
        )
        await db.commit()
    return exp


async def get_experience(exp_id: str) -> HindsightExperience | None:
    await ensure_db()
    async with _connect() as db:
        cur = await db.execute("SELECT * FROM hindsight_experiences WHERE id = ?", (exp_id,))
        row = await cur.fetchone()
        if row:
            return HindsightExperience(
                id=row["id"],
                task_description=row["task_description"],
                action_taken=row["action_taken"],
                outcome=row["outcome"],
                success=bool(row["success"]),
            )
    return None


async def reflect_and_learn(exp_id: str, lesson: str, advice: str) -> HindsightLearning:
    await ensure_db()
    # Ensure experience exists
    exp = await get_experience(exp_id)
    if not exp:
        raise ValueError(f"Experience {exp_id} not found")

    dimension = get_settings().ollama_embedding_dimension
    embedding = await get_embedding(advice)
    if embedding and len(embedding) != dimension:
        logger.warning(
            "hindsight_embedding_dimension_mismatch",
            expected=dimension,
            got=len(embedding),
        )
        embedding = None

    learning = HindsightLearning(
        id=str(uuid.uuid4()),
        experience_id=exp_id,
        lesson=lesson,
        advice_for_future=advice,
        embedding=embedding,
    )

    async with _connect() as db:
        await db.execute(
            """INSERT INTO hindsight_learnings (id, experience_id, lesson, advice_for_future, created_at)
               VALUES (?, ?, ?, ?, ?)""",
            (
                learning.id,
                learning.experience_id,
                learning.lesson,
                learning.advice_for_future,
                learning.created_at.isoformat(),
            ),
        )
        if embedding:
            emb_blob = sqlite_vec.serialize_float32(embedding)
            await db.execute(
                "INSERT INTO hindsight_vec (learning_id, embedding) VALUES (?, ?)",
                (learning.id, emb_blob),
            )
        await db.commit()
    return learning


async def search_advice(current_task: str, limit: int = 3) -> list[HindsightLearning]:
    await ensure_db()

    # fallback jika tak pake model embedding / get_embedding failed, we skip vector search
    try:
        query_emb = await get_embedding(current_task)
    except Exception as e:  # noqa: BLE001
        logger.warning(f"Embedding failed. Cannot perform hindsight search: {e}")
        return []

    emb_blob = sqlite_vec.serialize_float32(query_emb)

    async with _connect() as db:
        sql = """
        SELECT l.id, l.experience_id, l.lesson, l.advice_for_future, l.created_at,
               vec_distance_L2(v.embedding, ?) AS distance
        FROM hindsight_vec v
        JOIN hindsight_learnings l ON v.learning_id = l.id
        ORDER BY distance ASC
        LIMIT ?
        """
        cur = await db.execute(sql, (emb_blob, limit))
        results = []
        for row in await cur.fetchall():
            results.append(
                HindsightLearning(
                    id=row["id"],
                    experience_id=row["experience_id"],
                    lesson=row["lesson"],
                    advice_for_future=row["advice_for_future"],
                )
            )
        return results
