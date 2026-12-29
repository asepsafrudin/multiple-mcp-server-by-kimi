# Tambahan & Revisi PRD: CLI-Anything (2026-12-30)

## 13. Penegasan Tujuan & Perbandingan dengan HKUDS/CLI-Anything

CLI ini adalah **Rust CLI Gateway for MCP**, bukan pengganti langsung CLI-Anything HKUDS.

| Aspek | CLI-Anything HKUDS | CLI-Anything MCP (PRD ini) |
|---|---|---|
| Tujuan | Mengendalikan berbagai aplikasi eksternal via agent | Mengurangi beban konteks MCP, gateway ke tool MCP |
| Bahasa | Dominan Python | Rust (fs/sys/net) + backend Python (stateful) |
| Arsitektur | Generator & CLI harness | Satu CLI terpadu, hybrid in-process + HTTP |
| Target | Beragam software eksternal | Ekosistem MCP lokal |
| Discovery | CLI + dokumentasi skill | --help bertingkat + machine-readable |
| Eksekusi | Bergantung aplikasi target | Rust in-process + HTTP |
| Output | Agent-friendly | JSON kontrak konsisten |
| Keamanan | Bergantung harness | Sandbox, audit, read-only, permission |
| Pengujian | Beragam per integrasi | Contract test, KPI eksplisit |
| Kematangan | Sudah komunitas | Masih PRD, siap PoC |

## 14. Keamanan & Permission

- **Permission per command:**
  - Setiap subcommand bisa diatur policy (YAML/JSON) untuk whitelist/blacklist agent tertentu.
  - Permission dievaluasi sebelum eksekusi, error jika tidak diizinkan.
- **Mode read-only default:**
  - Semua operasi mutasi (`write`, `edit`, `patch`, `delete`, dsb) hanya aktif jika flag `--write`/`--force`/`--allow-mutate` diberikan.
  - Agent harus eksplisit mengaktifkan mode tulis.
- **Konfirmasi eksplisit:**
  - Operasi sensitif (hapus, patch, bridge eksternal) butuh flag `--force`.
- **Pembatasan direktori:**
  - Sandbox path tetap, bisa diperluas dengan policy per agent.
- **Redaksi log:**
  - Field sensitif (token, password, konten email) di-audit dengan redaksi otomatis.
- **Proteksi bridge eksternal:**
  - Gmail, Telegram, MikroTik, dsb. hanya bisa diakses jika policy mengizinkan.

## 15. Machine-Readable Discovery

- **`cli-anything list --json`**: mengembalikan daftar command, argumen, tipe, default, permission.
- **`cli-anything describe <command> --json`**: schema argumen & output, versi schema, permission.
- **Versi schema**: setiap command punya versi schema untuk backward compatibility.
- **Agent discovery**: AGENTS.md, skill, dan endpoint discovery machine-readable.

## 16. Evaluasi Kualitas Agent

- **Task success rate**: Berapa % task yang berhasil diselesaikan agent.
- **Tool selection accuracy**: Ketepatan agent memilih command yang benar.
- **End-to-end latency**: Waktu dari instruksi ke hasil.
- **Total token consumption**: Penghematan token nyata.
- **Mutation safety**: Tidak ada perubahan di luar izin.

### Rencana eksperimen baseline:
- Jalankan 3 mode:
  1. MCP penuh (semua tool aktif)
  2. CLI shell (MCP dinonaktifkan di agent)
  3. MCP facade 1-tool (terstruktur, bukan string mentah)
- Catat token, latency, keberhasilan, dan keamanan di `operasional/sandbox/`.

## 17. Desain Facade MCP 1-tool (Revisi)

- **Parameter terstruktur:**
  - `namespace` (misal: `fs`, `memory`)
  - `operation` (misal: `read`, `write`)
  - `arguments` (JSON map)
- **Validasi whitelist:**
  - Hanya perintah yang diizinkan di registry yang bisa dieksekusi.
- **Tanpa shell interpolation:**
  - Tidak ada eksekusi string mentah.
  - Semua argumen dikonversi ke array, tidak lewat shell.

## 18. Strategi Bertahap (Penegasan)
- **Phase 1:** Filesystem saja (8 tool octofs, agent-friendly, risiko rendah).
- **Phase 2:** Tambah stateful (memory/knowledge/skill via HTTP) setelah evaluasi.
- **Phase 3:** Bridge eksternal dan facade MCP 1-tool setelah CLI stabil.
- **Setiap fase dievaluasi dengan metrik empiris, bukan asumsi.**

## 19. Referensi Tambahan
- https://github.com/HKUDS/CLI-Anything
- Review & benchmarking CLI-Anything HKUDS vs MCP Gateway (catatan di `operasional/sandbox/`)

---

**Catatan:**
- Semua perubahan di atas akan diintegrasikan ke PRD utama dan roadmap.
- Setiap fitur keamanan/discovery baru wajib di-contract test sebelum diaktifkan.
- Semua policy/permission harus bisa di-audit dan diubah tanpa rebuild binary.

---

## 20. Status Implementasi (2026-12-30)

Phase 1–4 selesai:

- **Phase 1** — crate `rust/cli-anything`, `fs` in-process (engine `rust-fs-mcp`),
  audit, sandbox, `--read-only`.
- **Phase 2** — `memory`/`hindsight`/`knowledge`/`skill` via bridge HTTP
  `POST /cli/call` (`shared/cli_bridge.py`), `sys`/`net` in-process
  (`mcp-core-rs`), `doctor`, discovery `list --json`/`describe`.
- **Phase 3** — `bridge` (mikrotik/telegram/gmail), `doc`, facade MCP 1-tool
  `cli_anything(namespace, operation, arguments)` di `mcp-core-rs`, panduan agent
  `skills/cli_anything/SKILL.md`, binary di `bin/cli-anything`.
- **Phase 4** — evaluasi 3 mode: 75 tool MCP = 9.337 token skema; CLI shell =
  105 token; facade = 181 token; penghematan total ~81–82% pada 6 tugas,
  keberhasilan 6/6, mutation safety lulus. Laporan:
  `docs/eval_cli_anything_phase4.md`.
- **Policy & hint agent** — `config/cli_anything_policy.json` (agent `default`,
  `readonly-agent`, `safe-agent`; allow/deny/require_force/redaksi audit),
  flag `--agent`/`--policy`/`--force`, facade menerima `agent`/`force`; hint di
  `AGENTS.md` dan `skills/cli_anything/SKILL.md`.
- **Fondasi & facade-only** — Makefile `build-cli-anything`/`install-cli-anything`/
  `contract-cli`; CI matrix `rust/cli-anything` + job `cli-contract`;
  `operasional/sandbox/contract_cli_anything.py` (35 operasi fs identik + core/
  policy/discovery); `mcp-core-rs --facade-only` / `--enabled-tools` agar klien
  MCP hanya memuat 1 tool (181 token).

Keputusan: **lanjutkan**; MCP server tetap sebagai fallback.
