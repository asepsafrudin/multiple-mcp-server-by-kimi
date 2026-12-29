"""Tests for the Octofs agent skill seed files."""

from __future__ import annotations

from pathlib import Path

from servers.skills import loader

REPO_ROOT = Path(__file__).resolve().parents[3]
EXPECTED_TOOLS = (
    "octofs_tree",
    "octofs_read",
    "octofs_write",
    "octofs_edit",
    "octofs_patch",
    "octofs_search",
    "octofs_find",
    "octofs_git",
)


def test_skill_md_has_frontmatter_and_tools() -> None:
    text = (REPO_ROOT / "skills" / "octofs_coding_agent" / "SKILL.md").read_text(encoding="utf-8")
    assert text.startswith("---\n")
    frontmatter = text.split("---", 2)[1]
    assert "name: octofs_coding_agent" in frontmatter
    assert "description:" in frontmatter
    for tool in EXPECTED_TOOLS:
        assert tool in text


def test_registry_yaml_loads_as_skill() -> None:
    skills = loader.load_skills_from_disk(REPO_ROOT / "skills" / "registry")
    matches = [s for s in skills if s.name == "octofs_coding_agent"]
    assert len(matches) == 1
    skill = matches[0]
    assert skill.category == "coding"
    assert set(EXPECTED_TOOLS) == set(skill.tools_required)
    assert skill.triggers
    assert skill.prompt_template
