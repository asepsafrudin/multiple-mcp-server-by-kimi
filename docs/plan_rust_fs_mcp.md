# Rencana Implementasi: `rust-fs-mcp` — Banyak Tools dalam Satu Binary

Status: **Phase 0–4 selesai** (2 item opsional ditunda: ekstraksi crate `rust/common`, arsip `servers/octofs/server.py`)
Prasyarat baca: `ARCHITECTURE.md`, `OCTOFS.md`, `docs/proposal_rmcp.md`, `rust/mcp-core/README.md`

---

## 1. Ringkasan Eksekutif

`rust-fs-mcp` adalah satu binary Rust (crate `rust/fs-mcp`, binary `bin/rust-fs-mcp`)
yang mengekspos **banyak tool filesystem dalam satu proses**, dikelompokkan ke dalam
**toolset/profil** yang dipilih saat start (`octofs`, `core`, `compat`, `all`).

Tujuan:

1. **Satu binary, banyak tool** — menggantikan tiga permukaan tool filesystem yang
   saat ini terpisah: `servers/octofs` (8 tool), tool filesystem di `rust/mcp-core`
   (6 tool), dan binary upstream `bin/rust-mcp-filesystem` (tanpa source, yatim).
2. **Satu sandbox & satu audit trail** — paritas `shared/security.py` (`SafePath`,
   `audit_log`) dan `servers/octofs/engine.py` (atomic write, ignore dirs, git
   read-only) tanpa duplikasi logika lintas bahasa.
3. **Menutup item terbuka** di `TASKS.md` L44–45: meninjau nasib
   `bin/rust-mcp-filesystem` dan placeholder `rust_fs_binary` di `shared/config.py` L52.
4. **Tanpa merusak kontrak yang ada** — nama tool `octofs_*` dan nama tool core tetap
   dipertahankan; `servers/octofs/engine.py` tetap ada karena orchestrator
   (Lapisan 3, smolagents) memakainya in-process.

Non-tujuan: mengganti `servers/memory`, `knowledge`, `skills`, `bridge/*`, atau
memindahkan `servers/` / `shared/` sesuai `.cursorrules`.

---

## 2. Kondisi Saat Ini

| Komponen | Isi | Catatan |
|---|---|---|
| `servers/octofs/server.py` | 8 tool MCP `octofs_*`, SSE port `8010` | Retain Hindsight in-process (`servers.octofs.hindsight`) |
| `servers/octofs/engine.py` (584 LOC) | tree/read/write/edit/patch/search/find/git | Dipakai server MCP **dan** orchestrator in-process |
| `rust/mcp-core` (1588 LOC) | 15 tool: 6 FS + shell/system/web/security | Bind `aseps-core`, stdio + Streamable HTTP |
| `bin/rust-mcp-filesystem` 0.3.8 | Binary upstream, tanpa source | `TASKS.md`: "binary yatim"; `shared/config.py` `rust_fs_binary` masih menunjuk ke sini |
| `shared/security.py` | `SafePath`, `sanitize_string`, `audit_log` JSONL | Format audit dipakai Python + Rust (`rust/mcp-core/src/audit.rs`) |
| `servers/orchestrator/workflows/fullstack_agents.py` | Wrapper smolagents 8 tool | Memanggil `octofs_engine` langsung + retain Hindsight |
| `config/*.json`, `mcp_config.json` | 4 konfigurasi klien | `aseps-core` → `bin/mcp-core-rs`; `aseps-octofs` → `.venv/bin/mcp-octofs-server` |

**Celah yang disasar:**

- 3 implementasi filesystem berbeda (Python octofs, Rust mcp-core, binary upstream yatim)
  dengan semantik sandbox dan pesan error yang berbeda.
- `bin/rust-mcp-filesystem` tidak bisa diaudit/diperbaiki (tanpa source).
- Dua proses server (core + octofs) untuk kemampuan yang tumpang tindih.

---

## 3. Prinsip Desain

1. **Additive** — crate baru di `rust/fs-mcp/`, binary baru di `bin/`; `/servers/` dan
   `/shared/` tidak direlokasi.
2. **Satu binary, banyak toolset** — bukan satu binary per server; profil dipilih via
   CLI/env, dan satu proses HTTP dapat melayani beberapa endpoint toolset.
3. **Kompatibilitas nama tool** — `octofs_tree`…`octofs_git` dipertahankan (dirujuk
   `OCTOFS.md`, `skills/octofs_coding_agent/SKILL.md`, prompt orchestrator). Nama core
   (`read_file`, `write_file`, …) dipertahankan untuk klien `aseps-core`.
4. **Paritas keamanan wajib** — replikasi aturan `shared/security.py` dan
   `servers/octofs/engine.py` (lihat §8), bukan versi "lebih longgar".
5. **Determinisme & efisiensi token** — output JSON ringkas, urutan terurut, cap
   `max_entries`/`max_results`/`max_chars`, pesan error pendek yang bisa dipetakan ke
   panduan Hindsight (`servers/octofs/hindsight.py::_failure_guidance`).
6. **Rollback mudah** — config Python tetap tersedia sampai smoke-test editor lulus.

---

## 4. Arsitektur "Banyak Tools dalam Satu Binary"

### 4.1 Model toolset

Satu registry tool compile-time, difilter per toolset:

| Toolset | Tool | Jumlah | Pemakai |
|---|---|---:|---|
| `octofs` | `octofs_tree`, `octofs_read`, `octofs_write`, `octofs_edit`, `octofs_patch`, `octofs_search`, `octofs_find`, `octofs_git` | 8 | `aseps-octofs` (editor), orchestrator via HTTP `/mcp` |
| `core` | `read_file`, `write_file`, `list_directory`, `search_files`, `delete_file`, `move_file` + `create_directory`, `get_file_info`, `list_allowed_directories` | 9 | Calon pemisahan tool FS dari `mcp-core` |
| `compat` (opsional, Phase 4) | 24 nama tool upstream `rust-mcp-filesystem` 0.3.8 (daftar final terverifikasi di §17.2; `read_text_file`, `write_file`, `edit_file`, `directory_tree`, `search_files`, `find_duplicate_files`, `zip_files`, …) | 24 | Pengganti binary yatim / klien upstream |
| `all` | `octofs` ∪ `core` (8 + 9 tool) | 17 | Default |

**Aturan anti-kolisi:** `core` dan `compat` berbagi nama (`write_file`,
`list_directory`, `move_file`, `search_files`) sehingga `compat` **tidak** digabung ke
`all`; ia hanya boleh dimuat eksklusif lewat `--toolset compat` atau route terpisah.

Implementasi RMCP (terverifikasi Phase 0, §17.3): satu struct `FsTools` dengan beberapa
impl block `#[tool_router(router = octofs_router)]`, `#[tool_router(router = core_router)]`,
`#[tool_router(router = compat_router)]`; method `build_router()` me-`merge` router sesuai
`--toolset` lalu memanggil `disable_route()` untuk `--enabled-tools`; perlengkapan handler
memakai `#[tool_handler(router = self.build_router())]`. Tidak perlu struct komposit /
duplikasi handler.

### 4.2 Mode HTTP multi-endpoint (opsional, Phase 3)

Satu proses dapat melayani beberapa toolset sekaligus:

```
rust-fs-mcp --transport http --port 8010 --toolset all
  /mcp          -> toolset all
  /mcp/octofs   -> toolset octofs
  /mcp/core     -> toolset core
```

