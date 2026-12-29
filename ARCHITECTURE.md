# Arsitektur MCP Aseps

## Prinsip Desain

1. **Agnostik agent** — semua server mengikuti protokol MCP, bisa dipakai oleh Claude Desktop, Cline, Cursor, maupun custom agent.
2. **Local-first** — memory, knowledge, dan skill default menggunakan SQLite local. PostgreSQL/pgvector tetap didukung lewat konfigurasi.
3. **Efisiensi token** — hasil pencarian dibatasi, chunking knowledge, compact representation untuk memory.
4. **Credential terpisah** — tidak ada secret hardcoded; semua credential berasal dari `.env` atau `config/credentials/`.
5. **Modular** — setiap server bisa dijalankan/di-disable secara independen.

## Arsitektur Sistem 5-Lapis

Sistem ini berevolusi menggunakan penggabungan **Microsoft Agent Framework (MAF)**, **Oh My Pi (OMP)**, **SemIf (JEV-CPU)**, **Hindsight Memory**, dan **MCP Suite**.

```
┌────────────────────────────────────────────────────────┐
│ LAPISAN 1: ORKESTRASI (MAF Orchestrator Agent)         │
│ Mengatur graph workflow (Concurrent/Handoff)           │
└───────────────────┬────────────────────────────────────┘
                    ▼
┌───────────────────┴────────────────────────────────────┐
│ LAPISAN 2: KEPUTUSAN (SemIf / JEV-CPU)                 │
│ Routing task, triage, pre-check via Qwen3-0.6B (CPU)   │
└───────────────────┬────────────────────────────────────┘
                    ▼
┌───────────────────┴────────────────────────────────────┐
│ LAPISAN 3: RUNTIME (OMP) & LAPISAN 4: MEMORI           │
│ OMP: Coding Subagent (ACP/SDK)                         │
│ Hindsight: Memori jangka panjang (retain, reflect)     │
└───────────────────┬────────────────────────────────────┘
                    ▼
┌───────────────────┴────────────────────────────────────┐
│ LAPISAN 5: PENYEDIA TOOL (MCP Suite)                   │
│ (Core, Knowledge, Skills, Bridge MikroTik/Telegram)    │
└────────────────────────────────────────────────────────┘
```

## Shared Library

`shared/` menyediakan kemampuan yang dipakai lintas server:

- `config.py` — `pydantic-settings` untuk load `.env`.
- `embeddings.py` — async Ollama client dengan Redis cache dan L2 normalisasi.
- `models.py` — Pydantic model untuk `MemoryEntry`, `KnowledgeChunk`, `Skill`.
- `logging.py` — logging terstruktur.
- `redis_client.py` — Redis helpers, dengan graceful fallback bila Redis mati.
- `security.py` — path validation, audit log, hashing.
- `server_runner.py` — CLI runner untuk stdio/sse/ws transport.

## Transport

- **stdio** — default untuk integrasi editor lokal (termasuk `rust/mcp-core`).
- **Streamable HTTP** — dipakai server core versi Rust (`bin/mcp-core-rs`) di `scripts/start-all.sh` (endpoint `/mcp`).
- **sse** — dipakai server Python lain di `scripts/start-all.sh`.
- **ws** — didukung oleh runner Python, belum diuji untuk production.

## Implementasi Rust (Core)

Server core MCP kini diimplementasikan dalam Rust di `rust/mcp-core` (binary
`bin/mcp-core-rs`) memakai SDK RMCP. Ia mengekspos 15 tool yang sama + facade
`cli_anything` (total 16 tool) dan mendukung transport stdio + Streamable HTTP.
Implementasi Python sebelumnya diarsipkan ke `archive/servers/core/`. Lihat
`rust/mcp-core/README.md`.

Server filesystem kedua, `rust/fs-mcp` (binary `bin/rust-fs-mcp`), menggabungkan
banyak tool filesystem dalam satu binary dengan profil toolset: `octofs` (8 tool,
pengganti layer MCP server octofs Python), `core` (9 tool; 6 di antaranya paritas
dengan tool FS `mcp-core`), `all` (17 tool, default), dan `compat` (24 tool; nama
& parameter mengikuti upstream `rust-mcp-filesystem` yang binernya sudah
dipensiunkan). Transport: stdio dan Streamable HTTP (`/mcp`; saat toolset `all`
juga `/mcp/octofs`, `/mcp/core`, dan `/mcp/compat`). Retain Hindsight untuk
`octofs_edit`/`octofs_patch` memakai hook HTTP `POST /hindsight/experience` di
memory server (`FS_MCP_HINDSIGHT_URL`). Lihat `rust/fs-mcp/README.md` dan
`docs/plan_rust_fs_mcp.md`.

