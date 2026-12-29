"""Load skills from on-disk registry files (YAML / JSON) and HF ``SKILL.md``."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

from shared.logging import get_logger
from shared.models import Skill

logger = get_logger("mcp.skills.loader")


def _maybe_yaml(path: Path) -> Any:
    try:
        import yaml

        with path.open("r", encoding="utf-8") as fh:
            return yaml.safe_load(fh)
    except ImportError:
        return None
    except Exception as exc:  # noqa: BLE001
        logger.warning("yaml_load_failed", path=str(path), error=str(exc))
        return None


def _load_file(path: Path) -> Any:
    suffix = path.suffix.lower()
    try:
        if suffix == ".json":
            with path.open("r", encoding="utf-8") as fh:
                return json.load(fh)
        if suffix in {".yaml", ".yml"}:
            return _maybe_yaml(path)
    except Exception as exc:  # noqa: BLE001
        logger.warning("skill_load_failed", path=str(path), error=str(exc))
    return None


def _as_list(value: Any) -> list[str]:
    if not value:
        return []
    if isinstance(value, str):
        return [value]
    if isinstance(value, list):
        return [str(item) for item in value]
    return []


def _tool_list(value: Any) -> list[str]:
    """Normalise ``tools_required`` / ``allowed-tools`` to a list of tool names."""
    if not value:
        return []
    if isinstance(value, str):
        return [item for item in value.replace(",", " ").split() if item]
    if isinstance(value, list):
        return [str(item) for item in value]
    return []


def _parse_skill_markdown(path: Path) -> dict[str, Any] | None:
    """Parse a Hugging Face Agent Skill ``SKILL.md`` (YAML frontmatter + body).

    Frontmatter supplies ``name`` and ``description`` (required); the markdown body
    becomes ``prompt_template``. Optional frontmatter keys understood by the registry:
    ``namespace``, ``category``, ``triggers``, ``tools_required`` (or standard
    ``allowed-tools``), ``examples``, ``version``, ``prompt_template``.
    """
    try:
        text = path.read_text(encoding="utf-8")
    except OSError as exc:
        logger.warning("skill_md_unreadable", path=str(path), error=str(exc))
        return None

    lines = text.splitlines()
    if not lines or lines[0].strip() != "---":
        logger.warning("skill_md_missing_frontmatter", path=str(path))
        return None
    end = next((idx for idx in range(1, len(lines)) if lines[idx].strip() == "---"), None)
    if end is None:
        logger.warning("skill_md_unterminated_frontmatter", path=str(path))
        return None

    try:
        import yaml

        frontmatter = yaml.safe_load("\n".join(lines[1:end]))
    except ImportError:
        logger.warning("skill_md_yaml_unavailable", path=str(path))
        return None
    except Exception as exc:  # noqa: BLE001
        logger.warning("skill_md_frontmatter_failed", path=str(path), error=str(exc))
        return None

    if not isinstance(frontmatter, dict):
        logger.warning("skill_md_frontmatter_invalid", path=str(path))
        return None

    body = "\n".join(lines[end + 1 :]).strip()
    prompt_template = frontmatter.get("prompt_template") or body
    name = frontmatter.get("name")
    description = frontmatter.get("description")
    if not name or not description or not prompt_template:
        logger.warning("skill_md_missing_fields", path=str(path))
        return None

    tools = frontmatter.get("tools_required")
    if tools is None:
        tools = frontmatter.get("allowed-tools", frontmatter.get("allowed_tools"))

    return {
        "name": str(name),
        "namespace": str(frontmatter.get("namespace", "global")),
        "category": str(frontmatter.get("category", "general")),
        "description": str(description),
        "triggers": _as_list(frontmatter.get("triggers")),
        "prompt_template": str(prompt_template),
        "tools_required": _tool_list(tools),
        "examples": _as_list(frontmatter.get("examples")),
        "version": int(frontmatter.get("version", 1)),
    }


def _skill_from_entry(data: Any, path: Path) -> list[Skill]:
    if isinstance(data, list):
        items = data
        error_event = "invalid_skill_entry"
    elif isinstance(data, dict):
        items = [data]
        error_event = "invalid_skill_file"
    else:
        return []
    parsed: list[Skill] = []
    for item in items:
        try:
            parsed.append(Skill(**item))
        except Exception as exc:  # noqa: BLE001
            logger.warning(error_event, path=str(path), error=str(exc))
    return parsed


def load_skills_from_disk(registry_dir: Path) -> list[Skill]:
    """Read skills from YAML/JSON registry files and ``*/SKILL.md`` folders.

    Both formats may coexist. When the same ``(namespace, name)`` appears in an
    explicit YAML/JSON registry file and a ``SKILL.md``, the explicit entry wins
    (it typically carries richer metadata such as triggers/tools_required).
    """
    if not registry_dir.exists():
        logger.info("skill_registry_not_found", path=str(registry_dir))
        return []

    explicit: dict[tuple[str, str], Skill] = {}
    markdown: dict[tuple[str, str], Skill] = {}
    for path in sorted(registry_dir.rglob("*")):
        if not path.is_file():
            continue
        if path.name.lower() == "skill.md":
            entry = _parse_skill_markdown(path)
            if entry is None:
                continue
            for skill in _skill_from_entry(entry, path):
                markdown.setdefault((skill.namespace, skill.name), skill)
            continue
        data = _load_file(path)
        if not data:
            continue
        for skill in _skill_from_entry(data, path):
            explicit[(skill.namespace, skill.name)] = skill

    merged: dict[tuple[str, str], Skill] = {}
    merged.update(markdown)
    merged.update(explicit)
    skills = [merged[key] for key in sorted(merged)]
    logger.info("skills_loaded_from_disk", count=len(skills), path=str(registry_dir))
    return skills