Dengan `--toolset octofs` (default saat cutover), hanya `/mcp` yang dipasang — setara
`/sse` legacy di port 8010. Tidak ada SSE legacy; gunakan Streamable HTTP seperti
`mcp-core-rs` (lihat `rust/mcp-core/src/main.rs`).

### 4.3 CLI & konfigurasi

```
rust-fs-mcp [OPTIONS] [ALLOWED_DIRECTORIES]...

  --toolset <all|octofs|core|compat>   env FS_MCP_TOOLSET      (default: all)
  --transport <stdio|http>             env FS_MCP_TRANSPORT    (default: stdio)
  --host <addr>                        (default 127.0.0.1)
  --port <u16>                         (default 8010 untuk octofs, 8011 core)
  --read-only                          tolak write/edit/patch/delete/move
  --enabled-tools <csv>                reduksi tool terdaftar (mis. hanya read/search)
```

Paritas env dengan Python/Rust core:

| Variabel | Default | Sumber |
|---|---|---|
| `MCP_ROOT` | `/home/aseps/MCP` | `shared/config.py` |
| `ALLOWED_DIRECTORIES` | JSON list `["/home/aseps/MCP","/home/aseps/Workspace","/tmp"]` | harus di-parse sebagai JSON (`serde_json`), bukan CSV |
| `MAX_FILE_SIZE_MB` | `10` | batas baca file + search/find |
| `OCTOFS_GIT_TIMEOUT_SECONDS` | `15` | timeout `octofs_git` |

Order prioritas: CLI flag > env > `.env` root + `env/.env` (`dotenvy`) > default.

---

## 5. Struktur Crate & Modul

```text
MCP/
└── rust/
    ├── mcp-core/                 # TIDAK diubah di fase 1–3
    └── fs-mcp/
        ├── Cargo.toml            # package "rust-fs-mcp", bin "rust-fs-mcp"
        └── src/
            ├── main.rs           # CLI, pemilihan toolset, transport stdio/http
            ├── config.rs         # env + allowed dirs + batas ukuran
            ├── sandbox.rs        # SafePath: tolak "..", expand ~, canonicalize, cek komponen
            ├── audit.rs          # JSONL audit (paritas audit.rs & shared/security.py)
            ├── toolsets/
            │   ├── mod.rs        # AppState, helper ok_json/tool_err
            │   ├── octofs.rs     # 8 handler MCP octofs_*
            │   ├── core.rs       # 9 handler MCP core fs
            │   ├── compat.rs     # (Phase 4) alias nama upstream
            │   └── all.rs        # komposit octofs + core
            ├── engine/
            │   ├── mod.rs
            │   ├── tree.rs
            │   ├── read.rs
            │   ├── write.rs      # atomic write (temp + fsync + rename)
            │   ├── edit.rs       # exact substring, uniqueness check, replace_all
            │   ├── patch.rs      # parser hunk unified diff + validasi konteks
            │   ├── search.rs     # regex + glob filter + line numbers
            │   ├── find.rs       # glob relatif/nama file
            │   └── git.rs        # read-only subcommand + validasi ref
            └── fs_core.rs        # implementasi tool core fs
```

Catatan modularitas:

- `sandbox.rs` dan `audit.rs` sengaja **disalin** dulu dari `rust/mcp-core` (bukan
  diimpor lintas crate) agar `mcp-core` tidak tersentuh. Ekstraksi ke crate bersama
  `rust/common` dijadwalkan Phase 4 (opsional, butuh penyesuaian CI `workspaces`).
- `engine/` mengikuti struktur fungsi di `servers/octofs/engine.py` 1:1 agar paritas
  mudah diaudit.

### Dependensi (usulan)

`rmcp` (sama versi dengan `mcp-core`, fitur `server`, `transport-io`,
`transport-streamable-http-server`), `tokio`, `serde`, `serde_json`, `schemars`,
`anyhow`, `regex`, `glob`/`globset`, `sha2`, `chrono`, `dotenvy`, `axum` (hanya untuk
HTTP), `thiserror` (opsional). Tanpa dependensi jaringan (`reqwest` tidak perlu).

---

## 6. Inventaris Tool & Kontrak Paritas

### 6.1 Toolset `octofs` (port langsung dari `servers/octofs/server.py`)

| Tool | Parameter (default dipertahankan) | Output kunci |
|---|---|---|
| `octofs_tree` | `path`, `root=None`, `max_depth=3`, `include_hidden=False`, `max_entries=2000` | `status`, `entries`, `truncated` |
| `octofs_read` | `path`, `root=None`, `start_line=1`, `end_line=None`, `max_chars=50000` | `status`, `content` (bernomor baris), `total_lines`, `truncated` |
| `octofs_write` | `path`, `content`, `root=None` | `status`, `bytes`, `created` |
| `octofs_edit` | `path`, `old_text`, `new_text`, `root=None`, `replace_all=False` | `status`, `replacements` |
| `octofs_patch` | `path`, `patch`, `root=None` | `status`, `hunks_applied`, `lines_before`, `lines_after` |
| `octofs_search` | `pattern`, `path`, `root=None`, `glob="*"`, `case_sensitive=False`, `max_results=200`, `include_hidden=False` | `status`, `matches`, `match_count`, `truncated` |
| `octofs_find` | `pattern`, `path`, `root=None`, `max_results=500`, `include_hidden=False` | `status`, `matches`, `match_count`, `truncated` |
| `octofs_git` | `root`, `subcommand="status"`, `ref=None`, `path=None`, `limit=20`, `staged=False` | `status`, `command`, `output`, `truncated` |

**Error sebagai "string" harus memuat substring yang dikenali Hindsight**
(`servers/octofs/hindsight.py::_failure_guidance`): `not found`, `matched … times`,
`context mismatch`, `malformed hunk`, `not allowed`/`traversal`/`unsafe`,
`binary`/`utf-8`. Jika pesan Rust berbeda, mapping panduan harus diperbarui bersamaan.

Kegagalan tool dikembalikan sebagai `{"status":"error","error":"…"}` (bukan MCP
`isError`), sama seperti `_handle` Python — kecuali error protokol/parameter yang
memang diurus RMCP.

### 6.2 Toolset `core` (port dari `rust/mcp-core/src/filesystem.rs`)

`read_file(path, encoding="utf-8")`, `write_file(path, content, encoding="utf-8")`,
`list_directory(path=".", show_hidden=False)`, `search_files(directory, pattern,
recursive=True, max_results=50)`, `delete_file(path)`, `move_file(source,
destination)`.

Tambahan aditif (tidak ada padanan di `mcp-core`): `create_directory(path)`,
`get_file_info(path)`, `list_allowed_directories()`.

Toolset ini adalah kandidat yang nanti bisa dipakai untuk memangkas `mcp-core` —
tetapi **tidak** dilakukan di rencana ini agar `aseps-core` (15 tool) tetap utuh.

### 6.3 Toolset `compat` (Phase 4, opsional)

Sebelum implementasi, jalankan probe `tools/list` terhadap `bin/rust-mcp-filesystem`
untuk mendapatkan daftar nama + skema final. Hasil probe Phase 0: **24 tool**, dibagi:

- **P0 wajib (11, pemetaan langsung ke semantik kita):** `read_text_file`,
  `read_multiple_text_files`, `write_file`, `edit_file`, `create_directory`,
  `list_directory`, `directory_tree`, `move_file`, `search_files`, `get_file_info`,
  `list_allowed_directories`.
