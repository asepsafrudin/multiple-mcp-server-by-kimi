# PRD — Office Agentic Pipeline (DOCX / XLSX / PPTX)

- **ID:** PRD-OFFICE-001
- **Terkait Task:** `tasks/11_implement_office_agentic_pipeline.md`
- **Dasar Riset:** `docs/riset_agentic_office.md`
- **Status:** Draf menunggu persetujuan
- **Tanggal:** 2026-09-30

---

## 1. Latar Belakang & Masalah

Arsitektur MCP Aseps (5-Lapis) saat ini kuat pada teks, PDF/OCR (Task 07), dan orkestrasi multi-agen (Task 08–10), tetapi **belum memiliki kapabilitas membuat/mengedit dokumen Office** (Word .docx, Excel .xlsx, PowerPoint .pptx) yang adalah artefak kerja standar dunia nyata. Agent hanya bisa membaca PDF, bukan menghasilkan deliverable Office yang bisa diedit manusia di Microsoft Office.

Hasil riset (`docs/riset_agentic_office.md`) menunjukkan tidak ada tool yang 100% identik dengan Office native, tetapi kombinasi **(a) skill agent + (b) MCP tools + (c) render→validate→fix loop** mendekati fidelitas native.

## 2. Tujuan Produk

1. Agent mampu **membaca, membuat, mengedit, dan mengekspor** dokumen .docx/.xlsx/.pptx dari instruksi natural language.
2. Setiap hasil dokumen **divalidasi (XSD/format) dan dirender** sebelum diserahkan (loop *render → look → fix*).
3. Kapabilitas Office hadir sebagai **Agent Skills (SKILL.md)** dan **MCP tools** yang terdaftar di `servers/skills/` dan `servers/` sesuai pakem repositori.
4. Stack **local-first, lisensi kompatibel (MIT/Apache-2.0)**, di-sandbox mengikuti `shared/security.py`.

## 3. Non-Tujuan (Out of Scope)

- Bukan klien kolaboratif realtime (co-authoring) ala Office 365 web.
- Bukan migrasi Microsoft Graph MCP Enterprise (fokus Entra, read-only) — tidak relevan untuk editing dokumen.
- Mode native `win32com`/COM (butuh Windows + lisensi Office) — **ditunda** sebagai fase opsional setelah V1.
- Editing makro VBA aktif (hanya baca).

## 4. Persona Pengguna

| Persona | Kebutuhan |
|---|---|
| Developer/Operator lokal | Perintah "buat laporan X jadi docx/xlsx/pptx" lewat orchestrator MAF |
| Agen smolagents (Architect/QA) | Membaca & memvalidasi artefak Office dalam workflow Task 08 |
| Knowledge Harvester | Menelan konten Office ke RAG (chunking/markitdown) |

## 5. Kebutuhan Fungsional (FR)

| ID | Kebutuhan | Solusi Acuan (dari riset) |
|---|---|---|
| FR-01 | Ekstrak teks/tabel dari docx/xlsx/pptx untuk RAG | `microsoft/markitdown` (MIT, 187.7k★) di `harvester.py` |
| FR-02 | Buat/edit Word (heading, tabel, gambar, tracked changes) | Skill `docx` (pola anthropics/skills, dasar MIT appautomaton/document-SKILLs) |
| FR-03 | Buat/edit Excel (cell, formula, format, chart) + recalculate | `excel-mcp-server` (MIT, 4.2k★) + LibreOffice headless recalc |
| FR-04 | Buat/edit PowerPoint (slide, template, textbox, chart) | Skill `pptx` + pola HTML→PPTX / OfficeCLI `pptx_*` |
| FR-05 | Validasi format & render hasil ke PDF/PNG/HTML | LibreOffice headless (`soffice`), pandoc, poppler (`pdftoppm`) |
| FR-06 | MCP server gabungan 3 format (read/write/edit/export) | **OfficeCLI** (Apache-2.0) via wrapper MCP tipis **atau** `gawirable/office-mcp` (MIT) |
| FR-07 | Registrasi skill Office ke `servers/skills/` (format HF Agent Skills) | Folder `skills/docx`, `skills/xlsx`, `skills/pptx` + `SKILL.md` |
| FR-08 | Sandbox path & audit untuk semua operasi tulis dokumen | `shared/security.py` (allow-dir, atomic save) |
| FR-09 | Template merge (invoice/report dari .dotx/.pptx template) | OfficeCLI `merge` / skill template-replace |

