# Octofs — MCP untuk AI Coding Agent

`servers/octofs` adalah MCP server yang dirancang khusus untuk **AI coding agent** (Claude Desktop, Cline, Cursor, smolagents, OMP). Berbeda dari `core` yang bersifat umum, Octofs fokus pada alur kerja *code reading & editing* yang hemat token dan aman: 8 "lengan" tool yang masing-masing punya satu tugas jelas.

Semua operasi path divalidasi lewat `shared/security.py` (`SafePath`) sehingga hanya boleh mengakses `ALLOWED_DIRECTORIES`.

## Daftar Tool (8 Lengan)

| Tool | Fungsi | Parameter utama |
|---|---|---|
| `octofs_tree` | Struktur direktori ringkas & terurut; otomatis mengabaikan `.git`, `node_modules`, `__pycache__`, `.venv`, cache, `dist`, `build`, dll. | `path`, `root?`, `max_depth=3`, `include_hidden=false`, `max_entries=2000` |
| `octofs_read` | Baca file teks UTF-8 dengan **nomor baris**; dukung rentang baris dan batas karakter. Menolak file biner / terlalu besar. | `path`, `root?`, `start_line=1`, `end_line?`, `max_chars=50000` |
| `octofs_write` | Buat / timpa file secara **atomik** (temp file + `os.replace`), parent directory dibuat otomatis. | `path`, `content`, `root?` |
| `octofs_edit` | Ganti substring **persis**. Gagal bila `old_text` tidak ditemukan atau ambigu (>1 match) kecuali `replace_all=true`. | `path`, `old_text`, `new_text`, `root?`, `replace_all=false` |
| `octofs_patch` | Terapkan **unified diff** ke satu file. Semua context line divalidasi dulu; bila mismatch file tidak disentuh. | `path`, `patch`, `root?` |
| `octofs_search` | Pencarian regex lintas file teks dengan filter glob dan nomor baris. | `pattern`, `path`, `root?`, `glob="*"`, `case_sensitive=false`, `max_results=200` |
| `octofs_find` | Cari file berdasarkan glob pada path relatif atau nama file. | `pattern`, `path`, `root?`, `max_results=500` |
| `octofs_git` | Subcommand git **read-only** terverifikasi: `status`, `diff`, `log`, `show`, `branch`. | `root`, `subcommand="status"`, `ref?`, `path?`, `limit=20`, `staged=false` |

Semua tool mengembalikan dict dengan `status: "ok" | "error"`; error tidak melempar exception ke klien MCP, melainkan `{"status": "error", "error": "..."}` dan tercatat di log sebagai `octofs_tool_failed`.

## Cara Pakai Path

- `path` absolut: langsung divalidasi terhadap `ALLOWED_DIRECTORIES`.
- `path` relatif + `root`: path diresolve terhadap `root` (mis. `root="/home/aseps/Workspace/app"`, `path="src/main.py"`).
- Path traversal (`..`) dan path di luar allowed directory ditolak (`UnsafePathError`).

## Alur Kerja Khas Coding Agent

1. `octofs_tree(root)` → pahami struktur proyek.
2. `octofs_search("def handle_request", path=root, glob="*.py")` → temukan kode relevan.
3. `octofs_read("src/api.py", root=root, start_line=40, end_line=120)` → baca dengan nomor baris.
4. Edit:
   - perubahan kecil → `octofs_edit(...)` (unik, gagal bila ambigu);
   - multi-hunk → `octofs_patch(...)` dari `git diff` / unified diff standar.
5. Verifikasi: `octofs_git(root, "diff")`, `octofs_git(root, "status")`.
6. File baru → `octofs_write("src/new.py", "...", root=root)`.

## Keamanan

- Sandbox path memakai `SafePath` (resolusi symlink + `is_relative_to`), sama seperti core.
- **Symlink tidak pernah ditelusuri**: `search`/`find` melewati symlink, `tree` menandainya
  `type: "symlink"` dengan ukuran `lstat` (tanpa mengikuti target), sehingga symlink ke luar
  `ALLOWED_DIRECTORIES` tidak bisa membaca/membocorkan file.
- File biner ditolak pada `read`/`edit`/`patch` dan dilewati saat `search`.
- Batas ukuran file mengikuti `MAX_FILE_SIZE_MB` (default 10 MB) untuk `read`, `write`, dan `search`.
- `octofs_git` hanya mengizinkan 5 subcommand read-only, memvalidasi `ref` agar tidak bisa menyuntik opsi (mis. `--output=`), membatasi output 50 KB, dan timeout diatur via `OCTOFS_GIT_TIMEOUT_SECONDS` (default 15 detik).
- Penulisan atomik mempertahankan **mode/permission file lama** dan mencegah file korup bila proses terputus. `octofs_patch` mempertahankan line ending CRLF/LF.
- **Audit**: setiap mutasi (`octofs_write`, `octofs_edit`, `octofs_patch`) dicatat ke `<MCP_ROOT>/logs/audit.log` lewat `shared.security.audit_log()` (format JSONL sama dengan core Rust), termasuk status gagal.