- **Extended (13, fitur tambahan upstream):** `head_file`, `tail_file`, `read_file_lines`,
  `read_media_file`, `read_multiple_media_files`, `list_directory_with_sizes`,
  `search_files_content`, `find_empty_directories`, `calculate_directory_size`,
  `find_duplicate_files`, `zip_files`, `zip_directory`, `unzip_file`.

Catatan: daftar tool upstream **sama** dengan maupun tanpa `--allow-write` (24 tool);
gating write dilakukan saat call. Rekomendasi: `compat` memuat P0 + Extended yang
relevan; `zip_*`/media boleh fase terpisah. Jika `compat` rampung,
`rust_fs_binary` diarahkan ke `bin/rust-fs-mcp` dan binary yatim dipensiunkan.

---

## 7. Paritas Perilaku (rinci)

Diambil dari `servers/octofs/engine.py`:

- **Ignore dirs** default: `.git`, `.hg`, `.svn`, `node_modules`, `__pycache__`,
  `.venv`, `venv`, `.mypy_cache`, `.ruff_cache`, `.pytest_cache`, `.tox`, `.eggs`,
  `dist`, `build`, `.next`, `.nuxt`, `.cache`, `target`; plus semua dot-dir bila
  `include_hidden=false`.
- **Symlink**: jangan menelusuri/membaca symlink saat walk; canonicalize saat validasi
  path agar symlink ke luar allowed dir ditolak.
- **Binary sniff**: `\x00` pada 8192 byte pertama → error `"Binary file is not supported"`;
  file non-UTF-8 → `"File is not valid UTF-8: …"`.
- **Atomic write**: mode file lama dipertahankan (default `0644`), temp file di dir
  yang sama (`.<name>.*.tmp`), `fsync`, `rename`, hapus temp saat gagal, buat parent.
- **Glob**: padanan `fnmatch` Python — cocokkan path relatif *atau* nama file; pastikan
  perilaku `*`/`**`/`?` diuji terhadap golden fixture.
- **Edit**: `old_text` harus unik kecuali `replace_all=true`; pesan error memuat
  jumlah kemunculan.
- **Patch**: parser hunk `^@@ -a[,b] +c[,d] @@`, validasi baris konteks sebelum menulis,
  error `malformed hunk` / `context mismatch`.
- **Git**: whitelist `status|diff|log|show|branch`; `_GIT_REF_RE =
  ^[A-Za-z0-9._/~^@{}+-]+$`, tolak ref berawalan `-`; `limit` di-clamp `1..=500`;
  output dipotong 50.000 char dengan flag `truncated`; timeout 15 dtk → error
  `git timed out after Ns`; tanpa operasi write.
- **Audit mutasi**: hanya `write`/`edit`/`patch` (via `audit_mutation`) dengan
  metadata `root`, `bytes`/`created`, `replacements`, `hunks_applied`,
  `lines_before`/`lines_after` atau `error`; kegagalan audit tidak boleh menggagalkan
  tool. Format entri = format `shared/security.py::audit_log`:
  `id = sha256("{action}:{resource}:{timestamp}")[:8]`, timestamp ISO UTC dengan
  mikrodetik + `Z`, ditulis ke `<MCP_ROOT>/logs/audit.log` (JSON per baris).
- **Encoding core `read_file`/`write_file`**: pertahankan subset `mcp-core`
  (UTF-8, latin-1/cp1252, UTF-16LE/BE) agar paritas `aseps-core` tidak berubah.

---

## 8. Paritas Keamanan (wajib)

1. Tolak komponen `..` sebelum resolve (pesan `Path traversal not allowed: …`).
2. Expand `~`, lalu `canonicalize` (menyelesaikan symlink).
3. Cek containment **per komponen path** (`candidate == root || candidate.starts_with(root)`
   pada `Path`), bukan perbandingan prefix string; `allowed` dicocokkan setelah
   `resolve()` seperti `_is_within`.
4. Tolak path yang tidak lolos dengan pesan `Access to path not allowed: …`.
5. Batas ukuran `MAX_FILE_SIZE_MB` (default 10) untuk `read`/`search` (`max_file_bytes`).
6. `relatif path + root`: `root` sendiri wajib lolos `SafePath`, lalu
   `root.join(path)` divalidasi ulang (paritas `resolve_path`).
7. `--read-only` (opsional) menolak semua mutasi di layer handler → pesan jelas.
8. Tidak ada eksekusi shell bebas; eksekusi `git` memakai argumen array (tanpa shell),
   ref tervalidasi, cwd = repo yang lolos sandbox.

---

## 9. Hindsight (Lapisan 4)

- Orchestrator/smolagents memanggil `octofs_engine` **in-process** dan sudah melakukan
  `retain_experience` sendiri (`fullstack_agents.py::_octofs_result`), jadi jalur ini
  tidak terpengaruh cutover server MCP.
- Server MCP Rust tidak bisa mengimpor `servers.memory.hindsight_engine`. Untuk klien
  editor, retain pengalaman `octofs_edit`/`octofs_patch` bersifat **best-effort**:
  - **Phase 1–3**: tulis audit log (sumber kebenaran) dan kembalikan
    `{"hindsight": {"status": "skipped", "reason": "rust server: audit-log only"}}`.
    Jangan mengklaim retain.
  - **Phase 4 (opsional)**: tambahkan hook HTTP ringan ke `servers/memory` (mis.
    `POST /hindsight/experience`) supaya binary Rust bisa retain + reflect;
    dikunci flag `FS_MCP_HINDSIGHT_ENABLED` dengan timeout seperti
    `OCTOFS_HINDSIGHT_TIMEOUT_SECONDS`, kegagalan tidak pernah menggagalkan tool.
- Jika hook belum ada, alternatif konsumen: tailer Python yang membaca `audit.log`
  untuk aksi `octofs_edit`/`octofs_patch`. Pilih salah satu di Phase 4.

---

## 10. Strategi Pengujian & CI

1. **Unit test di dalam modul** (pola `rust/mcp-core/src/*.rs`): `sandbox`, `audit`,
   parser patch, edit uniqueness, glob/find, ignore dirs, git ref validation, caps.
2. **Contract test paritas** — fixture golden dihasilkan dari `servers/octofs/engine.py` Python
   untuk rangkaian operasi (tree/read/write/edit/patch/search/find) di workspace
   sementara, lalu dibandingkan dengan output binary Rust (normalisasi path + timestamp)
   lewat harness JSON-RPC stdio (`initialize` → `tools/list` → `tools/call`).
   Tambahkan juga pengecekan `tools/list` (nama, parameter wajib, tipe, default) per
   toolset, mengikuti pola contract test `mcp-core`.
3. **Smoke test transport**: stdio + Streamable HTTP (`/mcp`, `/mcp/octofs`), plus
   `--read-only` dan penolakan path traversal/`..`/symlink keluar sandbox.
4. **CI**: job `rust` yang sudah ada menjalankan `rust/mcp-core`; tambahkan step matriks
   untuk `rust/fs-mcp` (fmt, clippy `-D warnings`, test) + upload artifact
   `bin/rust-fs-mcp`. Perbarui `Swatinem/rust-cache` bila memakai workspace.
5. **Makefile**: target `build-fs-mcp` dan `install-fs-mcp` (salin ke `bin/`), dan
   pertimbangkan `build-rust` membangun keduanya.
6. **Uji manual editor** (Claude Desktop / Cline / Cursor) sebelum menyentuh config
   default — checklist sama dengan `TASKS.md` pasca-migrasi core.

---

## 11. Rencana Bertahap

