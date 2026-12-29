# mcp-core-rs

Rust drop-in replacement untuk `servers/core` (15 tool) + facade `cli_anything` (1 tool) menggunakan [RMCP](https://github.com/modelcontextprotocol/rust-sdk).

## Build

Prasyarat: toolchain Rust (https://rustup.rs). Dari folder ini:

```sh
cargo build --release
# binary di target/release/mcp-core-rs
```

Salin ke `bin/` (target deployment):

```sh
cp target/release/mcp-core-rs ../../bin/mcp-core-rs
```

## Jalankan

Transport stdio (default; untuk editor/klien MCP):

```sh
./target/release/mcp-core-rs
```

Transport Streamable HTTP (untuk daemon/background, menggantikan SSE legacy):

```sh
./target/release/mcp-core-rs --transport http --host 127.0.0.1 --port 8000
# endpoint: http://127.0.0.1:8000/mcp
```

Mode facade-only (hanya memuat 1 tool `cli_anything`, hemat konteks):

```sh
./target/release/mcp-core-rs --facade-only
./target/release/mcp-core-rs --enabled-tools cli_anything,get_system_info
```

Konfigurasi klien (`mcp_config.json`):

```json
{
  "mcpServers": {
    "aseps-core": {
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

## Tool yang diimplementasikan

`read_file`, `write_file`, `list_directory`, `search_files`, `delete_file`,
`move_file`, `run_shell`, `get_system_info`, `get_env_variable`, `fetch_url`,
`check_url_status`, `validate_input`, `sanitize_string`, `audit_log`,
`hash_string`, dan facade `cli_anything(namespace, operation, arguments)`.

Facade memanggil binary `cli-anything` (env `CLI_ANYTHING_BIN`, default
`/home/aseps/MCP/bin/cli-anything`) lewat subcommand internal `call` dengan
argumen terstruktur — tanpa shell interpolation. Namespace yang diizinkan:
`fs`, `memory`, `hindsight`, `knowledge`, `skill`, `sys`, `net`, `doc`, dan
`bridge` (butuh `CLI_ANYTHING_FACADE_ALLOW_BRIDGE=true`).

## Batasan pilot (perbedaan yang disengaja dari `servers/core`)

- `read_file`/`write_file` mendukung UTF-8, latin-1/cp1252, dan UTF-16LE/BE
  (subset codec Python); codec lain mengembalikan error yang jelas.
- `get_system_info` bersifat Linux/WSL2 (`/proc`) dan `python_version` di-set `null`.
- Transport: stdio dan Streamable HTTP didukung; SSE legacy tidak didukung RMCP
  (digantikan Streamable HTTP).
- `env_extras` pada `run_shell` diterima sebagai objek JSON.

## Test

```sh
cargo test
cargo clippy -- -D warnings
cargo fmt --check
```

## Status

Terbangun, lolos `cargo test`/`clippy`/`fmt`, dan diverifikasi lewat smoke-test
stdio + Streamable HTTP. Paritas terhadap server Python diverifikasi lewat
contract test (kini diarsipkan bersama `archive/servers/core/`).