## Menjalankan

### stdio (editor)

Tambahkan ke config editor (sudah tersedia di `config/mcp_universal.json`, `config/cline_mcp_settings.json`, `config/claude_desktop_config.json`):

```json
{
  "mcpServers": {
    "aseps-octofs": {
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

Server MCP octofs kini binary Rust (`bin/rust-fs-mcp`, lihat `rust/fs-mcp/README.md`);
`servers/octofs/server.py` tetap tersedia sebagai fallback/rollback, dan
`servers/octofs/engine.py` tetap dipakai in-process oleh orchestrator/smolagents.

### background (Streamable HTTP)

`scripts/start-all.sh` menjalankan Octofs di port `8010`:
`http://127.0.0.1:8010/mcp`.

## Integrasi Orkestrator (Lapisan 1 & 3)

- **Lapisan 1 — MAF Orchestrator** (`servers/orchestrator/main.py`): endpoint Octofs
  (`http://127.0.0.1:8010/mcp`) terdaftar di `MCP_SERVER_ENDPOINTS` dan otomatis diikat
  oleh `build_mcp_tools()` sebagai tool `octofs`. Instruksi orchestrator mengarahkan
  operasi file/git ke server ini.
- **Lapisan 3 — smolagents fullstack workflow** (`servers/orchestrator/workflows/fullstack_agents.py`):
  agen Architect, Backend, Frontend, dan QA memakai wrapper `@tool` `octofs_tree`,
  `octofs_read`, `octofs_write`, `octofs_edit`, `octofs_patch`, `octofs_search`,
  `octofs_find`, dan `octofs_git`. Wrapper memanggil `servers.octofs.engine` langsung
  (sandbox `ALLOWED_DIRECTORIES` + audit yang sama) sehingga runtime tidak lagi menulis
  file dengan `open()` mentah. `core_filesystem_write` dipertahankan sebagai alias
  teraudit ke `octofs_write`.
- **Root workspace**: `FULLSTACK_WORKSPACE_ROOT` (env) → `ALLOWED_DIRECTORIES[0]` → cwd.
  Default `ALLOWED_DIRECTORIES[0]` selaras dengan volume yang di-mount ke
  `PersistentDockerSandbox` (`/workspace`).

- **Root workspace**: `FULLSTACK_WORKSPACE_ROOT` (env) → `ALLOWED_DIRECTORIES[0]` → cwd.
  Default `ALLOWED_DIRECTORIES[0]` selaras dengan volume yang di-mount ke
  `PersistentDockerSandbox` (`/workspace`).

## Integrasi Hindsight (Lapisan 4)

Setiap `octofs_edit` dan `octofs_patch` (baik sukses maupun gagal) menyimpan
`HindsightExperience` ke `data/hindsight.db` lewat `servers/octofs/hindsight.py`:

- **Sukses** → experience disimpan (`outcome: success: replacements=..., lines_before=...`).
- **Gagal** → experience disimpan **dan** otomatis `reflect_and_learn()` membuat
  `HindsightLearning` berisi lesson + advice yang bisa di-retrieve dengan
  `hindsight_search_advice` (mis. error `old_text not found` → saran memakai `octofs_read`
  dulu; `Context mismatch` → baca ulang file lalu buat patch baru; error sandbox →
  periksa `ALLOWED_DIRECTORIES`).
- Respons tool menyertakan key `hindsight`: `{"status": "retained", "experience_id": "..."}`
  dan `learning_id`/`reflection` untuk kegagalan.
- **Best-effort & terbatas waktu**: `OCTOFS_HINDSIGHT_TIMEOUT_SECONDS` (default 5 dtk),
  bisa dimatikan dengan `OCTOFS_HINDSIGHT_ENABLED=false`. Kegagalan Hindsight/Ollama tidak
  pernah menggagalkan operasi file.
- Berlaku juga untuk wrapper smolagents di orchestrator (sinkron, via bridge thread).

## Skill Agent

Panduan pemakaian tersedia sebagai Hugging Face Agent Skill:

- `skills/octofs_coding_agent/SKILL.md` — alur kerja, aturan keselamatan, contoh urutan panggilan.
- `skills/registry/octofs_coding_agent.yaml` — entri registry agar bisa dimuat ke procedural memory
  lewat `skill_load_registry` dan ditemukan via `skill_recall`.

## Test

```bash
.venv/bin/python -m pytest tests/servers/octofs -q
```

Test mencakup tree/ignore, read range & limit, write atomik, edit ambigu/`replace_all`, patch (hunk, pure insertion, context mismatch), search/find, git read-only, dan pembungkusan error di layer server.
