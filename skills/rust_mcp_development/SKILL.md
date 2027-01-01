---
name: rust_mcp_development
description: Panduan dan pola terbaik untuk pengembangan MCP menggunakan Rust — RMCP, SafePath, audit, dan kontrak CLI vs MCP.
triggers:
  - rust mcp
  - rmcp
  - safe path
  - audit log
  - cli-anything
  - mcp facade
tools_required:
  - cargo
  - clippy
  - grep
  - hindsight_search_advice
examples:
  - hindsight_search_advice "rust edit pattern"
  - cargo build --release --locked
  - cli-anything list --json --group fs
---

# Keterampilan: Rust MCP Development

Keterampilan ini dipakai saat agen perlu **mengembangkan, memodifikasi, atau men-debug tool MCP yang ditulis dalam Rust** — khususnya `cli-anything`, `rust-fs-mcp`, dan `mcp-core-rs`. Skill ini menyediakan pola terbaik untuk bekerja dengan protokol RMCP, sandbox `SafePath`, audit JSONL, dan kontrak parity CLI/MCP.

## Kapan Memakai

- Agent perlu menulis atau memodifikasi tool MCP Rust.
- Debugging error `cli-anything` / `mcp-core-rs` / `rust-fs-mcp`.
- Menyiapkan environment baru untuk server Rust baru.
- Mencari pola edit/patch kegagalan di Hindsight.
- Validasi kontrak `list --json` / `describe --json`.

## 1. Struktur Crate & Build

Setiap crate Rust MCP mengikuti struktur standar:

```text
rust/<crate_name>/
├── Cargo.toml
├── src/
│   ├── main.rs
│   ├── lib.rs
│   ├── toolsets/     (opsional: kumpulan tool)
│   ├── engine/       (opsional: engine sandbox)
│   ├── audit.rs      (wajib: mirror rust/mcp-core/src/audit.rs)
│   ├── sandbox.rs    (wajib: SafePath analog)
│   └── tests/
```

### Cargo.toml Minimal

```toml
[package]
name = "<crate_name>"
version = "0.1.0"
edition = "2021"
license = "MIT"

[[bin]]
name = "<binary_name>"
path = "src/main.rs"

[dependencies]
clap = { version = "4", features = ["derive", "env"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
tokio = { version = "1", features = ["rt-multi-thread", "macros", "net", "time"] }
rmcp = { version = "3", features = ["server", "transport-io", "transport-streamable-http-server"] }
axum = "0.8"
schemars = "1"
regex = "1"
sha2 = "0.10"
chrono = "0.4"
dotenvy = "0.15"
anyhow = "1"
encoding_rs = "0.8"
glob = "0.3"

[profile.release]
strip = true
lto = true
```

## 2. RMCP Tool Router Pattern

Setiap tool di-expose melalui RMCP harus terdaftar di `#[tool_router]`. Contoh:

```rust
use rmcp::tool::Tool;

#[tool]
fn tree(args: TreeArgs) -> TreeResult { ... }

#[tool]
fn read(args: ReadArgs) -> ReadResult { ... }

#[tool]
fn write(args: WriteArgs) -> WriteResult { ... }
```

### Whitelist Command (di `mcp-core-rs`)

```rust
const ALLOWED: &[&str] = &["fs", "memory", "hindsight", "knowledge", "skill", "sys", "net", "doc", "bridge"];
```

### Facade MCP 1-Tool

```rust
async fn cli_anything(params: CliAnythingParams) -> Result<CallToolResult, ErrorData> {
    // Validasi namespace
    // Cek CLI_ANYTHING_FACADE_ALLOW_BRIDGE untuk bridge
    // Panggil cli-anything binary lewat subprocess atau in-process
}
```

## 3. Sandbox `SafePath` Analog (Rust)

Mirip `shared/security.py::SafePath`, Rust harus validasi path sebelum operasi:

```rust
use std::path::Path;

fn is_path_allowed(path: &Path, allowed: &[Path]) -> bool {
    // Tolak `..` component
    // Cek resolved path di dalam allowed directories
    // Canonicalize & compare components
}
```

### Referensi: `rust/mcp-core/src/sandbox.rs`

```rust
// Pattern untuk validasi path di Rust
pub fn safe_path(path: &str, allowed_dirs: &[String]) -> Result<Path, String> {
    let p = Path::new(path).canonicalize().map_err(|e| e.to_string())?;
    let allowed: Vec<Path> = allowed_dirs.iter().map(Path::new).map(|d| d.canonicalize().unwrap_or_else(|_| d.to_path_buf())).collect();
    Ok(p)
}
```

## 4. Audit JSONL (Mirip `shared/security.py::audit_log`)

Setiap mutasi file wajib diaudit ke `<MCP_ROOT>/logs/audit.log`:

```rust
use rust_mcp::audit;

audit_log(
    action: "octofs_write",
    resource: &path,
    result: &result_status,
    metadata: Some(json!({
        "agent": agent_name,
        "force": force,
        "read_only": read_only
    })),
)
```

### Referensi: `rust/mcp-core/src/audit.rs`

```rust
// JSONL format: action, resource, result, metadata, exit_code
// Mirip shared/security.py agar lintas Python-Rust konsisten
```

## 5. Kontrak CLI vs MCP Parity

Setiap perubahan di Rust harus divalidasi terhadap kontrak Python:

| Aspek | Python (`octofs_*`) | Rust (`cli-anything` / `mcp-core-rs`) |
|-------|---------------------|---------------------------------------|
| Output JSON | `{"status":"ok",...}` | `{"status":"ok",...}` |
| Exit code | 0 = success, 1 = error, 2 = usage | 0 = success, 1 = error, 2 = usage |
| Argumen | `--content @-`, `--old-text`, `--new-text`, `--patch` | `--content @-`, `--old-text ... --new-text`, `--patch ...` |
| Read-only flag | `CLI_ANYTHING_READ_ONLY` | `read_only: bool` argumen + env |
| Policy | `config/cli_anything_policy.json` | `--policy` / `CLI_ANYTHING_POLICY` |
| Discovery | `cli-anything list --json` | `registry::COMMANDS` + `list --json` |

### Kontrak Test (Run)

```sh
# Dari repo root
make contract-cli
# atau
python3 tests/contract_cli_anything.py
```

## 6. Hindsight Integration (Lapisan 4)

Setiap edit/patch gagal → disimpan sebagai `HindsightExperience` → di-reflect jadi `HindsightLearning` (advice).

### Pola Catatan Kegagalan

| Error Pesan | Advice Disarankan |
|-------------|-------------------|
| `old_text not found` | `octofs_edit` harus diikuti `octofs_read` terlebih dahulu |
| `matched N times` | Tambahkan konteks unik (beberapa baris) alih-alih `replace_all=true` |
| `Context mismatch` | Baca ulang file (sudah berubah) lalu buat patch baru; jangan paksa `replace_all` |
| `path outside allowed dirs` | Periksa `ALLOWED_DIRECTORIES` dan gunakan path relatif + `root` |
| `file too large` | Persempit `start_line`/`end_line` atau kurangi `max_chars` |

### Retrieve Advice

```sh
# Dari MCP root
cli-anything hindsight advice --task "rust edit pattern" --limit 3 --json
# atau Python
hindsight_search_advice(current_task="rust edit pattern")
```

## 7. Tools & Workflow

### Build & Test

```sh
# Dari rust/<crate_name>/
cargo build --release --locked
cargo test --locked
cargo clippy -- -D warnings
cargo fmt --check
```

### Contract Test

```sh
make contract-cli
# atau
python3 tests/contract_cli_anything.py
```

### Discovery

```sh
cli-anything list --json                    # semua command
cli-anything list --group fs --json        # filter fs
cli-anything describe "fs tree" --json     # schema argumen/output
cli-anything describe fs.tree --json        # alias titik
```

### Debug

```sh
cli-anything doctor --json   # cek kesehatan semua backend
```

## 8. Contoh Urutan Panggilan (Agent Workflow)

```text
# 1. Cek kesehatan backend
cli-anything doctor --json

# 2. Daftar command yang tersedia
cli-anything list --group fs --json

# 3. Baca schema argumen
cli-anything describe "fs edit" --json

# 4. Baca file terlebih dahulu (wajib sebelum edit)
cli-anything fs read --arguments '{"path":"src/main.rs","root":"/home/aseps/MCP"}' --json

# 5. Lakukan edit (akan diaudit + di-retention ke Hindsight)
cli-anything fs edit --arguments '{"path":"src/main.rs","old_text":"DEBUG = True","new_text":"DEBUG = False","root":"/home/aseps/MCP"}' --json

# 5b. Jika edit gagal, cari advice dari Hindsight
hindsight_search_advice(current_task="rust edit src/main.rs")

# 6. Verifikasi perubahan
cli-anything fs read --arguments '{"path":"src/main.rs","root":"/home/aseps/MCP"}' --json

# 7. Cek git diff (read-only)
cli-anything fs git --arguments '{"root":"/home/aseps/MCP","subcommand":"diff"}' --json
```

## Post-Condition

- Setiap mutasi file teraudit ke `<MCP_ROOT>/logs/audit.log` dengan action `octofs_*` / `cli_anything_*`
- Setiap kegagalan edit/patch diakumulasi di Hindsight → advice retrievable via `hindsight_search_advice`
- Kontrak output identik antara Python (`octofs_*`) dan Rust (`cli-anything` / `mcp-core-rs`)
- Policy per-agent dievaluasi sebelum eksekusi; `--force` wajib untuk mutasi yang `require_force`
- Sandbox path `SafePath` menolak `..`, canonicalize, containment per komponen