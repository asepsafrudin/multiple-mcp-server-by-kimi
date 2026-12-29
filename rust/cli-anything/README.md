# cli-anything

CLI Gateway untuk tool MCP proyek — **Phase 1–3: `fs`, `memory`, `hindsight`, `knowledge`, `skill`, `sys`, `net`, `bridge`, `doc`, `doctor`**.

Tujuan: mengurangi beban konteks MCP. Agent cukup memuat satu tool shell dan
menemukan perintah lewat `--help`, alih-alih memuat 67 skema tool MCP di setiap
request. Lihat `docs/prd_cli_anything.md`.

## Build

```sh
cargo build --release
# binary: target/release/cli-anything
```

Crate ini memakai ulang engine `rust-fs-mcp` (`rust_fs_mcp`) dan `mcp-core-rs`
(`mcp_core_rs`) lewat library, jadi sandbox (`SafePath`), audit JSONL, dan
semantik error identik dengan tool MCP asalnya. Perintah stateful (`memory`,
`hindsight`, `knowledge`, `skill`) memanggil server Python lewat bridge HTTP
`POST /cli/call` (`shared/cli_bridge.py`).

## Perintah

```text
cli-anything [--read-only] [--format json|text] [--json] <COMMAND>

  fs <COMMAND>         Operasi filesystem (in-process)
  memory <COMMAND>     Memori jangka panjang (HTTP :8001)
  hindsight <COMMAND>  Memori pengalaman (HTTP :8001)
  knowledge <COMMAND>  Indeks pengetahuan (HTTP :8002)
  skill <COMMAND>      Registry keterampilan (HTTP :8003)
  sys <COMMAND>        Utilitas sistem (in-process)
  net <COMMAND>        Utilitas jaringan (in-process)
  bridge <COMMAND>     Bridge eksternal: mikrotik | telegram | gmail (HTTP)
  doc <COMMAND>        Dokumen PDF: extract | render (HTTP :8009)
  doctor               Cek konektivitas semua backend
  list                 Daftar command (machine-readable dengan --json)
  describe             Schema argumen/output/contoh sebuah command

fs:
  tree    [path] [--root] [--max-depth 3] [--include-hidden] [--max-entries 2000]
  read    <path> [--root] [--start-line 1] [--end-line] [--max-chars 50000]
  write   <path> --content @-|@file|literal [--root]
  edit    <path> --old-text ... --new-text ... [--root] [--replace-all]
  patch   <path> --patch @-|@file|literal [--root]
  search  <pattern> <path> [--root] [--glob '*'] [--case-sensitive]
          [--max-results 200] [--include-hidden]
  find    <pattern> <path> [--root] [--max-results 500] [--include-hidden]
  git     [--root .] [--subcommand status] [--ref] [--path] [--limit 20] [--staged]

memory:
  store <namespace> --content @-|literal [--category] [--importance] [--tags a,b] ...
  recall <namespace> <query> [--limit 5] [--category] [--project]
  search <namespace> [--tags a,b] [--category] [--since-days] [--limit 10]
  stats [--namespace]
  update <namespace> <id> --updates '{"field":value}'
  forget <namespace> <id>
  quantize <namespace> <id> [--level summary|compressed]
  evaluate <namespace> <id> --new-status pending|verified|rejected
  extract-store <namespace> --conversation @- [--category] [--project]

hindsight:
  advice --task '...' [--limit 3]
  store --task '...' --action '...' --outcome '...' [--success]
  reflect --experience-id <id> --lesson '...' --advice '...'

knowledge:
  index <project> [--root] [--max-files]
  reindex <project> [--root] [--max-files]
  search <query> [--project] [--limit 5]
  stats [--project]
  forget <project>

skill:
  register <name> --description '...' --prompt-template @- [--namespace] [--category]
           [--triggers a,b] [--tools-required a,b] [--examples a,b] [--skill-version 1]
  recall <query> [--namespace] [--limit 5]
  list [--namespace] [--category] [--limit 50]
  load <name> [--namespace]
  retrieve <name> [--namespace]
  load-registry [--registry-dir]
  update <name> --namespace <ns> --updates '{"field":value}'
  delete <name> [--namespace]

sys:
  info
  env <NAME>
  hash <text> [--algorithm sha256|sha512|md5]
  validate <value> --schema-type email|url|uuid|alphanumeric|safe_string [--max-length]
  sanitize <text> [--max-length]
  audit --action ... --resource ... --result ... [--metadata '{"k":"v"}']

net:
  check <url> [--timeout 10]
  fetch <url> [--extract-text true|false] [--timeout 30] [--max-chars 10000]

bridge:
  mikrotik identity|interfaces|ip-addresses|resource [--router default|router2] [--router-*]
  mikrotik ping <host> [--count 4] [--router-*]
  mikrotik rest <path> [--method GET] [--params JSON] [--json-body JSON] [--router-*]
  mikrotik ssh <command> [--timeout 20] [--router-*]
  mikrotik export [--router-*]
  telegram send <text> [--chat-id] | updates [--limit 10]
  gmail list [--max-results 10] [--query] | get <message_id> | send <to> --subject ... --body @-

doc:
  extract <file_path> [--start-page 0] [--end-page -1]
  render <file_path> <page_number> [--zoom 2]
```

