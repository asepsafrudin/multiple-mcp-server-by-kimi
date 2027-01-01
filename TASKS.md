# TASKS — Status Pekerjaan

Daftar tugas & status implementasi `MCP Aseps`. Perbarui checklist ini seiring progres.

- `[x]` selesai & terverifikasi
- `[ ]` belum / sedang dikerjakan

## Foundation & Shared

- [x] Skeleton modular multi-server
- [x] `shared/config.py` — pydantic-settings + `.env`
- [x] `shared/embeddings.py` — Ollama client + Redis cache + normalisasi L2
- [x] `shared/db.py` — koneksi SQLite (aiosqlite)
- [x] `shared/redis_client.py` — Redis helpers dengan graceful fallback
- [x] `shared/models.py` — `MemoryEntry`, `KnowledgeChunk`, `Skill`
- [x] `shared/logging.py` — logging terstruktur
- [x] `shared/security.py` — path validation, audit log, hashing
- [x] `shared/server_runner.py` — runner stdio/sse/ws

## servers/core

> ⚠️ Implementasi Python diarsipkan ke `archive/servers/core/`; core kini dijalankan
> oleh Rust (`rust/mcp-core`, binary `bin/mcp-core-rs`). Lihat bagian di bawah.

- [x] filesystem (sandbox ke allowed dirs) — diarsipkan
- [x] shell (whitelist command) — diarsipkan
- [x] system (info & env aman) — diarsipkan
- [x] web (fetch + status check) — diarsipkan
- [x] security (validate, sanitize, audit_log, hash) — diarsipkan

## servers/core — Rust (RMCP)

