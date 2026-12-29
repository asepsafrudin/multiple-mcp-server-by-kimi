# Skill Registry (Procedural Memory)

MCP Skills Server menyimpan **procedural memory**: reusable prompt patterns, workflows, dan instruksi coding agentic yang bisa di-recall oleh agent saat dibutuhkan.

## Konsep

- **Skill** — unit procedural memory dengan name, description, prompt_template, triggers, tools_required, examples.
- **Namespace** — isolasi skill (default `global`).
- **Category** — bebas, misal `coding`, `devops`, `writing`, `analysis`.
- **Triggers** — kata kunci yang memicu recall skill.
- **Semantic Recall** — skill dicari berdasarkan deskripsi, trigger, dan prompt template.

## Tools

| Tool | Fungsi |
|------|--------|
| `skill_register` | Register skill baru |
| `skill_recall` | Cari skill berdasarkan query |
| `skill_list` | List semua skill |
| `skill_load` | Load skill by name |
| `skill_update` | Update field skill |
| `skill_delete` | Hapus skill |
| `skill_load_registry` | Bulk load dari folder `skills/` (SKILL.md + YAML/JSON) |

## Backend

- **SQLite** local-first: `data/skills_v2.db`
- **sqlite-vec** + **FTS5** untuk recall
- **Ollama** embedding

## Format Disk Registry

`skill_load_registry()` tanpa argumen memindai seluruh `skills/` dan mendukung dua format
sekaligus:

1. **Hugging Face Agent Skill** — `skills/<nama>/SKILL.md` (frontmatter YAML + body markdown).
   `name` dan `description` wajib di frontmatter; body menjadi `prompt_template`. Field
   opsional yang dikenali: `namespace`, `category`, `triggers`, `tools_required` (atau
   `allowed-tools`), `examples`, `version`, `prompt_template`.
2. **Registry YAML/JSON** — `skills/registry/*.yaml|*.json` (satu skill atau list).

Jika `(namespace, name)` yang sama ada di keduanya, entri YAML/JSON eksplisit menang
(karena biasanya membawa metadata lebih lengkap seperti `triggers`/`tools_required`).
SKILL.md tanpa frontmatter valid atau tanpa field wajib akan dilewati dengan log warning.

Contoh `skills/registry/`:

```yaml
name: python-refactor
namespace: coding
category: coding
description: Refactor Python code using type hints and clean architecture.
triggers:
  - refactor
  - python
  - type hints
prompt_template: |
  You are a Python expert. Refactor the provided code to use type hints,
  dataclasses, and small functions. Explain each change.
tools_required:
  - filesystem
  - shell
examples:
  - Refactor legacy script into modules
version: 1
```

## Contoh Penggunaan

```python
await skill_register(
    name="python-refactor",
    namespace="coding",
    description="Refactor Python code using type hints and clean architecture.",
    prompt_template="You are a Python expert...",
    triggers=["refactor", "python"],
    tools_required=["filesystem", "shell"],
)

skills = await skill_recall(query="refactor python", namespace="coding", limit=3)
```

## Implementasi

Lihat `servers/skills/engine.py`, `servers/skills/loader.py`, `servers/skills/server.py`.