## 6. Kebutuhan Non-Fungsional (NFR)

- **Lisensi:** runtime hanya MIT/Apache-2.0. Repo `anthropics/skills` (source-available) dan `OfficeKit` (AGPL) **hanya referensi pola, tidak masuk dependensi runtime**.
- **Local-first:** tanpa layanan cloud wajib; LibreOffice dipasang lokal.
- **Token-efficient:** tool disclosure berlapis (ringkas dulu, detail on-demand) mengikuti pola progressive disclosure OfficeMCP/OfficeCLI.
- **Lintas platform:** Linux (dev) harus jalan penuh; Windows opsional.
- **Keamanan:** formula berbahaya (WEBSERVICE/HYPERLINK/DDE) ditolak; path dibatasi folder kerja.

## 7. Arsitektur Solusi yang Diusukan

```
Instruksi user
   │
   ▼
MAF Orchestrator / JEV (Task 01, 03)
   │
   ├─► Lapisan Skills:  skills/docx | skills/xlsx | skills/pptx   (SKILL.md + scripts)
   │        │ pola: baca → edit → validate → render → fix
   ├─► Lapisan MCP:     office server (OfficeCLI wrapper | office-mcp) + excel-mcp-server
   ├─► Lapisan Fidelitas: soffice (render/recalc) + pandoc + pdftoppm + markitdown (baca)
   └─► Sandbox:         shared/security.py (allow-dir, atomic write) + audit_log
```

## 8. Kriteria Penerimaan (Acceptance Criteria)

- **AC-1:** Perintah "buat laporan penjualan" menghasilkan `.docx` ber-heading/tabel/gambar yang lolos validasi (`officecli validate` / XSD) dan terbuka tanpa perbaikan di Word/LibreOffice.
- **AC-2:** Tulis formula di `.xlsx` → recalc via soffice → `read_range` mode nilai mengembalikan angka (bukan kosong).
- **AC-3:** Buat deck 10 slide dari template → render PNG → agent mendeteksi & memperbaiki teks overflow (loop visual tertutup minimal 1 iterasi).
- **AC-4:** Semua operasi tulis dibatasi folder kerja yang diizinkan; percobaan path traversal ditolak & ter-audit.
- **AC-5:** Unit test baru hijau, `ruff check`/`ruff format` bersih, terdaftar di `start-all.sh` bila berupa server.
- **AC-6:** Audit lisensi lulus: tidak ada dependensi AGPL/source-available di runtime.

## 9. Risiko & Mitigasi

| Risiko | Dampak | Mitigasi |
|---|---|---|
| openpyxl tidak menghitung formula | Nilai kosong saat dibaca | Recalc wajib via LibreOffice headless sebelum read |
| Edit menghapus fitur (shape/slicer/pivot) | Dokumen rusak/berubah | Backup otomatis + validate-after-edit + bandingkan render |
| Repo populer diarsipkan (GongRzhe Word-MCP) | Tak ada update | Pilih kandidat aktif: excel-mcp, OfficeCLI |
| OfficeCLI masih muda (API berubah) | Wrapper pecah | Pin versi binary + adapter tipis + uji kontrak |
| Lisensi source-available (skill Anthropic) | Pelanggaran redistribusi | Port ide/instruksi saja, tulis ulang, dasar MIT appautomaton |

## 10. Milestone & Checkpoint

| Checkpoint | Isi | Target |
|---|---|---|
| CP0 | PRD disetujui + spike stack (POC 3 kandidat) | Minggu 1 |
| CP1 | Infra konversi & render siap (markitdown/soffice/pandoc/pdftoppm) | Minggu 1–2 |
| CP2 | MCP office server terdaftar & teruji | Minggu 2–3 |
| CP3 | Skills docx/xlsx/pptx terdaftar di servers/skills | Minggu 3–4 |
| CP4 | Pipeline validate→render→fix berjalan otomatis | Minggu 4 |
| CP5 | Integrasi orchestrator + harvester (baca → RAG) | Minggu 5 |
| CP6 | UAT fidelity + test suite hijau | Minggu 5–6 |

## 11. Referensi

- Riset lengkap: `docs/riset_agentic_office.md`
- Kandidat: iOfficeAI/OfficeCLI, haris-musa/excel-mcp-server, gawirable/office-mcp, appautomaton/document-SKILLs, anthropics/skills, microsoft/markitdown
- Format skill: `skills/hello_world_agent/SKILL.md` (paketem repositori)