- [x] Crate `rust/mcp-core` (15 tool), `cargo check`/`clippy -D warnings`/`fmt`/`test` hijau (20 test)
- [x] Transport stdio + Streamable HTTP (`--transport http`), smoke-test lulus
- [x] Paritas `tools/list` (nama/param/required/tipe/default) via contract test
- [x] Binary release di `bin/mcp-core-rs`; Makefile `build-rust`/`install-rust`
- [x] CI job `rust` + upload artifact
- [x] Cutover config editor (`aseps-core` → binary Rust) + `start-all.sh`
- [x] Arsip Python core + test + entrypoint (#14)
- [x] Checklist pasca-migrasi:
  - [ ] Jalankan full `pytest` sampai hijau (koleksi 132 test OK; full run menggantung di test jaringan)
  - [ ] Uji end-to-end di editor asli (Claude Desktop / Cline / Cursor)
  - [ ] Ukur metrik sukses (RSS / startup Python vs Rust)
  - [x] Putuskan nasib binary yatim `bin/rust-mcp-filesystem` (tanpa source) — dipensiunkan (dihapus) di Phase 4; digantikan `bin/rust-fs-mcp --toolset compat`
  - [x] Resolve placeholder `rust_fs_binary` di `shared/config.py` — diarahkan ke `/home/aseps/MCP/bin/rust-fs-mcp`
  - [ ] Refresh artefak generated: `make install` (egg-info + `.venv/bin/mcp-core-server` stale)
  - [ ] (Opsional) rapatkan skema 1:1, encoding penuh, `get_system_info` lintas platform

## servers/octofs (AI Coding Agent)

- [x] Engine sandboxed: tree, read, write, edit, patch (unified diff), search, find, git read-only
- [x] MCP server 8 tool (`servers/octofs/server.py`, port SSE 8010) + entry point `mcp-octofs-server` — cutover ke Rust `bin/rust-fs-mcp` (Phase 3); Python tetap sebagai rollback
- [x] Unit test (`tests/servers/octofs/test_octofs.py`)
- [x] Registrasi config editor (`config/*.json`, `scripts/start-all.sh`) + dokumentasi `OCTOFS.md`
- [x] Skill seed (`skills/octofs_coding_agent/SKILL.md` + `skills/registry/octofs_coding_agent.yaml`)
- [x] Integrasi Orchestrator: endpoint MCP `octofs` di MAF (`servers/orchestrator/main.py`) + wrapper smolagents di workflow fullstack
- [x] Retain pengalaman edit/patch ke Hindsight (Lapisan 4) + auto-reflect kegagalan menjadi advice
- [ ] Uji end-to-end di editor asli (Claude Desktop / Cline / Cursor)

## rust-fs-mcp (banyak tool FS dalam satu binary)

- [x] Phase 0: probe `tools/list` upstream (24 tool), komposisi `#[tool_router]` RMCP, baseline metrik
- [x] Phase 1: crate `rust/fs-mcp` — toolset `octofs` 8 tool, sandbox/audit paritas, 47 unit test, smoke stdio
- [x] Phase 2: toolset `core` 9 tool + `all` 17 tool (default), contract test vs `mcp-core-rs` (schema 6/6, behavior 22/22)
- [x] Phase 3: Streamable HTTP (`/mcp`, `/mcp/octofs`, `/mcp/core`), contract octofs vs golden Python (35/35), binary `bin/rust-fs-mcp`, cutover config editor + Zed + `start-all.sh` + endpoint orchestrator `/mcp`, Makefile `build-fs-mcp`/`install-fs-mcp`, CI matrix `rust`
- [x] Phase 4: toolset `compat` 24 tool (skema = upstream, contract test), pensiun `bin/rust-mcp-filesystem` + `rust_fs_binary` → `bin/rust-fs-mcp`, hook Hindsight HTTP (`POST /hindsight/experience` di memory server; env `FS_MCP_HINDSIGHT_URL` di Rust), 69 unit test, smoke hook, docs
- [ ] Phase 4 (ditunda, opsional): ekstraksi crate `rust/common` (config/sandbox/audit masih duplikat kecil antara `mcp-core` & `fs-mcp`); arsip `servers/octofs/server.py` (dipertahankan sebagai rollback + dipakai test Python)

## servers/memory

- [x] store / recall / search / update / quantize / delete / expiry / stats
- [x] semantic search (`memory_vec`) + fallback FTS5
- [x] unit test engine (`tests/servers/memory/test_engine.py`)
- [x] hindsight agent memory (`hindsight_engine.py` & tools)
- [x] Integrasi Hindsight untuk Octofs edit/patch (retain experience + auto-reflect kegagalan jadi advice)
- [x] Schema `hindsight_vec` mengikuti `OLLAMA_EMBEDDING_DIMENSION` + migrasi/backfill otomatis

## servers/knowledge

- [x] harvester: scan workspace, filter file teks, chunk, embed
- [x] hybrid search (semantic + FTS5 keyword)
- [x] unit test (`tests/servers/knowledge/test_knowledge.py`)

## servers/skills

- [x] register / recall / list / load / update / delete + loader registry
- [x] loader mendukung HF `SKILL.md` (frontmatter YAML + body) dan `skill_load_registry()` default memindai `skills/` (SKILL.md + registry YAML/JSON, dedupe)
- [x] unit test (`tests/servers/skills/test_skills.py`)

## servers/bridge

- [x] gmail — list / send / get message (skeleton, butuh OAuth flow)
- [x] telegram — send / get updates
- [x] gemini — generate text
- [x] vision — OCR (butuh service-account JSON)
- [x] mikrotik — RouterOS management via REST API + SSH (`servers/bridge/mikrotik_server.py`)
- [x] unit test gemini (`tests/servers/bridge/test_gemini.py`, httpx mock)
- [x] unit test mikrotik (`tests/servers/bridge/test_mikrotik.py`, httpx + asyncssh mock)
- [x] unit test gmail / telegram / vision
- [ ] verifikasi end-to-end dengan credential asli

## Infra & Kualitas

- [x] `scripts/start-all.sh`, `stop-all.sh`, `backup.sh`
- [x] `docker-compose.yml` (Ollama + Redis)
- [x] `Makefile` (install/dev/test/lint/format/clean/start/stop/backup)
- [x] config editor (`.cursor/mcp.json`, `config/*.json`)
- [x] Test suite **59 passed**, tanpa layanan eksternal (mock)
- [x] Lint & format bersih (`ruff check` / `ruff format`)
- [ ] Typecheck `mypy --strict` bersih
- [x] CI (GitHub Actions) untuk lint + test

## Dokumentasi

- [x] `README.md`
- [x] `ARCHITECTURE.md`
- [x] `MEMORY.md`, `KNOWLEDGE.md`, `SKILLS.md`
- [x] `SECURITY.md`, `DEPLOYMENT.md`
- [x] `ROADMAP.md`, `TASKS.md`
- [x] `TODO.md` (arsip test suite — selesai, 59 passed)
- [ ] License file (MIT disebut di README)

## Skalabilitas (future)

- [ ] Migrasi PostgreSQL + pgvector
- [ ] Hardening transport ws
- [ ] Multi-user / multi-workspace
## servers/orchestrator (MAF)

- [x] Setup module & dependencies (`agent-framework`, `mcp`)
- [x] Implementasi Orchestrator Agent dual mode (stdio server + SSE client)
- [x] Config client editor (`config/mcp_orchestrator.json`)

## servers/decision (SemIf / JEV-CPU)
- [x] Node MCP Server `servers/decision/server.py`
- [x] Routing & Triaging Logic Placeholder
- [x] Eksposur di port 8080 (Integrasi MAF Orchestrator)

## OMP Integration (Lapisan Runtime)
- [x] Setup OMP config mapping ke backend MCP (`.omp/mcp.json`)
- [x] Eksekutor skrip Terminal OMP (`scripts/start-omp.sh`)

## Alternatif OMP / Pengganti Lapisan Eksekusi
- [x] Riset kandidat pengganti berlisensi MIT 2025/2026 (OpenCode, OpenHands, dll).
- [x] Transisi ke Hugging Face smolagents dan e2b sandbox (Task 06)

## servers/document (Vision & OCR)
- [x] Inisialisasi modul & dependencies (PyMuPDF / pdfplumber)
- [x] Implementasi `document_server.py` dan alat render visual (`document_view_page`)
- [x] Modifikasi `harvester.py` agar mengalokasi parsing PDF ke Baidu OCR / Vision server
- [x] Eksekutor server OCR & visual viewer terdaftar di `start-all.sh`

## Task 08 (Full-Stack App Dev Agentic Workflow)
- [x] Menyusun Graph Workflow MAF State Machine (routing Architect -> Backend -> Frontend -> QA)
- [x] Melakukan injeksi Summarization & Retry Counter Node.
- [x] Menulis _System Prompt_ 4 agen spesialis (Architect, BE, FE, QA).
- [x] Menambahkan gerbang logika SemIf antar Architect & BE untuk RAG Poisoning.
- [x] Melakukan implementasi Regex Whitelist di eksekusi Terminal core:shell.
- [x] Konfigurasi e2b sandbox / docker untuk eksekusi terminal yang persisten & aman
- [ ] Uji coba End-to-End untuk generasi *Full-Stack App* (misal: SvelteKit + FastAPI)

## Task 09 (Enterprise Agentic Features & HITL)
- [x] Implementasi Human-in-the-Loop (HITL) Approval Gate di Graph Workflow
- [x] Refinement JEV (SemIf) System Prompt untuk pencegahan asumsi (Ask Before Act)
- [x] Penambahan Skill Seeding Boilerplates (FastAPI, React Vite, Docker, dll)
- [x] Setup dan dokumentasi kerangka kerja Observability (Logging & Cost Tracking)

## Task 10 (Agentic Dashboard UI & Visual HITL)
- [x] Modifikasi Workflow State untuk *Broadcasting* (SSE / Redis / REST).
- [x] Konstruksi Antarmuka Dasbor Web Ringan (Status Agen, Telemetri, Token).
- [x] Integrasi Komponen Tombol Visual Persetujuan (HITL Web UI).

## Task 11 (Office Agentic Pipeline — DOCX/XLSX/PPTX)

- [ ] CP0: PRD disetujui + spike stack (OfficeCLI vs excel-mcp vs office-mcp) + pasang LibreOffice/pandoc/poppler
- [ ] CP1: Infra konversi & render (markitdown, render→PNG/PDF, recalc xlsx, validate) + unit test
- [ ] CP2: MCP server office terdaftar (config + start-all.sh), round-trip 3 format, sandbox & audit aktif
- [ ] CP3: Skills `skills/docx`, `skills/xlsx`, `skills/pptx` (SKILL.md) terdaftar & terpanggil `skill_recall`
- [ ] CP4: Pipeline kualitas otomatis (validate + render setelah tiap tulis, retry max 2, eskalasi HITL)
- [ ] CP5: Integrasi harvester (Office → markitdown → RAG) & workflow MAF e2e
- [ ] CP6: UAT fidelity + test hijau + `ruff` bersih + audit lisensi lulus

Detail: `tasks/prd_office_agentic.md` (PRD) · `tasks/11_implement_office_agentic_pipeline.md` (rencana) · `tasks/PROGRESS.md` (checkpoint tracker).
