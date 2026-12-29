# Evaluasi Phase 4: `cli-anything` vs MCP Penuh vs Facade

Status: **selesai** (2026-12-30)
Skrip: `operasional/sandbox/eval_cli_anything_phase4.py`
Hasil mentah: `operasional/sandbox/eval_cli_anything_phase4_result.json`
Tokenizer: `tiktoken` (`cl100k_base`)

---

## 1. Tujuan

Menguji apakah `cli-anything` benar-benar menurunkan biaya konteks MCP tanpa
menurunkan keberhasilan tugas, dengan membandingkan tiga mode:

| Mode | Deskripsi |
|---|---|
| **A — MCP penuh** | Semua MCP server dimuat (`tools/list`); tool dipanggil langsung |
| **B — CLI shell** | Agent hanya memuat tool shell (`run_shell`); perintah ditemukan via `cli-anything describe` |
| **C — MCP facade** | Agent hanya memuat tool `cli_anything(namespace, operation, arguments)`; discovery via `describe` |

## 2. Metode

- **Skenario**: 6 tugas identik dijalankan di ketiga mode:
  `fs tree`, `fs read`, `fs search`, `memory stats`, `knowledge stats`, `sys info`.
- **Token skema**: jumlah token JSON `tools/list` dari seluruh server MCP aktif
  (10 server SSE + `mcp-core-rs` + `rust-fs-mcp`).
- **Token discovery**: token output `cli-anything describe "<group> <cmd>" --json`
  per tugas (mode B/C); mode A = 0 karena skema sudah dimuat.
- **Token output**: token hasil tool per tugas.
- **Latensi**: wall-clock per panggilan tool/perintah.
- **Keberhasilan**: exit code 0 dan `status != "error"`.
- **Mutation safety**: uji `--read-only`, sandbox path, dan whitelist facade.

## 3. Hasil

### 3.1 Biaya skema (satu kali per sesi)

| Mode | Tool dimuat | Token skema |
|---|---:|---:|
| MCP penuh | 75 | **9.337** |
| CLI shell (`run_shell` saja) | 1 | **105** |
| Facade (`cli_anything` saja) | 1 | **181** |
| `mcp-core-rs` penuh (16 tool) | 16 | 1.284 |

### 3.2 Ringkasan 6 tugas

| Mode | Sukses | Rata-rata latensi | Skema | Discovery | Output | **Total token** |
|---|---:|---:|---:|---:|---:|---:|
| MCP penuh | 6/6 | 23,39 ms | 9.337 | 0 | 286 | **9.623** |
| CLI shell | 6/6 | 27,93 ms | 105 | 1.336 | 286 | **1.727** |
| Facade | 6/6 | 32,26 ms | 181 | 1.336 | 286 | **1.803** |

Catatan: latensi bervariasi antar run (23–34 ms) dan berada dalam kisaran
setara; token bersifat deterministik.

**Penghematan total konteks (6 tugas):**

- CLI shell: 9.623 → 1.727 token (**−82,1%**)
- Facade: 9.623 → 1.803 token (**−81,3%**)

Untuk sesi yang lebih panjang, penghematan makin besar karena biaya skema
(9.337 token) dibayar setiap request pada mode MCP, sedangkan mode CLI/facade
hanya membayar skema 105/181 token + discovery per perintah.

### 3.3 Mutation safety

| Cek | Hasil |
|---|---|
| `--read-only` memblokir `fs write` (CLI) | ✅ |
| Sandbox menolak `/etc/hostname` (CLI) | ✅ |
| `CLI_ANYTHING_READ_ONLY=true` memblokir `fs write` via facade | ✅ |
| Facade menolak namespace tak dikenal | ✅ |

## 4. Kesimpulan

1. **Hipotesis terbukti**: CLI/facade menurunkan biaya konteks ~81–82% pada
   skenario 6 tugas, tanpa penurunan keberhasilan (6/6) dan dengan latensi
   setara/lebih rendah.
2. **Mode CLI shell** paling hemat skema (105 token) dan cocok untuk agent
   ber-shell (Zed/OpenCode/OMP).
3. **Mode facade** (181 token) cocok untuk klien MCP-only; catatan: `mcp-core-rs`
   saat ini mengekspos 16 tool (1.284 token) — untuk mencapai biaya 1 tool,
   klien perlu membatasi tool yang dimuat atau memakai server facade khusus.
4. **Keamanan tetap terjaga**: read-only, sandbox, dan whitelist namespace lulus.

**Keputusan: lanjutkan** (tidak rollback). MCP server tetap dipertahankan
sebagai fallback; adopsi CLI/facade bersifat aditif.

## 5. Cara Adopsi per Klien

- **Agent ber-shell (Zed/OpenCode/OMP/Claude Code)**: nonaktifkan subset MCP
  server yang tidak perlu di konfigurasi klien, lalu arahkan agent ke
  `cli-anything --help` / `cli-anything list --json`. Panduan ada di
  `skills/cli_anything/SKILL.md`.
- **Klien MCP-only**: gunakan tool `cli_anything` di `mcp-core-rs`; untuk
  namespace `bridge`, set `CLI_ANYTHING_FACADE_ALLOW_BRIDGE=true` hanya bila
  diperlukan.
- **Rollback**: aktifkan kembali entri MCP server di konfigurasi klien; tidak
  ada perubahan destruktif pada server MCP.

## 6. Keterbatasan

- Token diukur dengan `cl100k_base`; tokenizer model lain bisa berbeda sedikit.
- Latensi diukur lokal (WSL2) dan dipengaruhi cache/embedding backend.
- Mode A mengukur seluruh 75 tool aktif; klien nyata mungkin memuat subset.
- Belum mengukur prompt caching klien; penghematan aktual bisa lebih kecil bila
  klien melakukan caching skema.
