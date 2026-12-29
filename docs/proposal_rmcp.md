# Proposal: Migrasi Selektif MCP Core ke Rust dengan RMCP

**Tanggal:** 2026-12-28
**Status:** Draft proposal — menunggu keputusan
**SDK kandidat:** RMCP (Official Rust SDK) — https://github.com/modelcontextprotocol/rust-sdk

---

## 1. Ringkasan Eksekutif

Proposal ini menilai apakah MCP server suite proyek ini layak dimigrasikan dari Python (FastMCP) ke Rust menggunakan RMCP.

**Rekomendasi utama:** migrasi **hanya `servers/core`** (15 tool: filesystem, shell, system, web, security) ke Rust sebagai pilot. Server lainnya tetap Python.

| Aspek | Ringkasan |
|---|---|
| Server yang dimigrasikan | `servers/core` (15 tool, stateless, security-critical) |
| Server yang tetap Python | memory, knowledge, skills, document, bridge/*, decision, orchestrator |
| Bentuk target | Satu binary Rust (`bin/mcp-core-rs`), transport stdio |
| Alasan utama | Footprint memori kecil, startup cepat, deployment satu binary, sandbox path/shell lebih mudah diaudit |
| Bukan alasan utama | Fitur MCP tambahan (Resources/Prompts/OAuth/long-running tasks tidak dipakai server saat ini) |
| Estimasi biaya | Prototipe ~1–2 hari kerja untuk 15 tool + contract test; risiko utama API `rmcp` yang masih bergerak dan regresi keamanan sandbox |
| Rollback | Kembalikan entri `mcp-core` di `mcp_config.json` ke entrypoint Python; `servers/core/` tidak dihapus selama pilot |

**Keputusan yang diminta:** setujui atau tolak pilot `servers/core` → Rust. Jika ditolak, tidak ada perubahan yang perlu dilakukan.

---

## 2. Latar Belakang dan Kondisi Saat Ini

### 2.1 Inventaris server

Proyek mendefinisikan 12 console script di `pyproject.toml`. `scripts/start-all.sh` menjalankan 11 server dengan transport SSE di background, sedangkan `mcp_config.json` mendaftarkan 7 server untuk editor dengan transport stdio.

| Entry point | Lokasi | Jumlah tool | Dependensi kritis | Rekomendasi |
|---|---|---:|---|---|
| `mcp-core-server` | `servers/core/` | 15 | stdlib + `httpx`, `psutil` | **Migrasi ke Rust (pilot)** |
| `mcp-memory-server` | `servers/memory/` | 12 | SQLite + `sqlite-vec` + FTS5, Ollama embedding, pgvector, Hindsight | Tetap Python |
| `mcp-knowledge-server` | `servers/knowledge/` | 5 | SQLite + `sqlite-vec` + FTS5, harvester, Ollama embedding | Tetap Python |
| `mcp-skills-server` | `servers/skills/` | 7 | SQLite + `sqlite-vec` + FTS5, loader YAML/JSON | Tetap Python |
| `mcp-document-server` | `servers/document/` | 2 | PyMuPDF (`fitz`) | Tetap Python |
| `mcp-gmail-bridge` | `servers/bridge/gmail_server.py` | 3 | `google-api-python-client`, Google OAuth | Tetap Python |
| `mcp-telegram-bridge` | `servers/bridge/telegram_server.py` | 2 | `python-telegram-bot` | Tetap Python |
| `mcp-gemini-bridge` | `servers/bridge/gemini_server.py` | 1 | HTTP API Gemini | Tetap Python |
| `mcp-vision-bridge` | `servers/bridge/vision_server.py` | 1 | Google Cloud Vision | Tetap Python |
| `mcp-mikrotik-bridge` | `servers/bridge/mikrotik_server.py` | 8 | `httpx` (REST), `asyncssh` (SSH) | Tetap Python (kandidat kedua opsional) |
| `mcp-decision-server` | `servers/decision/server.py` | 1 | Ollama HTTP + heuristik fallback | Tetap Python |
| `mcp-orchestrator` | `servers/orchestrator/` | — | `agent-framework` (MAF), `smolagents`, workflow graph | Tetap Python |

### 2.2 Sinyal yang sudah ada di repo

- `shared/config.py` sudah memiliki placeholder `rust_fs_binary: Path = Path("/home/aseps/MCP/bin/rust-mcp-filesystem")`.
- Direktori `bin/` sudah ada tetapi masih kosong.
- Berdasarkan pencarian di seluruh repo, `rust_fs_binary` belum dipakai oleh kode mana pun — placeholder ini belum terhubung.

Artinya, gagasan binary Rust untuk filesystem/core sudah pernah direncanakan, tetapi belum dieksekusi.

### 2.3 Transport dan konfigurasi saat ini

- `shared/server_runner.py` mendukung `stdio`, `sse`, dan `ws` (default `stdio`).
- `mcp_config.json` (editor) memakai stdio dengan env `MCP_ROOT=/home/aseps/MCP`.
- `scripts/start-all.sh` memakai `--transport sse --host 127.0.0.1` dengan port 8000–8009 dan 8080.
- Semua server hanya mengekspos **tools** (`@mcp.tool()`); tidak ada Resources, Prompts, atau OAuth.

---

## 3. Evaluasi RMCP untuk Kebutuhan Repo

Fitur RMCP yang disebut dalam diskusi awal dan relevansinya:

| Fitur RMCP | Dipakai server saat ini? | Catatan relevansi |
|---|---|---|
| MCP Tools | Ya, di semua server | Wajib ada; paritas nama/parameter/return harus identik |
| Resources | Tidak | Tidak jadi alasan migrasi |
| Prompts | Tidak | Tidak jadi alasan migrasi |
| Async runtime Tokio | Relevan | Server core banyak I/O (file, shell, HTTP) |
| Transport stdio | Ya, untuk editor | Paling langsung menggantikan entrypoint Python di `mcp_config.json` |
| Streamable HTTP | Belum | Bisa jadi pengganti SSE legacy di `start-all.sh`, tetapi butuh penyesuaian script/health-check |
| OAuth | Tidak | Tidak dipakai |
| JSON Schema | Ya, implisit | FastMCP menghasilkan skema dari type hints; Rust perlu menghasilkan skema setara (`schemars`) |
| Long-running tasks | Tidak | Belum ada kebutuhan |

**Kesimpulan:** keuntungan nyata RMCP untuk repo ini bukan kelengkapan fitur MCP, melainkan:

1. **Footprint runtime**: 11 proses Python di `start-all.sh` diganti satu/lebih binary Rust untuk bagian core.
2. **Startup & distribusi**: binary tunggal di `bin/`, tanpa venv.
3. **Keamanan sandbox**: validasi path dan whitelist shell dapat diimplementasikan dengan tipe dan audit yang lebih ketat di Rust.

---

## 4. Penilaian per Server

| Server | Nilai migrasi ke Rust | Keputusan | Alasan pokok |
|---|---|---|---|
| `servers/core` | **Tinggi** | Migrasi (pilot) | 15 tool stateless; dependensi Python tipis; security-critical; cocok dengan placeholder `rust_fs_binary` |
| `servers/memory` | Rendah–sedang | Tetap Python | Engine hybrid search, `sqlite-vec`, FTS5, pgvector, Ollama, Hindsight; bottleneck di embedding/DB, bukan layer MCP |
| `servers/knowledge` | Rendah | Tetap Python | Harvester + hybrid RAG; tergantung ekosistem SQLite/embedding |
| `servers/skills` | Rendah | Tetap Python | Registry + semantic recall; dependensi sama dengan memory |
| `servers/document` | Sangat rendah | Tetap Python | Hanya 2 tool; PyMuPDF sulit dan mahal digantikan di Rust |
| `servers/bridge/*` | Rendah (MikroTik: sedang) | Tetap Python | SDK OAuth/Google/Telegram matang di Python. MikroTik mungkin layak di fase berikutnya jika konsolidasi binary diinginkan |
| `servers/decision` | Sangat rendah | Tetap Python | Heuristik + panggilan Ollama; hanya 1 tool, tidak ada hot path |
| `servers/orchestrator` | Tidak relevan | Tetap Python | Otak sistem (MAF/smolagents); bukan layer transport MCP |

**Prinsip:** migrasi MCP layer tidak mempercepat operasi memory/knowledge karena waktu prosesnya didominasi Ollama embedding dan SQLite. Karena itu server ber-state/ber-ekosistem Python tidak diberi nilai tinggi.

---

## 5. Desain Target untuk Core (Pilot)

### 5.1 Struktur direktori (aditif, tanpa relokasi modul inti)

Sesuai `.cursorrules`, `/servers/` dan `/shared/` tidak boleh direlokasi. Implementasi Rust ditambahkan sebagai direktori baru:

```text
MCP/
├── rust/
│   ├── Cargo.toml                  # workspace (opsional) atau crate tunggal
│   └── mcp-core/
│       ├── Cargo.toml
│       └── src/
│           ├── main.rs             # entrypoint + registrasi tool MCP
│           ├── config.rs           # .env + ALLOWED_DIRECTORIES + MCP_ROOT
│           ├── security.rs         # SafePath, sanitize, validate, hash
│           ├── filesystem.rs
│           ├── shell.rs
│           ├── system.rs
│           ├── web.rs
│           └── audit.rs
├── bin/
│   └── mcp-core-rs                 # hasil `cargo build --release` (atau symlink)
├── servers/                        # TIDAK diubah selama pilot
└── shared/                         # TIDAK diubah
```

Catatan: folder `rust/` belum ada; proposal ini tidak mengubah CI atau `pyproject.toml` sampai pilot disetujui.

### 5.2 Daftar tool yang harus memiliki paritas

| # | Tool | Modul Python saat ini | Catatan porting ke Rust |
|---:|---|---|---|
| 1 | `read_file(path, encoding="utf-8")` | `servers/core/filesystem.py` | Cek path, cek file, batas ukuran `MAX_FILE_SIZE_MB`, baca sesuai encoding |
| 2 | `write_file(path, content, encoding="utf-8")` | `servers/core/filesystem.py` | Buat parent dir; return `"Wrote N bytes to ..."` |
| 3 | `list_directory(path=".", show_hidden=False)` | `servers/core/filesystem.py` | Return `name`, `type`, `size_bytes`, `modified`; urutan terurut |
| 4 | `search_files(directory, pattern, recursive=True, max_results=50)` | `servers/core/filesystem.py` | Glob di dalam allowed dir; batasi `max_results` |
| 5 | `delete_file(path)` | `servers/core/filesystem.py` | Hanya file; return `"Deleted: ..."` |
| 6 | `move_file(source, destination)` | `servers/core/filesystem.py` | Validasi sumber dan tujuan |
| 7 | `run_shell(command, cwd=None, timeout=60, env_extras=None)` | `servers/core/shell.py` | Whitelist command, tolak metacharacter, timeout maks 300s, return `success/returncode/stdout/stderr` |
| 8 | `get_system_info()` | `servers/core/system.py` | `sysinfo`; lihat keputusan soal field `python_version` |
| 9 | `get_env_variable(name)` | `servers/core/system.py` | Redaksi key sensitif (`password`, `secret`, `token`, `api_key`, dst.) |
| 10 | `fetch_url(url, extract_text=True, timeout=30, max_chars=10000)` | `servers/core/web.py` | `reqwest` + strip HTML tag + truncate |
| 11 | `check_url_status(url, timeout=10)` | `servers/core/web.py` | HEAD request, `reachable = status < 400` |
| 12 | `validate_input(value, schema_type, max_length=1000)` | `servers/core/security.py` | Regex `email`, `url`, `uuid`, `alphanumeric`, `safe_string` |
| 13 | `sanitize_string(text, max_length=10000)` | `servers/core/security.py` | Samakan regex `_UNSAFE_CHARS_RE` di `shared/security.py`; collapse whitespace |
| 14 | `audit_log(action, resource, result, metadata=None)` | `servers/core/security.py` | Append JSON lines ke `<MCP_ROOT>/logs/audit.log` |
| 15 | `hash_string(text, algorithm="sha256")` | `servers/core/security.py` | Dukung `sha256`, `sha512`, `md5` |

### 5.3 Paritas konfigurasi

Nilai default yang harus ditiru dari `shared/config.py` (dan bisa dioverride `.env` root + `env/.env` + environment):

| Variabel | Default Python | Pemakaian di core |
|---|---|---|
| `MCP_ROOT` | `/home/aseps/MCP` | Lokasi `logs/audit.log` |
| `ALLOWED_DIRECTORIES` | JSON list `["/home/aseps/MCP", "/home/aseps/Workspace", "/tmp"]` | Validasi path |
| `MAX_FILE_SIZE_MB` | `10` | Batas baca file |

Catatan penting: `pydantic-settings` membaca list sebagai JSON dari environment. Implementasi Rust harus menerima format yang sama (mis. parsing `serde_json::from_str::<Vec<String>>`), bukan format dipisah koma.

### 5.4 Paritas keamanan (wajib, bukan opsional)

Aturan dari `shared/security.py` dan `servers/core/shell.py` yang harus direplikasi:

1. **Path**: tolak komponen `..`; expand `~`; resolve/canonicalize; `allowed` harus `==` atau descendant penuh (bukan sekadar prefix string, agar `/allowed-evil` tidak lolos).
2. **Symlink**: canonicalize harus menolak path yang mengarah ke luar allowed directory.
3. **Ukuran file**: file > `MAX_FILE_SIZE_MB` ditolak saat `read_file`.
4. **Shell metacharacter**: tolak `;`, `&`, `|`, backtick, `$`, newline (kecuali nanti ada whitelist regex internal; tool MCP saat ini tidak mengekspos `regex_whitelist`).
5. **Whitelist shell**: daftar command di `servers/core/shell.py` harus disalin persis; path absolut yang tidak ada ditolak.
6. **Redaksi env**: `get_env_variable` mengembalikan `"<redacted>"` untuk nama yang mengandung `password`, `secret`, `token`, `api_key`, `apikey`, `private_key`, `credential`.
7. **Audit log**: format JSON per baris dengan `id` (8 hex pertama sha256), `timestamp` ISO UTC, `action`, `resource`, `result`, `metadata`.

### 5.5 Transport

| Kebutuhan | Rencana |
|---|---|
| Editor (Cline/Cursor/Claude/Zed) | Transport **stdio** — paling sederhana dan sesuai `mcp_config.json` |
| Background daemon | Streamable HTTP bisa menyusul, tetapi `scripts/start-all.sh` saat ini SSE. Untuk pilot, **biarkan core versi Python tetap dipakai oleh `start-all.sh`** atau tambahkan mode HTTP di binary lalu update script terpisah |
| Legacy SSE | RMCP tidak perlu dipaksakan mendukung SSE; SSE sudah legacy di ekosistem MCP |

### 5.6 Kandidat dependency crate

| Crate | Peran | Dependensi Python yang digantikan |
|---|---|---|
| `rmcp` | SDK MCP (server, tool macro, transport stdio) | `fastmcp` |
| `tokio` | Async runtime | `asyncio` |
| `serde`, `serde_json` | Serialisasi parameter/return | `pydantic` (parsial) |
| `schemars` | Skema JSON otomatis untuk parameter tool | type hints FastMCP |
| `reqwest` | HTTP client (`fetch_url`, `check_url_status`) | `httpx` |
| `sysinfo` | CPU/memory/OS info | `psutil` |
| `regex` | Validasi input & sanitasi | `re` |
| `sha2`, `md-5` | `hash_string`, id audit log | `hashlib` |
| `dotenvy` | Load `.env` root dan `env/.env` | `pydantic-settings` |
| `tracing`, `tracing-subscriber` | Logging | `shared/logging.py` |
| `thiserror` (opsional) | Error handling | — |

Versi crate harus dipin lewat `Cargo.lock`; nama fitur `rmcp` perlu diverifikasi terhadap versi yang dipin saat implementasi.

### 5.7 Contoh konfigurasi klien (setelah pilot disetujui)

```json
{
  "mcpServers": {
    "aseps-core-rust": {
      "command": "/home/aseps/MCP/bin/mcp-core-rs",
      "args": [],
      "env": {
        "MCP_ROOT": "/home/aseps/MCP",
        "ALLOWED_DIRECTORIES": "[\"/home/aseps/MCP\",\"/home/aseps/Workspace\",\"/tmp\"]"
      }
    }
  }
}
```

### 5.8 Strategi pengujian

1. **Unit test Rust** hasil port dari `tests/servers/core/test_filesystem.py`, `test_shell.py`, `test_system_web.py`, `test_security_tools.py`.
2. **Contract test black-box**: spawn binary via stdio, panggil `tools/list` dan bandingkan nama/parameter/default dengan server Python; panggil beberapa tool dan bandingkan bentuk return.
3. **Adversarial security test**: traversal `..`, symlink keluar allowed dir, sibling prefix (`/allowed-evil`), metacharacter shell, command tidak di-whitelist, timeout, file di atas batas ukuran, redaksi env.
4. **CI**: job Rust terpisah (`cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test --locked`) di `.github/workflows/ci.yml`. Job Python yang ada tidak diubah selama pilot.

---

## 6. Rencana Migrasi Bertahap

### Phase 0 — Kesiapan (½ hari)

- [ ] Verifikasi `cargo`/toolchain tersedia di mesin target.
- [ ] Pin versi `rmcp` (dan fitur yang dipakai) di `Cargo.lock`.
- [ ] Buat crate `rust/mcp-core` tanpa menyentuh `/servers` dan `/shared`.
- [ ] Tambahkan job CI Rust.
- **Exit criteria:** `cargo build` sukses untuk hello-world MCP server dengan 1 tool.

### Phase 1 — Port 15 tool + unit test (1–2 hari)

- [ ] Implementasi `config.rs`, `security.rs`, `filesystem.rs`, `shell.rs`, `system.rs`, `web.rs`.
- [ ] Samakan nama tool, parameter, default, dan bentuk return dengan `servers/core/server.py`.
- [ ] Port seluruh test core Python ke unit test Rust.
- **Exit criteria:** semua unit test Rust lulus, termasuk test negatif keamanan.

### Phase 2 — Contract test dan audit paritas (½ hari)

- [ ] Contract test black-box `tools/list` Python vs Rust.
- [ ] Bandingkan output tool untuk skenario normal dan error.
- [ ] Review manual aturan keamanan di §5.4.
- **Exit criteria:** tidak ada perbedaan nama/parameter/skema tool; semua skenario error utama setara.

### Phase 3 — Cutover dengan rollback (½ hari)

- [ ] Tambahkan entri `aseps-core-rust` di `mcp_config.json`, uji berdampingan dengan `aseps-core`.
- [ ] Setelah lulus, ganti entri `aseps-core` ke binary Rust.
- [ ] Biarkan `servers/core/` dan entrypoint Python tetap ada minimal satu siklus; rollback cukup mengembalikan entri di `mcp_config.json`.
- **Exit criteria:** editor dapat memanggil semua 15 tool via `aseps-core` versi Rust.

### Phase 4 — Evaluasi dan keputusan lanjutan

- [ ] Ukur RSS dan waktu startup sebelum/sesudah.
- [ ] Putuskan apakah Streamable HTTP untuk `start-all.sh` dikerjakan.
- [ ] Putuskan apakah `servers/bridge/mikrotik_server.py` ikut dimigrasi (opsional).
- **Stop condition:** jika metrik tidak memberi keuntungan jelas atau maintenance ganda terasa berat, pertahankan status quo (Python).

---

## 7. Risiko dan Mitigasi

| Risiko | Dampak | Mitigasi |
|---|---|---|
| API `rmcp` masih berkembang | Breaking change saat upgrade | Pin versi di `Cargo.lock`; upgrade terencana dengan test |
| Regresi keamanan sandbox saat rewrite | Path escape / command injection | Port test adversarial; review manual §5.4; uji berdampingan sebelum cutover |
| Skema tool berbeda dari FastMCP | Klien gagal memanggil tool | Contract test `tools/list`; verifikasi JSON Schema hasil `schemars` |
| Transport mismatch (SSE vs stdio/Streamable HTTP) | `start-all.sh` rusak | Pilot hanya untuk stdio editor; `start-all.sh` tetap pakai Python core sampai ada keputusan terpisah |
| Maintenance dua stack | Beban perawatan | Batasi migrasi ke `servers/core`; jangan migrasi server lain tanpa evaluasi baru |
| `system_info` berganti field `python_version` | Konsumen yang membaca field itu rusak | Putuskan di §10; opsi: pertahankan field atau ganti dengan `rust_version` dan catat breaking change |
| Build/deploy butuh toolchain Rust | Deploy lebih rumit | Build release di CI, distribusikan binary di `bin/`; jangan wajibkan cargo di runtime |

---

## 8. Metrik Keberhasilan

Baseline harus diukur sebelum implementasi (jangan mengandalkan angka asumsi).

| Metrik | Cara ukur | Target indikatif |
|---|---|---|
| RSS proses core | `ps -o rss` saat idle dan setelah beberapa panggilan | Lebih rendah dari proses Python core |
| Waktu startup | selisih waktu spawn sampai siap menerima request | Lebih cepat dari Python core |
| Latensi tool lokal (`read_file`, `list_directory`) | benchmark kecil berulang | Setara atau lebih cepat |
| Jumlah tool yang lulus contract test | contract test suite | 15/15 |
| Test keamanan negatif | suite adversarial | 100% lulus |
| Jumlah proses di `start-all.sh` (jika HTTP diadopsi) | hitung proses | Berkurang (opsional, fase lanjutan) |

---

## 9. Non-Goals

- Tidak memigrasikan `memory`, `knowledge`, `skills`, `document`, `decision`, `orchestrator`, atau `bridge/*` dalam proposal ini.
- Tidak mengubah protokol/transport `start-all.sh` pada pilot.
- Tidak menambah fitur MCP baru (Resources, Prompts, OAuth, long-running tasks) yang belum dibutuhkan.
- Tidak menghapus implementasi Python core selama pilot.
- Tidak merefleksi ulang `shared/` ke Rust.

---

## 10. Keputusan yang Diminta dan Pertanyaan Terbuka

1. Apakah pilot `servers/core` → Rust disetujui?
2. Versi `rmcp` mana yang akan dipin? Perlu verifikasi fitur (stdio, macro tool, `schemars`) pada versi tersebut.
3. Untuk `get_system_info`: apakah field `python_version` dipertahankan (dengan nilai pengganti) atau diganti `rust_version`?
4. Apakah pilot cukup stdio dulu, atau Streamable HTTP untuk `start-all.sh` masuk lingkup?
5. Nama binary: `bin/mcp-core-rs` atau memanfaatkan placeholder `bin/rust-mcp-filesystem` (yang saat ini belum dipakai kode)?
6. Siapa konsumen yang diharapkan dari `rust_fs_binary` di `shared/config.py`? Saat ini tidak ada pemakai.

---

## 11. Referensi

- RMCP (Official Rust SDK): https://github.com/modelcontextprotocol/rust-sdk
- `ARCHITECTURE.md` — arsitektur 5-lapis dan transport
- `pyproject.toml` — daftar entry point server dan dependensi
- `mcp_config.json` — konfigurasi klien stdio
- `scripts/start-all.sh` — daftar server SSE dan port
- `shared/config.py` — setting environment dan placeholder `rust_fs_binary`
- `shared/security.py`, `servers/core/filesystem.py`, `servers/core/shell.py`, `servers/core/system.py`, `servers/core/web.py`, `servers/core/security.py` — sumber paritas perilaku
- `tests/servers/core/` — test yang harus diport
- `.github/workflows/ci.yml` — CI yang perlu ditambah job Rust