| Fase | Isi | Estimasi | Output/Done |
|---|---|---|---|
| **0 — Verifikasi & keputusan** | Probe `tools/list` `bin/rust-mcp-filesystem`; finalkan matriks toolset & nama; cek kemampuan komposisi `#[tool_router]` RMCP; baseline RSS/startup Python octofs | 0,5 hari | Catatan keputusan di dokumen ini + daftar tool `compat` |
| **1 — Kerangka + toolset `octofs`** | Crate, `config`, `sandbox`, `audit`, `engine/{tree,read,write,edit,patch,search,find,git}`, handler 8 tool, unit test, smoke stdio | 2–3 hari | `cargo test`/`clippy`/`fmt` hijau, binary berjalan via stdio |
| **2 — Toolset `core` + `all`** | `fs_core` (6 tool paritas + 3 aditif), komposit `all`, `--read-only`, `--enabled-tools` | 1 hari | `tools/list` 17 tool di `all`, contract test core |
| **3 — Contract test, HTTP, cutover** | Harness paritas Python↔Rust; route HTTP `/mcp` + `/mcp/{toolset}`; update `config/*.json` + `mcp_config.json` + `scripts/start-all.sh` (octofs 8010 → Rust); rollback tetap tersedia | 1–2 hari | `aseps-octofs` memakai `bin/rust-fs-mcp --toolset octofs`; smoke test editor lulus |
| **4 — Opsional** | Toolset `compat` + pensiun `bin/rust-mcp-filesystem` + arahkan `rust_fs_binary`; hook Hindsight HTTP; ekstraksi crate `rust/common`; evaluasi pemangkasan tool FS di `mcp-core`; arsip `servers/octofs/server.py` (**engine tetap**) | 2–3 hari | Satu binary melayani semua tool filesystem; `TASKS.md` L44–45 selesai |

Titik rollback: setiap fase hanya menambah crate/binary; cutover (Phase 3) cukup
mengembalikan entri config ke `mcp-octofs-server` (Python) — tidak ada perubahan
destruktif pada kode Python.

---

## 12. Integrasi & Perubahan File Non-Rust

- `config/mcp_universal.json`, `config/cline_mcp_settings.json`,
  `config/claude_desktop_config.json`, `mcp_config.json`: entri
  `aseps-octofs`/`mcp-octofs-server` → command
  `/home/aseps/MCP/bin/rust-fs-mcp`, args `["--toolset","octofs"]`, env sama.
- `scripts/start-all.sh`: baris `"octofs:servers.octofs.server:8010"` → jalankan binary
  Rust mode HTTP (`--transport http --port 8010`), seperti pola `core`.
- `shared/config.py`: `rust_fs_binary` diarahkan ke `bin/rust-fs-mcp` (Phase 4, setelah
  `compat` atau keputusan pensiun), atau dihapus bila placeholder tidak dipakai.
- `Makefile`: `build-fs-mcp`, `install-fs-mcp`.
- `.github/workflows/ci.yml`: matriks build/test `rust/fs-mcp` + artifact.
- `TASKS.md`: tambahkan seksi "rust-fs-mcp" dan tutup item L44–45 setelah Phase 4.
- `OCTOFS.md` / `ARCHITECTURE.md`: perbarui catatan implementasi (server MCP kini
  binary Rust; `engine.py` Python tetap untuk orchestrator).
- `skills/` dan wrapper orchestrator: tidak berubah (nama tool dipertahankan).

---

## 13. Risiko & Mitigasi

| Risiko | Dampak | Mitigasi |
|---|---|---|
| Paritas `engine.py` meleset (patch parsing, glob, line numbering) | Tool agent berperilaku beda, Hindsight salah panduan | Contract test golden dari Python; port fungsi 1:1; pertahankan substring pesan error |
| Makro `#[tool_router]` tidak mendukung komposisi/route dinamis | Desain toolset buntu | Phase 0 verifikasi; fallback `ToolRouter` manual atau satu struct per toolset + `ServerHandler` terpisah |
| Kolisi nama tool di `all` (`write_file`, `list_directory`, `move_file`, `search_files`) | `tools/list` invalid/ambigu | `compat` tidak masuk `all`; matriks nama eksplisit diuji di contract test |
| Retain Hindsight hilang untuk klien editor | Pengalaman edit tidak tersimpan | Audit log tetap ditulis; hook HTTP Phase 4; orchestrator in-process tidak terdampak |
| Sandbox Rust lebih longgar (prefix string / symlink) | Celah path traversal | Gunakan perbandingan komponen `Path`, canonicalize, unit test kasus `/allowed-evil` + symlink keluar |
| Perubahan config di 4+ file klien tidak sinkron | Klien gagal start | Update semua file sekaligus lewat skrip; verifikasi `mcp_config.json` dan config lain di review |
| Cutover mengganggu `aseps-octofs` yang sedang dipakai | Agent coding gagal | Cutover bertahap; rollback = kembalikan command Python; engine Python tidak dihapus |
| Binary upstream punya tool/perilaku tak terduga | Scope `compat` melebar | Probe `tools/list` di Phase 0; `compat` ditutup di Phase 4 dan boleh dibatalkan |
| `--enable-roots` (upstream) tidak didukung | Klien yang bergantung Roots | Non-goal v1; dokumentasikan; allowed dirs dari env/arg seperti sekarang |

---

## 14. Metrik Keberhasilan

- Cold start binary `< 50 ms` (baseline Python octofs diukur di Phase 0), RSS idle
  `< 20 MB`.
- `tools/list` per toolset sesuai matriks §4.1 tanpa duplikat/kolisi.
- Contract test paritas: semua field output `octofs_*` cocok dengan golden Python
  (setelah normalisasi path/timestamp); error substring tertangani.
- `pytest tests/servers/octofs` tetap hijau (engine Python tidak berubah).
- `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` hijau di CI.
- Audit log Rust dan Python dapat dibaca bersama (format entri identik).
- Setelah cutover: 1 proses (`rust-fs-mcp --toolset octofs`) menggantikan
  `mcp-octofs-server`; setelah Phase 4: `bin/rust-mcp-filesystem` yatim pensiun.

---

## 15. Non-Goals

- Migrasi `servers/memory`, `knowledge`, `skills`, `document`, `bridge/*`.
- Menghapus atau memangkas 15 tool `rust/mcp-core` (cutover terpisah).
- Menghapus `servers/octofs/engine.py` (dipakai orchestrator/smolagents).
- Dukungan Windows/macOS (proyek Linux/WSL2) atau MCP Roots (`--enable-roots`).
- Media/zip/arsip (kecuali terbukti dibutuhkan untuk toolset `compat`).
- Perubahan skema DB/Hindsight, atau retensi otomatis tanpa persetujuan.

---

## 16. Keputusan yang Diminta

1. **Nama binary & crate**: `bin/rust-fs-mcp` dari `rust/fs-mcp` — setuju?
2. **Cakupan toolset `compat`**: perlu untuk pensiun `bin/rust-mcp-filesystem`
   (Phase 4), atau cukup `octofs` + `core` dan placeholder `rust_fs_binary` dihapus?
3. **Default `--toolset all`** untuk stdio editor, sedangkan `start-all.sh`/cutover
   memakai `--toolset octofs` di port 8010 — setuju?
4. **Hindsight**: audit-log-only dulu (Phase 1–3) lalu hook HTTP opsional (Phase 4) —
   atau tunda seluruh retain Rust dan biarkan orchestrator yang menangani?
5. **Cutover config**: langsung ke semua 4 JSON klien setelah smoke test, atau
   bertahap (satu klien dulu)?