## Discovery machine-readable

Agent tidak perlu mem-parse teks `--help`:

```sh
cli-anything list --json                 # semua command + argumen + tipe + default + permission
cli-anything list --group fs --json      # filter grup
cli-anything describe "fs tree" --json   # schema argumen, output fields, exit codes, contoh
cli-anything describe fs.tree --json     # alias titik/titik dua juga diterima
```

Setiap command punya `schema_version` (`"1"`), field `mutating` dan
`permission` (`read`/`write`), serta `output.success_fields` /
`output.error_fields`.

Payload besar (`--content`, `--patch`) mendukung `@-` (stdin/heredoc) dan
`@path` (file), menghindari masalah quoting.

## Kontrak output

- **Sukses**: JSON satu baris, bentuk field sama dengan tool MCP `octofs_*`
  (mis. `{"status":"ok","hunks_applied":1,...}`), exit code `0`.
- **Tool error**: `{"status":"error","error":"..."}`, exit code `1`.
- **Usage error**: pesan clap di stderr, exit code `2`.
- `--format text`: ringkasan manusiawi (tidak dijamin mesin-parseable).

## Keamanan

- Sandbox path `SafePath` (tolak `..`, canonicalize, containment per komponen).
- `--read-only` / `CLI_ANYTHING_READ_ONLY` menolak `write`/`edit`/`patch` dan
  mutasi stateful (`memory store/update/forget/quantize/evaluate/extract-store`,
  `hindsight store/reflect`, `knowledge index/reindex/forget`,
  `skill register/update/delete/load-registry`).
- Mutasi fs diaudit ke `<MCP_ROOT>/logs/audit.log` dengan action
  `octofs_write`/`octofs_edit`/`octofs_patch` (paritas MCP); mutasi stateful
  diaudit dengan action `cli_<group>_<command>`.
- Tanpa interpolasi shell; `git` hanya subcommand read-only tervalidasi.

## Policy Permission per Agent

Policy JSON: `--policy <path>` > `CLI_ANYTHING_POLICY` >
`<MCP_ROOT>/config/cli_anything_policy.json` (jika ada). Agent: `--agent <name>` >
`CLI_ANYTHING_AGENT` > `default_agent` > `default`.

Field per agent: `read_only`, `allow`, `deny`, `allowed_directories`,
`require_force`, `redact_audit_fields`. Pattern dicocokkan ke `"<group> <command>"`
dengan wildcard `*` (mis. `fs *`, `bridge *`, `fs write`).

Agent bawaan di `config/cli_anything_policy.json`:

| Agent | Perilaku |
|---|---|
| `default` | allow semua, tanpa `--force` |
| `readonly-agent` | read-only; hanya command baca; `bridge *` ditolak |
| `safe-agent` | `bridge *` ditolak; mutasi butuh `--force` |

`--force` mengonfirmasi operasi yang masuk `require_force`. Field sensitif di
metadata audit (`password`, `token`, `secret`, `api_key`, `content`, `body`)
diredaksi menjadi `<redacted>`.

## Konfigurasi

Prioritas: flag CLI > env > `.env` root + `env/.env` > default (sama dengan
`rust-fs-mcp`).

| Variabel | Default | Fungsi |
|---|---|---|
| `MCP_ROOT` | `/home/aseps/MCP` | root sandbox & audit |
| `ALLOWED_DIRECTORIES` | JSON list | sandbox path |
| `CLI_ANYTHING_READ_ONLY` | `false` | tolak mutasi |
| `CLI_ANYTHING_FORMAT` | `json` | format output |
| `CLI_ANYTHING_MEMORY_URL` | `http://127.0.0.1:8001` | backend memory/hindsight |
| `CLI_ANYTHING_KNOWLEDGE_URL` | `http://127.0.0.1:8002` | backend knowledge |
| `CLI_ANYTHING_SKILLS_URL` | `http://127.0.0.1:8003` | backend skills |
| `CLI_ANYTHING_CORE_URL` | `http://127.0.0.1:8000` | cek TCP doctor |
| `CLI_ANYTHING_OCTOFS_URL` | `http://127.0.0.1:8010` | cek TCP doctor |
| `CLI_ANYTHING_GMAIL_URL` | `http://127.0.0.1:8004` | backend gmail |
| `CLI_ANYTHING_TELEGRAM_URL` | `http://127.0.0.1:8005` | backend telegram |
| `CLI_ANYTHING_MIKROTIK_URL` | `http://127.0.0.1:8008` | backend mikrotik |
| `CLI_ANYTHING_DOCUMENT_URL` | `http://127.0.0.1:8009` | backend document |
| `CLI_ANYTHING_HTTP_TIMEOUT_SECONDS` | `10` | timeout panggilan backend |
| `CLI_ANYTHING_BIN` | `/home/aseps/MCP/bin/cli-anything` | binary untuk facade MCP |
| `CLI_ANYTHING_FACADE_ALLOW_BRIDGE` | `false` | izinkan namespace `bridge` di facade |
| `CLI_ANYTHING_AGENT` | `default` | nama agent untuk policy |
| `CLI_ANYTHING_POLICY` | `<MCP_ROOT>/config/cli_anything_policy.json` | path policy JSON |

## Test

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

Contract test CLI vs MCP (35 operasi fs + core/policy/discovery):

```sh
make contract-cli
# atau: .venv/bin/python tests/contract_cli_anything.py
```

Makefile: `make build-cli-anything` / `make install-cli-anything`.

## Facade MCP 1-tool

`mcp-core-rs` mengekspos tool `cli_anything(namespace, operation, arguments)`
yang memanggil binary ini lewat subcommand internal `call` (argumen terstruktur,
tanpa shell interpolation). Whitelist namespace: `fs`, `memory`, `hindsight`,
`knowledge`, `skill`, `sys`, `net`, `doc`, `bridge` (bridge butuh
`CLI_ANYTHING_FACADE_ALLOW_BRIDGE=true`).

```sh
cli-anything call fs tree --arguments '{"path":".","max_depth":2}' --json
```

## Status

Phase 1–3 selesai: `fs` (in-process `rust-fs-mcp`), `sys`/`net` (in-process
`mcp-core-rs`), `memory`/`hindsight`/`knowledge`/`skill`/`bridge`/`doc` (HTTP
bridge ke server Python), `doctor`, discovery machine-readable (`list --json`,
`describe <command> --json`, 56 command), dan facade MCP 1-tool. Belum termasuk:
policy permission per agent dan evaluasi token end-to-end.
