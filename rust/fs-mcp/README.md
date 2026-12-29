# rust-fs-mcp

Satu binary Rust untuk banyak tool filesystem dalam satu proses, memakai
[RMCP](https://github.com/modelcontextprotocol/rust-sdk). Rencana lengkap:
`docs/plan_rust_fs_mcp.md`.

## Status: Phase 4

- Transport: **stdio** dan **Streamable HTTP**
- Toolset: **all** (default, 17 tool) = `octofs` (8) + `core` (9);
  **compat** (24 tool, nama & parameter mengikuti upstream `rust-mcp-filesystem`)
- Binary terpasang di `bin/rust-fs-mcp`; config editor, `start-all.sh`,
  orchestrator, dan `rust_fs_binary` sudah cutover. Binary yatim
  `bin/rust-mcp-filesystem` sudah dipensiunkan.
- Retain Hindsight untuk `octofs_edit`/`octofs_patch` tersedia lewat hook HTTP
  (`FS_MCP_HINDSIGHT_URL` → memory server `POST /hindsight/experience`).

## Build & test

```sh
cd rust/fs-mcp
cargo build --release --offline     # binary: target/release/rust-fs-mcp
cargo test --offline
cargo clippy --offline --all-targets -- -D warnings
cargo fmt --check
```

## Jalankan

```sh
# stdio (default), toolset all (17 tool)
./target/release/rust-fs-mcp

# pilih toolset lain
./target/release/rust-fs-mcp --toolset octofs   # 8 tool
./target/release/rust-fs-mcp --toolset core     # 9 tool
./target/release/rust-fs-mcp --toolset compat   # 24 tool (upstream-compatible)

# Streamable HTTP
./target/release/rust-fs-mcp --transport http --port 8010 --toolset octofs
#   -> http://127.0.0.1:8010/mcp
./target/release/rust-fs-mcp --transport http --port 8011            # default toolset all
#   -> http://127.0.0.1:8011/mcp, /mcp/octofs, /mcp/core, /mcp/compat

# flag lain
#   --host <addr>            default 127.0.0.1
#   --read-only              tolak write/edit/patch/delete/move/create_directory
#   --enabled-tools a,b      hanya daftarkan tool tertentu (bisa lintas toolset)
#   [ALLOWED_DIRECTORIES]... override daftar allowed dir dari env
```

Catatan route HTTP: dengan `--toolset all`, satu proses melayani `/mcp` (17 tool),
`/mcp/octofs` (8), `/mcp/core` (9), dan `/mcp/compat` (24). Dengan toolset tunggal,
hanya `/mcp` yang dipasang. Transport memakai Streamable HTTP (tanpa SSE legacy).

Konfigurasi klien (contoh Zed `context_servers`, ingat `remote: true` untuk WSL):

```json
{
  "context_servers": {
    "aseps-octofs": {
      "remote": true,
      "command": "/home/aseps/MCP/bin/rust-fs-mcp",
      "args": ["--toolset", "octofs"],
      "env": {
        "MCP_ROOT": "/home/aseps/MCP",
        "ALLOWED_DIRECTORIES": "[\"/home/aseps/MCP\",\"/home/aseps/Workspace\",\"/tmp\"]"
      }
    }
  }
}
```

## Tool

### Toolset `octofs` (8) — paritas `servers/octofs/server.py`

`octofs_tree`, `octofs_read`, `octofs_write`, `octofs_edit`, `octofs_patch`,
`octofs_search`, `octofs_find`, `octofs_git`. Nama, parameter, default, dan
bentuk JSON respons sama dengan server Python (`{"status":"ok",...}` sukses,
`{"status":"error","error":"..."}` gagal). Mutasi (`write`/`edit`/`patch`)
dicatat ke `<MCP_ROOT>/logs/audit.log` dengan format entri yang sama dengan
`shared/security.py` dan `rust/mcp-core`.

Retain Hindsight (`hindsight` field pada `octofs_edit`/`octofs_patch`):

| Kondisi | Nilai `hindsight` |
|---|---|
| `FS_MCP_HINDSIGHT_ENABLED=false` (atau `OCTOFS_HINDSIGHT_ENABLED=false`) | `{"status":"disabled"}` |
| `FS_MCP_HINDSIGHT_URL` tidak diset | `{"status":"skipped","reason":"rust server: audit-log only"}` |
| URL diset & memory server hidup | respons memory server, mis. `{"status":"retained","experience_id":"..."}` (atau `learning_id` saat gagal → auto-reflect) |
| URL diset tapi gagal/timeout | `{"status":"error","error":"..."}` — tool tetap sukses |

Hook memory server: `POST /hindsight/experience` body
`{tool, path, root, result, action_taken}` (custom route FastMCP; aktif di
transport HTTP/SSE). Di `scripts/start-all.sh` memory ada di
`http://127.0.0.1:8001` sehingga URL Rust = `http://127.0.0.1:8001/hindsight/experience`.

### Toolset `core` (9)

6 tool paritas penuh dengan `rust/mcp-core/src/filesystem.rs` (nama, skema,
pesan error, encoding, hasil identik — diverifikasi contract test vs binary
`bin/mcp-core-rs`): `read_file`, `write_file`, `list_directory`, `search_files`,
`delete_file`, `move_file`.

3 tool aditif: `create_directory(path)`, `get_file_info(path)`,
`list_allowed_directories()`.

### Toolset `compat` (24) — pengganti `rust-mcp-filesystem`

Nama tool, parameter wajib, dan properti mengikuti skema upstream 0.3.8
(diverifikasi contract test terhadap `operasional/sandbox/upstream_tools_schema.json`):

- Baca teks: `read_text_file`, `read_multiple_text_files`, `head_file`,
  `tail_file`, `read_file_lines`
- Media: `read_media_file`, `read_multiple_media_files` (base64 + mime)
- Direktori: `list_allowed_directories`, `list_directory`,
  `list_directory_with_sizes`, `directory_tree`, `get_file_info`,
  `find_empty_directories`, `calculate_directory_size`
- Pencarian: `search_files`, `search_files_content`, `find_duplicate_files`
- Tulis: `create_directory`, `write_file`, `edit_file` (`edits[]` + `dryRun`),
  `move_file`
- Arsip: `zip_files`, `zip_directory`, `unzip_file`

Detail implementasi `compat`:
- `edit_file` menerapkan `edits` berurutan (masing-masing mengganti 1 kemunculan
  pertama; `oldText` tidak ditemukan → error); `dryRun` tidak menulis file.
- `search_files`/`search_files_content` memakai glob `fnmatch`-style (sama dengan
  octofs) + `excludePatterns` + batas `min_bytes`/`max_bytes`.
- `zip_files`/`zip_directory` menulis ZIP **STORE** (tanpa kompresi, murni Rust).
  `unzip_file` mengekstrak STORE secara internal; arsip berkompresi (DEFLATE)
  didelegasikan ke `/usr/bin/unzip` setelah semua nama entri divalidasi
  (menolak path absolut, `..`, backslash — anti zip-slip).
- `find_empty_directories`/`find_duplicate_files` mengembalikan teks (default)
  atau JSON (`output_format="json"`); `calculate_directory_size` default
  human-readable atau `output_format="bytes"`.

### Toolset `all` (17, default)

Gabungan `octofs` + `core`; tidak ada kolisi nama. `compat` sengaja terpisah
(7 nama bertabrakan dengan `core`, mis. `write_file`) dan diakses lewat
`--toolset compat` atau route `/mcp/compat`.

## Konfigurasi (env)

| Variabel | Default | Catatan |
|---|---|---|
| `MCP_ROOT` | `/home/aseps/MCP` | lokasi `logs/audit.log` |
| `ALLOWED_DIRECTORIES` | JSON list `["/home/aseps/MCP","/home/aseps/Workspace","/tmp"]` | di-parse sebagai JSON (fallback CSV) |
| `MAX_FILE_SIZE_MB` | `10` | batas baca file, search, `octofs_write` |
| `OCTOFS_GIT_TIMEOUT_SECONDS` | `15` | timeout `octofs_git` |
| `FS_MCP_TOOLSET` | `all` | `--toolset` lebih kuat |
| `FS_MCP_TRANSPORT` | `stdio` | `--transport` lebih kuat |
| `FS_MCP_READ_ONLY` | `false` | `--read-only` lebih kuat |
| `FS_MCP_HINDSIGHT_URL` | unset | mis. `http://127.0.0.1:8001/hindsight/experience` |
| `FS_MCP_HINDSIGHT_ENABLED` | `true` | fallback `OCTOFS_HINDSIGHT_ENABLED` |
| `FS_MCP_HINDSIGHT_TIMEOUT_SECONDS` | `5.0` | fallback `OCTOFS_HINDSIGHT_TIMEOUT_SECONDS` |

## Perbedaan yang disengaja dari engine Python

- `octofs_search` memakai crate `regex` (tanpa backreference/lookaround). Pola
  valid Python yang memakai fitur tersebut akan mengembalikan error
  `Invalid regex: ...`.
- `octofs_git` di Rust men-decode stdout/stderr git secara lossy; versi Python
  (`subprocess text=True`) melempar `UnicodeDecodeError` bila output berisi byte
  non-UTF-8 (mis. `git show` commit dengan file biner).
- `--read-only` menolak mutasi di semua toolset dengan `"Server is in read-only mode"`.
- Linux/WSL2 saja (atomic write memakai `PermissionsExt`, symlink Unix).

## Keamanan

Paritas `shared/security.py` + `servers/octofs/engine.py`: tolak komponen `..`;
expand `~`; canonicalize (symlink escape ditolak); containment per komponen
path; `root` + path relatif divalidasi ulang; ignore dirs (`.git`,
`node_modules`, `.venv`, `target`, …); symlink tidak pernah ditelusuri/dibaca;
sniff biner `\x00` 8192 byte pertama; atomic write (temp + fsync + rename, mode
file lama dipertahankan); git read-only dengan whitelist subcommand + validasi
ref (`^-` dan karakter tak aman ditolak); zip anti zip-slip.

## Verifikasi

- Unit test: **69 test** (`cargo test --locked --offline`); clippy + fmt hijau.
- `operasional/sandbox/smoke_fs_mcp.py` — SMOKE OK (23 check: octofs + audit + flags).
- `operasional/sandbox/smoke_fs_mcp_http.py` — HTTP SMOKE OK (`/mcp` 17,
  `/mcp/octofs` 8, `/mcp/core` 9, `/mcp/compat` 24, isolasi route, 404).
- `operasional/sandbox/contract_core_fs.py` — CONTRACT CORE OK (schema 6/6,
  behavior 22/22 vs `mcp-core-rs`, listing 8/9/17, default all, compat 24).
- `operasional/sandbox/contract_octofs_fs.py` — OCTOFS CONTRACT OK (35/35 operasi
  identik dengan golden `servers/octofs/engine.py`).
- `operasional/sandbox/contract_compat_fs.py` — COMPAT CONTRACT OK (24 nama +
  schema vs upstream, fungsional ke-24 tool, `--enabled-tools` filter).
- `operasional/sandbox/smoke_hindsight_hook.py` — HINDSIGHT HOOK OK (payload edit/
  patch, failure outcome, hook mati → error tapi tool sukses, disabled, route
  memory server asli → `retained`, invalid JSON → 400).