6. **`--read-only`**: default tetap writable (paritas sekarang) dengan flag opsional —
   atau read-only default?
7. **Nasib item `TASKS.md` L44–45** dan `rust_fs_binary`: ditutup di rencana ini
   (Phase 4) atau ditunda?

---

## 17. Hasil Phase 0 (terverifikasi 2026-12-29)

Status: **selesai** — probe `tools/list`, verifikasi komposisi RMCP, baseline metrik.
Artefak uji (sesuai `.cursorrules`) ada di `operasional/sandbox/`:
`probe_mcp_phase0.py`, `phase0_probe_result.json`, `rmcp_compose_probe/`.

### 17.1 Baseline performa (stdio: `initialize` + `tools/list`)

| Kandidat | Tool | init (ms) | `tools/list` (ms) | RSS settle (MB) |
|---|---:|---:|---:|---:|
| `bin/rust-mcp-filesystem` (read-only) | 24 | 7.8 | 4.0 | 4.1 |
| `bin/rust-mcp-filesystem --allow-write` | 24 | 4.7 | 2.1 | 4.2 |
| `bin/mcp-core-rs` (15 tool) | 15 | 4.2 | 1.5 | 7.4 |
| `python -m servers.octofs.server` (8 tool) | 8 | 1310.0 | 6.4 | 77.3 |

Kesimpulan: target `rust-fs-mcp` init < 50 ms dan RSS < 20 MB realistis (pola Rust
lain 4–8 ms / 4–8 MB; Python octofs ~260× lebih lambat saat startup dan ~10× RSS).

### 17.2 Inventaris final tool `compat` (24 tool, upstream 0.3.8)

Daftar **sama** antara mode read-only dan `--allow-write` (gating write terjadi saat
call, bukan saat listing). Nama & parameter wajib (req):

| Grup | Tool (parameter wajib) |
|---|---|
| Baca teks | `read_text_file(path)`, `read_multiple_text_files(paths)`, `head_file(path,lines)`, `tail_file(path,lines)`, `read_file_lines(path,offset)` (+`limit`) |
| Media | `read_media_file(path)`, `read_multiple_media_files(paths)` (+`max_bytes`) |
| Direktori | `list_allowed_directories()`, `list_directory(path)`, `list_directory_with_sizes(path)`, `directory_tree(path)` (+`max_depth`), `get_file_info(path)`, `find_empty_directories(path)`, `calculate_directory_size(root_path)` |
| Pencarian | `search_files(path,pattern)` (+`excludePatterns`,`min/max_bytes`), `search_files_content(path,pattern,query)` (+`is_regex`,`excludePatterns`,`min/max_bytes`), `find_duplicate_files(root_path)` (+`pattern`,`exclude_patterns`,`output_format`) |
| Tulis | `create_directory(path)`, `write_file(path,content)`, `edit_file(path,edits)` (+`dryRun`), `move_file(source,destination)` |
| Arsip | `zip_files(input_files,target_zip_file)`, `zip_directory(input_directory,target_zip_file)` (+`pattern`), `unzip_file(zip_file,target_path)` |

Koreksi terhadap asumsi awal: nama yang benar `read_multiple_text_files` (bukan
`read_multiple_files`), `edit_file` menerima daftar `edits` + `dryRun`; ada 3 tool zip,
media, dan analisis direktori. Karena itu cakupan `compat` jadi 24 tool, bukan ~12.
Usulan: `compat` P0 = 11 tool (read_text_file, read_multiple_text_files, write_file,
edit_file, create_directory, list_directory, directory_tree, move_file, search_files,
get_file_info, list_allowed_directories); 13 sisanya (head/tail/read_file_lines, media,
sizes, content-search, duplicate/empty/dir-size, zip) menyusul di fase 4b.

### 17.3 Komposisi RMCP — terbukti

- `rmcp` 3.17.0 (sama dengan `rust/mcp-core/Cargo.lock`). `#[tool_router(router = octofs_router)]`
  menerima **nama router kustom** (Ident) → beberapa impl block pada struct yang sama
  menghasilkan `octofs_router()`, `core_router()`, `compat_router()` terpisah.
- `ToolRouter::<Self>::new().merge(Self::octofs_router())` menggabungkan router;
  `disable_route(Cow<'static, str>)` + `list_all()` untuk filter `--enabled-tools`;
  tersedia juga `remove_route`, `has_route`, `get`, `call`.
- `#[tool_handler(router = self.build_router())]` menerima ekspresi arbitrer (default
  `Self::tool_router()`), jadi router per-instance yang sudah difilter toolset bisa
  dipakai langsung oleh `call_tool`/`list_tools`/`get_tool`.
- Bukti runtime (`cargo run --offline` di `operasional/sandbox/rmcp_compose_probe`):
  `tools: ["octofs_tree", "read_file"]` (all), `octofs tools: ["octofs_tree"]`,
  `filtered tools: ["octofs_tree"]` (enabled-tools).

Dampak ke desain §4.1/§5: cukup **satu struct `FsTools`** dengan beberapa impl block
`#[tool_router(router = ...)]`; tidak perlu struct komposit atau duplikasi handler.
Multi-endpoint HTTP (§4.2) tinggal membuat instance `FsTools` dengan `toolset` berbeda
per route dari tipe yang sama.

Catatan implementasi kecil: argumen `disable_route`/`with_disabled` bertipe
`impl Into<Cow<'static, str>>`, jadi nama tool yang diambil dari `list_all()`
(`Cow<'static, str>`) bisa langsung dipakai; jangan mengonversi ke `String` lalu borrow.

### 17.4 Keputusan yang direkomendasikan (default jika tidak ada koreksi)

1. Binary `bin/rust-fs-mcp`, crate `rust/fs-mcp` — tetap.
2. `compat` = 24 tool upstream; implementasi P0 11 dulu, Extended 13 menyusul;
   tetap **tidak** digabung ke `all`.
3. Default `--toolset all` = 17 tool (`octofs` 8 + `core` 9); cutover port 8010 pakai
   `--toolset octofs`.
4. Hindsight: audit-log-only di Phase 1–3; hook HTTP opsional di Phase 4.
5. Cutover config bertahap setelah smoke test; rollback ke `mcp-octofs-server` Python.
6. `--read-only` opsional; default tetap writable.
7. `TASKS.md` L44–45 & `rust_fs_binary` ditutup di Phase 4.
8. `--toolset` dan `--enabled-tools` diimplementasi lewat `merge` + `disable_route`
   (terverifikasi, tidak perlu mekanisme lain).

### 17.5 Exit criteria Phase 0

- [x] Daftar tool `compat` final + parameter wajib (24 tool)
- [x] Komposisi multi-toolset RMCP terbukti (compile + run)
- [x] Baseline metrik (init, `tools/list`, RSS) terukur
- [ ] Konfirmasi user atas rekomendasi §17.4 (kotak dicentang bila disetujui)
- Siap **Phase 1**: scaffold `rust/fs-mcp`, `config`, `sandbox`, `audit`, engine octofs
  8 tool + unit test + smoke stdio.

---

## 18. Hasil Phase 1 (selesai 2026-12-30)

Scope terealisasi: crate `rust/fs-mcp` → binary `rust-fs-mcp` (release 4,7 MB),
transport **stdio**, toolset **octofs** (8 tool, paritas `servers/octofs/server.py`).

### 18.1 Struktur terealisasi

