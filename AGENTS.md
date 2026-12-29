# AGENTS.md — Panduan Agent Proyek MCP Aseps

## Aturan Dasar

- Baca `ARCHITECTURE.md` sebelum merancang solusi yang menyentuh arsitektur 5-lapis.
- Jangan relokasi `/servers/` dan `/shared/`; artefak uji/log ke `operasional/sandbox/`,
  `input/`, atau `output/`.
- Untuk tugas server, restrukturisasi, atau bug: panggil `hindsight_search_advice`
  lebih dulu.
- Sebelum menulis kode smolagents custom, baca `skills/*/SKILL.md` yang relevan.

## Hemat Konteks: Gunakan `cli-anything`

Jangan memuat puluhan skema tool MCP bila operasi bisa dilakukan lewat CLI gateway.
Agent cukup memakai satu tool shell (atau satu facade `cli_anything` di `mcp-core-rs`).

```sh
cli-anything --help
cli-anything list --json                  # semua command + argumen + tipe + default + permission
cli-anything list --group fs --json       # filter grup
cli-anything describe "fs tree" --json    # schema argumen, output fields, exit codes, contoh
cli-anything doctor --json                # cek konektivitas 9 backend
```

Grup: `fs`, `memory`, `hindsight`, `knowledge`, `skill`, `sys`, `net`, `bridge`, `doc`.

- Output default JSON satu baris; exit `0` sukses, `1` tool error, `2` usage error.
- Payload besar: `--content @-`, `--patch @-`, `--updates @-`, `--body @-` (stdin)
  atau `@path` (file).
- `--read-only` / `CLI_ANYTHING_READ_ONLY` menolak semua mutasi; path `fs` disandbox
  `ALLOWED_DIRECTORIES`.
- Mutasi diaudit ke `<MCP_ROOT>/logs/audit.log`.

## Policy Permission per Agent

Policy: `config/cli_anything_policy.json` (override `--policy` / `CLI_ANYTHING_POLICY`).
Agent: `--agent <name>` / `CLI_ANYTHING_AGENT` (default: `default`).

| Agent | Perilaku |
|---|---|
| `default` | allow semua, tanpa `--force` |
| `readonly-agent` | read-only; hanya command baca; `bridge *` ditolak |
| `safe-agent` | `bridge *` ditolak; mutasi butuh `--force` |

Operasi sensitif di `safe-agent` (mis. `fs write`, `memory forget`, `skill delete`)
wajib `--force`. Field sensitif di metadata audit (`password`, `token`, `secret`,
`api_key`, `content`, `body`) diredaksi menjadi `<redacted>`.

## Facade MCP 1-tool

Di `mcp-core-rs`: `cli_anything(namespace, operation, arguments, agent?, force?)`.
Argumen terstruktur, whitelist namespace, tanpa shell interpolation. `bridge` hanya
aktif bila `CLI_ANYTHING_FACADE_ALLOW_BRIDGE=true`. Untuk klien MCP-only, jalankan
`mcp-core-rs --facade-only` (atau `--enabled-tools cli_anything`) agar hanya 1 tool
yang dimuat.

## Referensi

- `skills/cli_anything/SKILL.md` — panduan lengkap pemakaian CLI.
- `docs/prd_cli_anything.md` — PRD & status implementasi.
- `docs/eval_cli_anything_phase4.md` — evaluasi token MCP vs CLI vs facade.