## CLI Gateway (`cli-anything`)

`rust/cli-anything` (binary `bin/cli-anything`) adalah gateway CLI untuk
mengurangi beban konteks MCP: agent cukup memuat satu tool shell (atau satu
facade `cli_anything`) dan menemukan perintah lewat `--help` / `list --json` /
`describe <command> --json`.

- `fs` — in-process engine `rust-fs-mcp` (sandbox, audit, paritas `octofs_*`).
- `sys`/`net` — in-process `mcp-core-rs`.
- `memory`/`hindsight`/`knowledge`/`skill`/`bridge`/`doc` — HTTP ke server Python
  lewat bridge `POST /cli/call` (`shared/cli_bridge.py`).
- `doctor` — cek konektivitas 9 backend.
- Facade MCP 1-tool `cli_anything(namespace, operation, arguments)` di
  `mcp-core-rs` memanggil CLI dengan argumen terstruktur (whitelist, tanpa shell).

Evaluasi Phase 4 (`docs/eval_cli_anything_phase4.md`): 75 tool MCP = 9.337 token
skema; CLI shell = 105 token + discovery; facade = 181 token + discovery;
penghematan total ~81–82% pada 6 tugas dengan keberhasilan 6/6. Panduan agent:
`skills/cli_anything/SKILL.md`.

## Octofs (Coding Agent Tools)

`servers/octofs` menyediakan 8 tool (`octofs_tree`, `octofs_read`, `octofs_write`,
`octofs_edit`, `octofs_patch`, `octofs_search`, `octofs_find`, `octofs_git`) yang
dituning untuk AI coding agent: nomor baris, edit substring unik, unified diff
tervalidasi, pencarian regex ber-glob, dan git read-only. Semua path disandbox
lewat `shared/security.py` (`SafePath`).

Octofs dikonsumsi lapisan di atasnya: MAF Orchestrator (Lapisan 1) terhubung ke
endpoint SSE `:8010` lewat `MCP_SERVER_ENDPOINTS`, sedangkan agen smolagents
(Lapisan 3) di `servers/orchestrator/workflows/fullstack_agents.py` memakai wrapper
`octofs_*` yang berbagi engine, sandbox, dan audit trail yang sama. Setiap
`octofs_edit`/`octofs_patch` juga me-retain pengalaman ke Hindsight (Lapisan 4),
dan kegagalannya otomatis di-reflect menjadi advice. Detail: `OCTOFS.md`.

## Data Flow

### Memory Store → Recall

1. Agent memanggil `memory_store(namespace, content, category, ...)`.
2. `servers/memory/engine.py` menyimpan ke SQLite `memories`, `memory_fts`, dan `memory_vec`.
3. Embedding di-generate via Ollama `nomic-embed-text`, normalisasi L2.
4. `memory_recall(query)` melakukan semantic search di `memory_vec`, difilter & diperkaya dengan FTS5 fallback.

### Knowledge Harvest → Search

1. Agent memanggil `knowledge_index(project)`.
2. `servers/knowledge/harvester.py` scan workspace, filter file teks, chunk, embed.
3. Chunk disimpan di `knowledge_chunks`, `knowledge_fts`, `knowledge_vec`.
4. `knowledge_search(query)` mengembalikan chunk relevan dengan hybrid search.

### Skill Register → Recall

1. Agent memanggil `skill_register(...)` atau `skill_load_registry(...)`.
2. Skill disimpan di `skills`, `skill_fts`, `skill_vec`.
3. `skill_recall(query)` mencocokkan skill berdasarkan deskripsi, trigger, dan prompt template.

## Skalabilitas & Batasan

- SQLite cocok untuk single-node, ribuan sampai ratusan ribu entri.
- Untuk multi-node atau jutaan entri, migrasi ke PostgreSQL + pgvector direncanakan.
- Embedding via Ollama lokal membatasi throughput; Redis cache mengurangi duplikasi.