```text
rust/fs-mcp/
├── Cargo.toml / Cargo.lock / .gitignore / README.md
└── src/
    ├── main.rs              # CLI (--toolset/--transport/--read-only/--enabled-tools/dirs)
    ├── config.rs            # MCP_ROOT, ALLOWED_DIRECTORIES, MAX_FILE_SIZE_MB, git timeout, read-only
    ├── sandbox.rs           # SafePath + resolve_path(root) — paritas shared/security.py
    ├── audit.rs             # JSONL audit — paritas shared/security.py + rust/mcp-core
    ├── testutil.rs          # helper test (cfg(test))
    ├── toolsets/
    │   ├── mod.rs           # enum Toolset
    │   └── octofs.rs        # FsTools: 8 handler MCP + audit_mutation + build_router
    └── engine/
        ├── mod.rs           # splitlines, fnmatch, iter_files, decode, glob
        ├── tree.rs read.rs write.rs edit.rs patch.rs search.rs find.rs git.rs
```

### 18.2 Verifikasi

- `cargo test --offline`: **47 passed** (config 2, sandbox 6, audit 1, engine/mod 4,
  tree 4, read 6, write 3, edit 4, patch 5, search 3, find 2, git 4, toolsets 1, CLI 2).
- `cargo clippy --offline --all-targets -- -D warnings`: hijau.
- `cargo fmt --check`: hijau.
- Smoke stdio (`operasional/sandbox/smoke_fs_mcp.py`): **23 check lulus** —
  `tools/list` 8 tool + skema/default (`octofs_git.ref`, `required=["root"]`);
  write → read (range + nomor baris) → edit → patch → search → find → tree → git;
  penolakan traversal dengan JSON `{"status":"error"}`; audit log 3 entri
  (`octofs_write`, `octofs_edit`, `octofs_patch`) dengan id 8-hex + timestamp `Z`
  + metadata `replacements`; `--enabled-tools octofs_read` hanya mendaftarkan 1 tool
  dan menolak call tool lain; `--read-only` menolak write.
- Metrik binary (stdio, probe yang sama dengan §17.1): init **3,5 ms**,
  `tools/list` **1,0 ms**, RSS **5,6 MB** — jauh di bawah target §14 (init < 50 ms,
  RSS < 20 MB) dan ~2× lebih ringan dari `mcp-core-rs` (7,4 MB); Python octofs
  pembanding: 1310 ms / 77,3 MB.

### 18.3 Catatan implementasi & penyimpangan kecil

- Timestamp audit memakai `to_rfc3339_opts(SecondsFormat::Micros, true)` → akhiran
  `Z`, sesuai `shared/security.py`. (`rust/mcp-core/src/audit.rs` memakai `false`
  sehingga menghasilkan `+00:00`; kandidat perbaikan kecil di luar scope.)
- `octofs_git`: `kill_on_drop(true)` agar timeout tidak menyisakan proses `git`;
  ref regex, clamp `limit` 1..=500, dan batas output 50.000 char persis Python.
- `octofs_search` memakai crate `regex` (tanpa backreference/lookaround); pola valid
  Python dengan fitur tersebut → `Invalid regex: ...` (didokumentasikan di README).
- CLI Phase 1: `--toolset` hanya `octofs` (lainnya exit 2 dengan pesan Phase 2);
  `--transport` hanya `stdio` (lainnya exit 2, Phase 3). `FS_MCP_TOOLSET` default
  sementara `octofs`; Phase 2 mengubah default ke `all` (17 tool).
- `--read-only` / `FS_MCP_READ_ONLY` menolak mutasi di engine dengan
  `"Server is in read-only mode"` (berbentuk JSON error dan diaudit).
- Respons `octofs_edit`/`octofs_patch` menyertakan
  `"hindsight":{"status":"skipped","reason":"rust server: audit-log only"}`
  sampai hook HTTP Phase 4.
- Binary belum disalin ke `bin/` (cutover Phase 3); saat ini di
  `rust/fs-mcp/target/release/rust-fs-mcp`.

### 18.4 Exit criteria Phase 1

- [x] Crate + `config` + `sandbox` + `audit`
- [x] Engine octofs 8 tool (semantik, batas, dan pesan error paritas Python)
- [x] Handler MCP 8 tool + `build_router()` siap komposisi multi-toolset
- [x] Unit test 47 hijau; clippy + fmt hijau
- [x] Smoke stdio 23 check lulus; metrik terukur
- Berikut **Phase 2**: `fs_core` (6 tool paritas + 3 aditif), router `core` & `all`
  (17 tool), default `--toolset all`, contract test core.

---

## 19. Hasil Phase 2 (selesai 2026-12-30)

Scope: toolset `core` (9 tool), router `all` (17 tool), default `--toolset all`,
contract test core terhadap `bin/mcp-core-rs`.

### 19.1 Perubahan kode

- `src/fs_core.rs` — 6 tool paritas 1:1 `rust/mcp-core/src/filesystem.rs`
  (`read_file`, `write_file`, `list_directory`, `search_files`, `delete_file`,
  `move_file`; encoding, pesan error, dan glob identik) + 3 tool aditif:
  `create_directory`, `get_file_info`, `list_allowed_directories`. Guard
  `read_only` ditambahkan di semua mutator core.
- `src/toolsets/core.rs` — 9 handler MCP (`core_router`) + wrapper
  `pub(crate) fn router()`.
- `src/toolsets/mod.rs` — `AppState`, `FsTools`, helper `ok_text`/`ok_json`/`tool_err`,
  dan `build_router()`: `Octofs → 8`, `Core → 9`, `All → merge(octofs, core) = 17`,
  `--enabled-tools` memfilter hasil gabungan via `disable_route`.
- `src/toolsets/octofs.rs` — sekarang hanya handler octofs + audit; `router()`
  membungkus `octofs_router()` (fungsi hasil makro bersifat module-private).
- `src/main.rs` — default `FS_MCP_TOOLSET`/toolset menjadi `all`; `core` dan `all`
  diterima; `compat` tetap ditolak (`exit 2`, pesan Phase 4).
- `Cargo.toml` — tambah `encoding_rs = "0.8"`, `glob = "0.3"` (paritas mcp-core).

### 19.2 Verifikasi

- `cargo test --offline`: **58 passed** (+11 test: `fs_core` 9, router 2, dst.).
- `cargo clippy --offline --all-targets -- -D warnings` dan `cargo fmt --check`: hijau.
- Smoke Phase 1 (`smoke_fs_mcp.py`): tetap **SMOKE OK** (tidak ada regresi).
- Contract test core (`operasional/sandbox/contract_core_fs.py`): **CONTRACT CORE OK**
  - `tools/list --toolset core` = 9 tool (6 paritas + 3 aditif);
  - **schema parity** 6/6 (nama, deskripsi, `required`, properties+default) vs
    `bin/mcp-core-rs`;
  - **behavior parity 22/22** panggilan pada fixture identik (read/write/list/
    search/move/delete, error path, traversal, encoding latin-1, encoding tak
    dikenal) — output identik termasuk pesan error & `isError`;
  - toolset listing: `octofs`=8, `core`=9, `all`=17 unik, **tanpa flag=17 (`all`)**;
  - `--enabled-tools octofs_read,read_file` lintas toolset = 2 tool;
  - 3 tool aditif berfungsi (`create_directory`, `get_file_info`,
    `list_allowed_directories`);
  - `--toolset all --read-only` menolak `write_file` (`Server is in read-only mode`);
  - `--toolset compat` exit 2 dengan pesan Phase 4.
- Metrik binary (release, stdio): `all`/default → 17 tool, init **3,6–3,8 ms**,
  `tools/list` 1,3–1,4 ms, RSS **6,0–6,1 MB**; `core` → init 5,4 ms, RSS 5,9 MB.

