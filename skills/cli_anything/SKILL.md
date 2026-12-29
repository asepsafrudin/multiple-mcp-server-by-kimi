---
name: cli_anything
description: Gunakan CLI `cli-anything` sebagai gateway tunggal ke tool MCP proyek (fs, memory, hindsight, knowledge, skill, sys, net, bridge, doc) untuk menghemat konteks — satu tool shell menggantikan puluhan skema MCP.
triggers:
  - cli-anything
  - cli gateway
  - hemat token
  - mcp context
tools_required:
  - shell
examples:
  - cli-anything list --json
  - cli-anything describe "fs tree" --json
  - cli-anything fs search "TODO" src --glob "*.rs"
---

# Keterampilan: cli-anything (CLI Gateway)

Keterampilan ini dipakai saat agen perlu **mengakses tool MCP proyek tanpa memuat
semua skema MCP ke konteks**. Cukup satu tool shell; perintah lain ditemukan
on-demand lewat `--help` atau discovery JSON.

## Kapan Memakai

- Perlu operasi filesystem (`fs`), memori (`memory`/`hindsight`), pengetahuan
  (`knowledge`), skill (`skill`), sistem (`sys`), jaringan (`net`), bridge
  (`bridge`), atau dokumen (`doc`).
- Ingin menghemat token: jangan memanggil tool MCP satu per satu bila operasi
  bisa dilakukan lewat `cli-anything`.
- Klien MCP hanya bisa memuat sedikit tool: gunakan facade `cli_anything`
  (namespace, operation, arguments) di `mcp-core-rs`.

## Discovery (wajib sebelum menebak argumen)

```sh
cli-anything list --json                 # semua command + argumen + tipe + default + permission
cli-anything list --group fs --json      # filter grup
cli-anything describe "fs tree" --json   # schema argumen, output fields, exit codes, contoh
cli-anything describe memory.store --json
```

Setiap command punya `schema_version`, `mutating`, `permission` (`read`/`write`),
`output.success_fields`, dan `examples`.

## Grup Perintah

| Grup | Backend | Contoh |
|---|---|---|
| `fs` | in-process `rust-fs-mcp` | `cli-anything fs tree . --max-depth 2` |
| `memory` | HTTP `:8001` | `cli-anything memory recall ns "query" --limit 5` |
| `hindsight` | HTTP `:8001` | `cli-anything hindsight advice --task "..."` |
| `knowledge` | HTTP `:8002` | `cli-anything knowledge search "query" --limit 5` |
| `skill` | HTTP `:8003` | `cli-anything skill recall "code review"` |
| `sys` | in-process `mcp-core-rs` | `cli-anything sys info` |
| `net` | in-process `mcp-core-rs` | `cli-anything net check https://example.com` |
| `bridge` | HTTP `:8004/:8005/:8008` | `cli-anything bridge mikrotik identity` |
| `doc` | HTTP `:8009` | `cli-anything doc extract file.pdf --end-page 2` |
| `doctor` | semua backend | `cli-anything doctor --json` |

## Kontrak Output

- Sukses: JSON satu baris, exit code `0`.
- Tool error: `{"status":"error","error":"..."}`, exit code `1`.
- Usage error: pesan clap di stderr, exit code `2`.
- `--format text` untuk ringkasan manusiawi; `--json` memaksa JSON.
- Payload besar: `--content @-`, `--patch @-`, `--updates @-`, `--body @-`
  (stdin/heredoc) atau `@path` (file).

## Keamanan

- `--read-only` / `CLI_ANYTHING_READ_ONLY` menolak semua mutasi (fs dan stateful).
- Path fs disandbox `ALLOWED_DIRECTORIES`; traversal ditolak.
- Mutasi diaudit ke `<MCP_ROOT>/logs/audit.log`.
- `bridge` sensitif: di facade MCP hanya aktif bila
  `CLI_ANYTHING_FACADE_ALLOW_BRIDGE=true`.

## Policy Permission per Agent

Policy: `config/cli_anything_policy.json` (override `--policy` / `CLI_ANYTHING_POLICY`).
Agent: `--agent <name>` / `CLI_ANYTHING_AGENT`.

| Agent | Perilaku |
|---|---|
| `default` | allow semua, tanpa `--force` |
| `readonly-agent` | read-only; hanya command baca; `bridge *` ditolak |
| `safe-agent` | `bridge *` ditolak; mutasi butuh `--force` |

Contoh:

```sh
cli-anything --agent readonly-agent fs tree . --json
cli-anything --agent safe-agent --force fs write notes.txt --content @- < notes.txt
cli-anything --agent safe-agent bridge mikrotik identity   # ditolak policy
```

Field sensitif di metadata audit (`password`, `token`, `secret`, `api_key`,
`content`, `body`) diredaksi menjadi `<redacted>`.

## Facade MCP 1-tool

Di `mcp-core-rs`, tool `cli_anything(namespace, operation, arguments)` memanggil
CLI dengan argumen terstruktur (tanpa shell interpolation):

```json
{
  "namespace": "fs",
  "operation": "tree",
  "arguments": {"path": ".", "max_depth": 2},
  "agent": "readonly-agent",
  "force": false
}
```

Gunakan `cli-anything describe <namespace> <operation> --json` untuk mengetahui
nama argumen yang valid.

## Alur Kerja Standar

1. Jika ragu backend hidup: `cli-anything doctor --json`.
2. Temukan command: `cli-anything list --group <grup> --json`.
3. Baca schema: `cli-anything describe "<grup> <cmd>" --json`.
4. Jalankan dengan `--json`; periksa `status` dan exit code.
5. Untuk mutasi, pastikan tidak sedang `--read-only` dan path berada di sandbox.

## Post-Condition

- Perintah dijalankan dengan argumen sesuai schema `describe`.
- Output JSON diparse; error `status:"error"` dilaporkan apa adanya ke user.
- Tidak ada mutasi di luar izin/sandbox.
