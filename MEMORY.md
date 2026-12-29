# Memory System

MCP Memory Server menyediakan **long-term memory (LTM)** untuk agent: menyimpan fakta, keputusan, kesalahan, konteks, dan pola.

## Konsep

- **Namespace** — isolasi memori per agent / user / project.
- **Category** — `general`, `decision`, `learning`, `context`, `error`, `pattern`.
- **Importance** — skala 1–10; memori penting lebih mudah di-retrieve.
- **Validation status** — `pending`, `verified`, `rejected`.
- **Quantization** — memori bisa dikompres ke level `summary` atau `compressed` untuk efisiensi token.
- **Expiry** — TTL opsional; memori kadaluarsa otomatis dihapus.

## Tools

| Tool | Fungsi |
|------|--------|
| `memory_store` | Simpan memori |
| `memory_recall` | Semantic + keyword recall |
| `memory_search` | Filter berdasarkan tags, category, project, recency |
| `memory_forget` | Hapus memori by ID |
| `memory_update` | Update field tertentu |
| `memory_quantize` | Kompres memori |
| `memory_evaluate` | Ubah validation status |
| `memory_stats` | Statistik + cleanup expired |

## Backend

- **SQLite** local-first: `data/memory_v2.db`
- **sqlite-vec** untuk semantic search (L2 distance, embedding normalisasi L2)
- **FTS5** untuk keyword fallback
- **Ollama** `nomic-embed-text` untuk embedding 768-dimensi
- **Redis** cache embedding opsional

## Hindsight (Lapisan 4)

Hindsight menyimpan **pengalaman** (`hindsight_experiences`) dan **pembelajaran**
(`hindsight_learnings`) agen, lalu mencarinya secara semantik sebagai *advice*.
Backend: SQLite `data/hindsight.db` + `sqlite-vec` (dimensi mengikuti
`OLLAMA_EMBEDDING_DIMENSION`, default 768; tabel vec legacy dimensi lain otomatis
di-rebuild + backfill saat `ensure_db()`).

| Tool | Fungsi |
|------|--------|
| `hindsight_store_experience` | Simpan pengalaman (`task_description`, `action_taken`, `outcome`, `success`) |
| `hindsight_reflect_and_learn` | Turunkan lesson + advice dari sebuah experience |
| `hindsight_search_advice` | Cari advice relevan untuk task baru (vector search) |

Integrasi otomatis: `servers/octofs/hindsight.py` dipakai oleh `octofs_edit` dan
`octofs_patch` (server MCP maupun wrapper smolagents orchestrator) untuk retain
experience; kegagalan otomatis di-reflect menjadi advice. Lihat `OCTOFS.md`.

## Contoh Penggunaan

```python
# Store
await memory_store(
    namespace="agent-alpha",
    content="User prefers response in Indonesian.",
    category="learning",
    tags=["language", "preference"],
    importance=9,
)

# Recall
await memory_recall(
    namespace="agent-alpha",
    query="preferred language",
    limit=5,
)
```

## Implementasi

Lihat `servers/memory/engine.py` dan `servers/memory/server.py`.