### 19.3 Exit criteria Phase 2

- [x] `fs_core` 6 tool paritas + 3 tool aditif
- [x] Router `core` & `all` (17 tool unik), default `--toolset all`
- [x] Contract test core: schema 6/6 + behavior 22/22 identik dengan `mcp-core-rs`
- [x] Unit test 58 hijau; clippy + fmt hijau; smoke Phase 1 tanpa regresi
- Berikut **Phase 3**: sarana contract test octofs vs Python (golden fixture),
  transport Streamable HTTP + route `/mcp` & `/mcp/{toolset}`, cutover config
  editor (`aseps-octofs` → `bin/rust-fs-mcp`), salin binary ke `bin/`, update
  `scripts/start-all.sh`, Makefile, CI.

---

## 20. Hasil Phase 3 (selesai 2026-12-30)

Scope: contract test octofs vs golden Python, Streamable HTTP + multi-route,
binary di `bin/`, cutover config editor + orchestrator + `start-all.sh`,
Makefile, CI, dokumentasi.

### 20.1 Transport Streamable HTTP (`src/main.rs`)

- `Cargo.toml`: rmcp fitur `transport-streamable-http-server`, tambah `axum = "0.8"`.
- `--transport http --host <addr> --port <port>` (dengan `--toolset`, `--read-only`,
  `--enabled-tools` yang sama seperti stdio):
  - `--toolset all` → `/mcp` (17 tool), `/mcp/octofs` (8), `/mcp/core` (9) dalam
    satu proses;
  - toolset tunggal → hanya `/mcp`.
- Konfigurasi server: `StreamableHttpServerConfig::default()
  .with_legacy_session_mode(false).with_json_response(true)` (sama dengan
  `mcp-core-rs`); route tak dikenal → 404.

### 20.2 Contract test octofs vs golden Python

- `operasional/sandbox/contract_octofs_fs.py` — membangun workspace deterministik
  (fixture teks/biner/non-UTF-8/tersembunyi + repo git dengan commit ber-tanggal
  tetap), menjalankan 35 operasi melalui `servers/octofs/engine.py`, menyimpan
  golden ternormalisasi ke `operasional/sandbox/golden_octofs.json`, lalu
  menjalankan 35 operasi yang sama via `rust-fs-mcp --toolset octofs` dan
  membandingkan hasilnya.
- Cakupan 35 operasi: tree (3), read (6), write (2), edit (5), patch (4),
  search (4), find (3), tree error, git (7: status/log/branch/show/diff +
  subcommand invalid + ref tidak aman).
- Hasil: **35/35 identik** setelah normalisasi `<WS>` (path workspace) dan 3 pesan
  error yang detailnya memang berbeda (`File is not valid UTF-8`, `Invalid regex`,
  `Unsafe git ref` cukup dibandingkan prefix-nya; substring untuk panduan
  Hindsight tetap sama).
- Temuan: (a) audit log harus berada di luar workspace uji (`MCP_ROOT` terpisah)
  agar tidak ikut ter-scan/git-status; (b) `octofs_git` Rust lossy-decode output
  git sedangkan Python strict → crash `UnicodeDecodeError` pada `git show` berisi
  byte non-UTF-8; didokumentasikan sebagai divergensi yang disengaja dan fixture
  mengecualikan `nonutf8.txt` dari git.

### 20.3 Cutover

- Binary release disalin ke `bin/rust-fs-mcp` (`cmp` terhadap target = identik).
- Config editor (semua memakai `bin/rust-fs-mcp --toolset octofs`):
  `mcp_config.json`, `config/cline_mcp_settings.json`, `config/mcp_universal.json`,
  `config/claude_desktop_config.json`, `.cursor/mcp.json`, dan Zed user settings
  (`aseps-octofs`, `remote: true`, backup di
  `operasional/sandbox/zed_settings_backup_before_phase3_cutover.json`).
  Zed langsung me-respawn `bin/rust-fs-mcp --toolset octofs` (terverifikasi via `ps`).
- `scripts/start-all.sh`: entri `octofs:bin/rust-fs-mcp:8010` dijalankan mode
  `--toolset octofs --transport http`, endpoint `http://127.0.0.1:8010/mcp`.
- `servers/orchestrator/main.py`: endpoint `octofs` → `http://127.0.0.1:8010/mcp`
  (`MCPStreamableHTTPTool`); test `tests/servers/orchestrator/test_octofs_integration.py`
  ikut diperbarui. `servers/octofs/server.py` tetap ada sebagai rollback;
  `engine.py` tetap dipakai smolagents in-process.
- `Makefile`: target `build-fs-mcp`, `install-fs-mcp` (ditambahkan ke `.PHONY`).
- `.github/workflows/ci.yml`: job `rust` jadi matriks `rust/mcp-core` (artifact
  `mcp-core-rs`) + `rust/fs-mcp` (artifact `rust-fs-mcp`); `cargo fmt --check`,
  `clippy -D warnings`, `test --locked`, `build --release --locked`.
  `python scripts/validate_workflows.py` → OK semua 5 workflow.
- Dokumentasi: `README.md` crate (status Phase 3, HTTP, route, divergensi),
  `OCTOFS.md`, `DEPLOYMENT.md`, `README.md`, `TASKS.md` (seksi rust-fs-mcp),
  `ARCHITECTURE.md`.

### 20.4 Verifikasi

- `cargo test --locked --offline`: **58 passed**; `clippy -D warnings` + `fmt --check`: hijau.
- `smoke_fs_mcp.py`: **SMOKE OK** (23 check, tanpa regresi).
- `smoke_fs_mcp_http.py`: **HTTP SMOKE OK** — 9 check: `/mcp` 17, `/mcp/octofs` 8,
  `/mcp/core` 9, call lintas route, isolasi route (core tidak bisa memanggil tool
  octofs), route tak dikenal 404, toolset tunggal hanya `/mcp`.
- `contract_core_fs.py`: **CONTRACT CORE OK** (schema 6/6, behavior 22/22, listing
  8/9/17, default all, additive, read-only, compat blocked).
- `contract_octofs_fs.py`: **OCTOFS CONTRACT OK** (35/35 operasi identik).
- Validasi JSON kelima config editor: OK. `bash -n scripts/start-all.sh`: OK.
- `ps`: Zed menjalankan `bin/rust-fs-mcp --toolset octofs` (cutover live).

### 20.5 Exit criteria Phase 3

- [x] Contract test octofs vs golden Python (35 operasi)
- [x] Transport Streamable HTTP + `/mcp`, `/mcp/octofs`, `/mcp/core`
- [x] Binary di `bin/rust-fs-mcp` (identik dengan release build)
- [x] Cutover config editor, Zed settings, `start-all.sh`, endpoint orchestrator
- [x] `Makefile` (`build-fs-mcp`/`install-fs-mcp`) + CI matriks `rust`
- [x] Dokumentasi diperbarui (`README` crate, `OCTOFS.md`, `DEPLOYMENT.md`,
  `README.md`, `ARCHITECTURE.md`, `TASKS.md`, rencana ini)
- Tersisa opsional **Phase 4**: toolset `compat` (24 tool) + pensiun
  `bin/rust-mcp-filesystem` + `rust_fs_binary`; hook Hindsight HTTP; crate
  `rust/common`; arsip `servers/octofs/server.py`; tutup `TASKS.md` L44–45.

---

## 21. Hasil Phase 4 (selesai 2026-12-30)

Scope: toolset `compat` (24 tool), pensiun binary yatim + placeholder
`rust_fs_binary`, hook Hindsight HTTP. Dua item opsional ditunda (lihat §21.4).

### 21.1 Toolset `compat` (24 tool)

- `src/fs_compat.rs` — implementasi 24 fungsi: teks (`read_text_file`,
  `read_multiple_text_files`, `head_file`, `tail_file`, `read_file_lines`),
  media base64 (`read_media_file`, `read_multiple_media_files`), direktori
  (`list_directory`, `list_directory_with_sizes`, `directory_tree`,
  `get_file_info`, `list_allowed_directories`, `find_empty_directories`,
  `calculate_directory_size`), pencarian (`search_files`,
  `search_files_content`, `find_duplicate_files`), tulis (`create_directory`,
  `write_file`, `edit_file` dengan `edits[]` + `dryRun`, `move_file`), arsip
  (`zip_files`, `zip_directory`, `unzip_file`).
- `src/zip_min.rs` — penulis ZIP STORE murni Rust (CRC32, local header, central
  directory, EOCD) + pembaca/ekstraktor STORE; validasi nama entri anti
  zip-slip (`..`, path absolut, backslash ditolak). Arsip berkompresi (DEFLATE)
  didelegasikan ke `/usr/bin/unzip` setelah validasi nama entri (STORE murni
  terverifikasi roundtrip dengan `unzip_file` internal).
- `src/toolsets/compat.rs` — tipe server terpisah **`CompatTools`** (router
  `compat_router`, `build_router()` dengan filter `--enabled-tools`). Tipe
  terpisah diperlukan karena 7 nama tool bertabrakan dengan `core` (mis.
  `write_file`, `get_file_info`) dan makro `#[tool]` membuat helper per nama di
  tipe server. `all` tetap 17 tool (compat tidak digabung).
- `main.rs`: `--toolset compat` (stdio/HTTP) berjalan; route HTTP baru
  `/mcp/compat` saat toolset `all`.
- Schema diverifikasi terhadap `operasional/sandbox/upstream_tools_schema.json`
  (hasil probe upstream 0.3.8 sebelum binary dihapus): nama, `required`, nama
  properti, dan tipe dasar cocok untuk ke-24 tool.

### 21.2 Pensiun binary yatim & placeholder

- `bin/rust-mcp-filesystem` dihapus; `bin/rust-fs-mcp` diperbarui ke release
  Phase 4 (via copy + `mv` atomik karena proses Zed sedang memegang file lama:
  "Text file busy").
- `shared/config.py`: `rust_fs_binary = Path("/home/aseps/MCP/bin/rust-fs-mcp")`.
- `TASKS.md`: item L44–45 (`Putuskan nasib binary yatim…`, `Resolve placeholder
  rust_fs_binary…`) ditandai `[x]`; seksi `rust-fs-mcp` Phase 4 dicentang.

### 21.3 Hook Hindsight HTTP

- Python: `servers/memory/server.py` menambah custom route FastMCP
  `POST /hindsight/experience` (payload `{tool, path, root, result, action_taken}`)
  yang memanggil `servers.octofs.hindsight.retain_experience_async` (store +
  auto-reflect saat gagal). JSON invalid → 400.
- Rust: `Cargo.toml` tambah `reqwest` (`default-features=false`, fitur `json`);
  `config.rs` menambah `FS_MCP_HINDSIGHT_URL`, `FS_MCP_HINDSIGHT_ENABLED`
  (fallback `OCTOFS_HINDSIGHT_ENABLED`), `FS_MCP_HINDSIGHT_TIMEOUT_SECONDS`
  (fallback `OCTOFS_HINDSIGHT_TIMEOUT_SECONDS`, default 5 dtk).
- `toolsets/octofs.rs::hindsight_status` (async, best-effort):
  disabled → `{"status":"disabled"}`; URL unset → `{"status":"skipped","reason":
  "rust server: audit-log only"}`; URL set → POST payload (result snapshot tanpa
  `hindsight`, `action_taken` diformat sama dengan server Python termasuk
  `replace_all=True/False`); gagal/timeout → `{"status":"error","error":...}`
  tanpa menggagalkan tool. Berlaku untuk `octofs_edit` dan `octofs_patch`
  (sukses maupun gagal).
- URL operasional: `http://127.0.0.1:8001/hindsight/experience` (memory server).

### 21.4 Item yang ditunda (dengan alasan)

- **Ekstraksi crate `rust/common`** (config/sandbox/audit): ditunda — duplikasi
  antar `mcp-core` & `fs-mcp` kecil (~250 LOC) dan `mcp-core` sudah stabil;
  refactor workspace berisiko tanpa manfaat fungsional saat ini.
- **Arsip `servers/octofs/server.py`**: ditunda — dipertahankan sebagai fallback
  rollback dan diimpor langsung oleh test Python (`test_octofs.py`,
  `test_hindsight_integration.py`); `engine.py` tetap dipakai orchestrator.

### 21.5 Verifikasi

- `cargo test --locked --offline`: **69 passed** (+11: `fs_compat` 8, `zip_min` 3);
  `clippy --all-targets -D warnings` + `fmt --check` hijau.
- `smoke_fs_mcp.py`: **SMOKE OK**; `smoke_fs_mcp_http.py`: **HTTP SMOKE OK**
  (ditambah check `/mcp/compat` = 24).
- `contract_core_fs.py`: **CONTRACT CORE OK** (check compat blocked diganti
  menjadi compat = 24 tool).
- `contract_octofs_fs.py`: **OCTOFS CONTRACT OK** (35/35).
- `contract_compat_fs.py` (baru): **COMPAT CONTRACT OK** — 24 nama + schema
  parity (nama/required/properti/tipe), 33 check fungsional seluruh 24 tool
  (termasuk zip roundtrip + zip-slip rejection via unit test), filter
  `--enabled-tools`.
- `smoke_hindsight_hook.py` (baru): **HINDSIGHT HOOK OK** — payload edit/patch
  (termasuk `action_taken` persis format Python), outcome gagal tetap dikirim,
  hook mati → tool tetap sukses + `hindsight.status=error`, flag disabled tidak
  memanggil hook, route memory server asli mengembalikan
  `{"status":"retained","experience_id":...}`, JSON invalid → 400.
- Python: `ruff check` + `ruff format --check` + `py_compile`
  `servers/memory/server.py` OK; `pytest
  tests/servers/orchestrator/test_octofs_integration.py
  tests/test_validate_workflows.py` → 30 passed; `get_settings().rust_fs_binary`
  = `/home/aseps/MCP/bin/rust-fs-mcp`.
- `bin/rust-fs-mcp` identik (`cmp`) dengan `rust/fs-mcp/target/release/rust-fs-mcp`.

### 21.6 Exit criteria Phase 4

- [x] Toolset `compat` 24 tool (skema = upstream, fungsional, `--enabled-tools`)
- [x] `bin/rust-mcp-filesystem` dipensiunkan; `rust_fs_binary` diarahkan ke `bin/rust-fs-mcp`
- [x] Hook Hindsight HTTP (Python route + Rust client + smoke end-to-end)
- [x] `TASKS.md` L44–45 & seksi `rust-fs-mcp` Phase 4 ditutup
- [x] Dokumentasi: `rust/fs-mcp/README.md`, `ARCHITECTURE.md`, `TASKS.md`,
  `docs/plan_rust_fs_mcp.md` (§21)
- [ ] Ditunda opsional: crate `rust/common`; arsip `servers/octofs/server.py`
