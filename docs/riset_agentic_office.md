# Riset: Agentic AI untuk Dokumen Office (DOCX / XLSX / PPTX)

**Tanggal:** 2026-09-30
**Rumusan masalah:** repository, tools, library, atau skills yang membuat agent AI mampu bekerja dengan dokumen Office (Word, Excel, PowerPoint) sedekat mungkin dengan Microsoft Office native.

---

## 1. Ringkasan Eksekutif

Tidak ada satu proyek tunggal yang 100% identik dengan Microsoft Office native, tetapi ekosistem sudah terbagi menjadi **5 kategori solusi** yang bisa dikombinasikan:

| Kategori | Kandidat terbaik | Kekuatan | Kondisi |
|---|---|---|---|
| A. Office suite purpose-built untuk agent | **iOfficeAI/OfficeCLI** (31.4k★) | Fidelitas tinggi + render→lihat→perbaiki loop | Aktif, Apache-2.0 |
| B. MCP Server | **haris-musa/excel-mcp-server** (4.2k★), gawirable/office-mcp, mhackermsft/OfficeMCP | Terintegrasi langsung ke client MCP | Aktif |
| C. Agent Skills (SKILL.md) | **anthropics/skills** (docx/xlsx/pptx/pdf), appautomaton/document-SKILLs (MIT) | Format sama dengan standar HF Agent Skills proyek ini | docx-kelompok source-available |
| D. Library bawah | python-docx, openpyxl, python-pptx, docx-js, DocumentFormat.OpenXml | Bahan bangunan, tanpa agent runtime | Matang |
| E. Jalur "native" sungguhan | COM/win32com + MS Office terpasang; LibreOffice headless; OnlyOffice | Fidelitas mesin Office asli | Windows/OS-dependent |

**Temuan paling penting:** pendekatan yang paling mendekati "bekerja seperti native Office" adalah pola **render → look → fix** (render dokumen ke HTML/PNG, agent melihat hasilnya, lalu memperbaiki), yang kini tersedia di **OfficeCLI** (HTML rendering engine bawaan) dan **OfficeKit** (render/reopen/check loop), serta dalam skill resmi Anthropic (pdftoppm + LibreOffice untuk validasi).

---

## 2. Kategori A — Office Suite Purpose-Built untuk Agent

### 2.1 iOfficeAI/OfficeCLI ⭐ REKOMENDASI UTAMA
- **Repo:** https://github.com/iOfficeAI/OfficeCLI — **31.4k★ / 2.1k forks**, Apache-2.0, sangat aktif (6.158 commits).
- **Apa ini:** "Office suite pertama dan terbaik yang dibuat khusus untuk AI agent." CLI satu binary (.NET 10 self-contained), **tanpa instalasi Office, tanpa dependensi**.
- **Cara kerja:** memanipulasi .docx/.xlsx/.pptx langsung (model dokumen sendiri), punya **HTML rendering engine bawaan** yang mereproduksi dokumen dengan fidelity tinggi → menutup loop *render → look → fix* (agent bisa "melihat" hasilnya sebagai HTML/PNG).
- **Perintah kunci:** `create`, `get`, `set`, `add`, `query` (selector bergaya XPath seperti `paragraph[style=Heading1]`), `batch`, `import` (CSV→sheet), `merge` (template→dokumen), `validate`, `view` (render + cek masalah).
- **Integrasi agent:** punya **`SKILL.md` + folder `skills/`** di repo (cocok untuk format Agent Skills), SDK pipa residensial `officecli-sdk` (PyPI) dan `@officecli/sdk` (npm), serta dokumentasi wiki per format (Word/Excel/PowerPoint) + panduan "AI agent guide".
- **Contoh pola:** `officecli query report.docx "paragraph[style=Heading1]" --json`, `officecli merge invoice-template.docx out.docx --data '{...}'`, `officecli validate report.docx && officecli view report.docx issues --json`.
- **Batasan:** build perlu .NET 10 SDK (runtime sudah tertanam di binary); proyek relatif baru (keputusan arsitektur internal masih bergerak cepat).

### 2.2 w31r4/OfficeKit
- **Repo:** https://github.com/w31r4/OfficeKit — 10★ (baru), **AGPL-3.0**, 3.126 commits.
- **Apa ini:** "Host-neutral Office document runtime untuk AI agent" — DOCX/XLSX/PPTX/PDF di Node, .NET native (NativeAOT), dan WASM.
- **Keunggulan:** satu entry point untuk 4 format; **template reuse** + template search (BM25F lokal); alur *baca sumber → buat/ubah → export → reopen → render halaman → cek hasil*; PPTX lewat program JSON ketat bernama **PPJ** (agent mengedit JSON, lalu di-compile ke/f dari PPTX); PDF via MuPDF.js; API JS `office-kit` (`SpreadsheetFile`, `Workbook`).
- **Perhatian:** lisensi AGPL — kewajiban network-deployment berat untuk proyek komersial.

---

## 3. Kategori B — MCP Server (integrasi langsung ke client MCP)

### 3.1 haris-musa/excel-mcp-server ⭐ (Excel)
- **Repo:** https://github.com/haris-musa/excel-mcp-server — **4.2k★ / 471 forks**, MIT, Python 3.11+, aktif (v1.0).
- **Backend:** openpyxl — tanpa instalasi Excel. Transport stdio & streamable-http.
- **Tools (~40+):** workbook (create/describe/import/export), sheet, cells (read/write/find dengan paging), formatting, conditional formatting, data validation, tabel, **chart**, summary table, baca VBA .xlsm (read-only).
- **Keamanan model-agent:** formula safety check (blokir WEBSERVICE/HYPERLINK/DDE/INDIRECT), folder confinement, mode read-only, HTTP localhost-only + bearer token, atomic save, max 100k sel per panggilan.
- **Batasan jujur:** formula disimpan tapi **tidak dihitung** (perlu dibuka/di-save di Excel/LibreOffice); PivotTable asli tidak bisa dibuat; insert/hapus baris tidak meng-update formula/ chart yang mereferensikan.
- **Instalasi:** `uvx excel-mcp-server`.

### 3.2 gawirable/office-mcp (Word+Excel+PPT dalam satu server)
- **Repo:** https://github.com/gawirable/office-mcp — 2★ (baru), MIT, Python FastMCP, stdio JSON-RPC.
- **47 tools** (4 umum + 14 Word + 15 Excel + 14 PowerPoint), stateless, **export PDF/HTML/CSV** — docx→html murni Python (mammoth), sisanya via **LibreOffice headless**. Lintas platform, ~100 test pytest.

### 3.3 mhackermsft/OfficeMCP (C# / OpenXML)
- **Repo:** https://github.com/mhackermsft/OfficeMCP — 6★ (baru).
- **Stack:** .NET + **DocumentFormat.OpenXml 3.4.1** + iText7 (PDF) + Azure.Identity.
- **Tools berlapis:** `office_*` unifikasi lintas format, plus granular `word_*`, `excel_*`, `pptx_*`; dukungan **Markdown → Word/PDF**, batch operation, gambar (embed + ekstraksi base64 untuk vision/OCR), dokumen terenkripsi, *progressive tool disclosure* (tiered agar konteks lean), reading berurutan (heading/paragraf/tabel/gambar).

### 3.4 Kandidat MCP lain (dari hasil pencarian, verifikasi dangkal)
- **filhocf/docforge-mcp** — "create, read, edit DOCX/XLSX/PPTX/CSV/JSON + LibreOffice conversion".
- **s-b-repo/onlyoffice-mcp-server** — self-hosted **OnlyOffice** Document Server (fidelitas OOXML tinggi, realtime editing).
- **passerbyflutter/libreoffice-mcp-tools** — LibreOffice headless conversion (sana-docx, dsb.).
- **rcarmo/python-office-mcp-server** — Python wrapper multi-format.
- **GongRzhe/Office-Word-MCP-Server** — 2.1k★ dulu populer, **DIARSIPKAN 3 Mar 2026 (read-only)** ⚠️ jangan dipakai untuk proyek baru; fork PowerPoint-nya (jidechao/Office-PowerPoint-MCP-Server, python-pptx) juga sepi (0★).

### 3.5 Microsoft MCP Server for Enterprise (resmi Microsoft) — BATASAN PENTING
- **Doc:** https://learn.microsoft.com/en-us/graph/mcp-server/overview — endpoint `https://mcp.svc.cloud.microsoft/enterprise`, **public preview**.
- **Faktanya:** fokusnya **read-only Microsoft Entra (user/group/license/device)** untuk tenant — **bukan** editing file Word/Excel/PowerPoint. Jadi ini BUKAN jawaban untuk manipulasi dokumen Office; hanya berguna untuk query data enterprise via Graph API.

---

## 4. Kategori C — Agent Skills (format SKILL.md, sejenis standar HF Agent Skills)

### 4.1 anthropics/skills — skill dokumen resmi yang menyalakan fitur dokumen Claude ⭐
- **Repo:** https://github.com/anthropics/skills — **179.1k★**.
- **Isi dokumen:** `skills/docx`, `skills/xlsx`, `skills/pptx`, `skills/pdf` — ini *skill produksi yang power fitur document Claude di balik layar*. Lisensi: mayoritas repo Apache-2.0, **tetapi keempat skill dokumen source-available (bukan open source)** — baca `LICENSE.txt` sebelum redistribusi.
- **Cara kerja skill docx:** .docx = ZIP XML. Buat baru → skrip **docx (npm/JS)**; edit lama → unzip ke `unpacked/`, jalankan `merge_runs.py` (gabungkan run terpecah agar teks bisa ditemukan), edit `word/document.xml` langsung, rezip, validasi XSD via `scripts/office/validate.py` (`--auto-repair`), konversi format lama via **LibreOffice headless** (`soffice --convert-to docx`), redlining/tracked changes (`<w:ins>/<w:del>`, helper `accept_changes.py`), komentar 6-file (`comment.py`).
- **Dependensi:** docx-js, pandoc, LibreOffice (soffice), poppler (pdftoppm) untuk render→lihat.
- **Pola berharga untuk ditiru:** *validate after edit* (XSD + cek author redline) dan *render sebelum serah terima*.

### 4.2 appautomaton/document-SKILLs ⭐ (varian MIT)
- **Repo:** https://github.com/appautomaton/document-SKILLs — 165★, **MIT**, "adapted from Anthropic's official skills".
- **Isi:** `docx`, `pdf`, `pptx`, `xlsx` — instal sebagai Claude Code plugin (`/plugin marketplace add appautomaton/document-SKILLs`) **atau symlink** ke `~/.claude/skills/` / `~/.codex/skills/` → pola symlink ini persis bisa dipakai untuk folder `skills/` proyek ini.
- **Dependensi:** uv + PEP 723 (tanpa venv), pandoc, poppler, tesseract-ocr, qpdf, libreoffice, npm (docx/pptx).

### 4.3 claude-office-skills/skills
- **Repo:** https://github.com/claude-office-skills/skills — 493★ / 91 forks, MIT (per-skill bisa beda).
- **Isi:** kumpulan skill kantor praktis: `excel-formulas`, `powerpoint-master` (PPT dari template), `doc-parser`, `batch-convert`, `cv-builder`, `contract-template`, `data-analysis`, dsb. Struktur folder per skill: `SKILL.md` + README + examples.

### 4.4 dayour/agent_office_skills
- **Repo:** https://github.com/dayour/agent_office_skills — 1★ (baru), tanpa lisensi eksplisit (hati-hati).
- **Nilai riset:** memport skill dokumen **Claude desktop** ke Claude Code. Teknik menarik: **HTML/CSS → konversi ke PPTX** (desain slide di HTML, render ke PPTX), redlining OOXML, ekstraksi `markitdown`, skrip thumbnail/rearrange/inventory/replace untuk manipulasi slide template.

### 4.5 Skill bawaan OfficeCLI
- Repo OfficeCLI menyediakan `SKILL.md` root + folder `skills/` + topik GitHub `skills` — skill resmi untuk Claude Code/Codex/OpenClaw.

---

## 5. Kategori D — Library & Tool Bawah (bahan bangunan)

| Tool | Peran | Data |
|---|---|---|
| **microsoft/markitdown** | docx/xlsx/pptx/PDF → Markdown untuk konsumsi LLM (jalur baca) | 187.7k★, MIT, plugin ecosystem |
| **python-docx** | manipulasi DOCX (basis Word-MCP) | matang, MIT-ish |
| **openpyxl** | manipulasi XLSX (basis excel-mcp) | matang, MIT |
| **python-pptx** | manipulasi PPTX (basis PPT-MCP) | matang, MIT |
| **docx (npm)** | pembuatan DOCX dari JS (dipakai skill Anthropic) | aktif |
| **DocumentFormat.OpenXml** | OOXML resmi ala Microsoft, C# (basis OfficeMCP) | Microsoft-maintained |
| **mammoth** | docx → HTML murni Python | matang |
| **pandoc** | konversi dokumen lintas format | matang |
| **LibreOffice headless (soffice)** | konversi, render, validasi, **recalculate formula** | kunci fidelitas non-Windows |
| **xlsxwriter** | tulis XLSX baru dengan format/chart kaya (tapi tak bisa edit yang lama) | matang |

---

## 6. Kategori E — Jalur "Native" Microsoft Office sungguhan

1. **COM Automation (Windows + Office terpasang):** `pywin32`/`win32com` menjalankan WINWORD/EXCEL/POWERPNT asli → fidelitas 100% (mesin render & kalkulasi milik Office). Satu-satunya cara hasilnya benar-benar identik dengan native. Risiko: Windows-only, lisensi Office, tidak aman untuk server multi-user, rentan crash/giliran.
2. **LibreOffice UNO/headless:** lintas platform, dipakai skill Anthropic untuk konversi/validasi; fidelitas tinggi tapi 100% identik dengan MS Office tidak dijanjikan.
3. **OnlyOffice Document Server:** engine OOXML paling dekat dengan MS Office untuk self-host, punya MCP server (s-b-repo/onlyoffice-mcp-server) — jalur bagus untuk editing kolaboratif ala web.

---

## 7. Matriks Perbandingan Cepat

| Solusi | Format | Mekanisme | Fidelitas render | Lisensi | Stars | Status |
|---|---|---|---|---|---|---|
| OfficeCLI | docx/xlsx/pptx | CLI binary .NET + HTML render | Tinggi (render→fix loop) | Apache-2.0 | 31.4k | Aktif |
| OfficeKit | docx/xlsx/pptx/pdf | Runtime JS/.NET + PPJ | Tinggi (reopen→render→check) | AGPL-3.0 | 10 | Aktif |
| anthropics/skills | docx/xlsx/pptx/pdf | SKILL.md + script | Tinggi (validate+render) | Source-available (4 skill) / Apache-2.0 | 179k | Aktif |
| appautomaton/document-SKILLs | docx/xlsx/pptx/pdf | SKILL.md + script | Tinggi | MIT | 165 | Aktif |
| excel-mcp-server | xlsx | MCP + openpyxl | Rendah-sedang (tanpa render) | MIT | 4.2k | Aktif |
| gawirable/office-mcp | 3 format | MCP + openpyxl/pptx + LibreOffice export | Sedang | MIT | 2 | Aktif |
| OfficeMCP (C#) | 3 format + pdf | MCP + OpenXML | Sedang (tanpa render loop) | (lihat repo) | 6 | Aktif |
| Office-Word-MCP-Server | docx | MCP + python-docx | Rendah | MIT | 2.1k | ⚠️ ARSIP |
| markitdown | semua → md | konversi baca | n/a (teks) | MIT | 187.7k | Aktif |
| win32com + Office | semua | COM native | **100% native** | Lisensi Office | — | Windows |

---

## 8. Batasan Realita ("sempurna seperti native")

1. **Kalkulasi formula:** openpyxl/python-pptx tidak menghitung formula — hasil `read_range` mode nilai kosong sampai file dibuka & disave di Excel, **atau** di-recalculate via LibreOffice headless.
2. **Fitur yang bisa hilang saat diedit:** shape, slicer, sebagian pivot/macro (openpyxl), objek tertanam — pilih tool yang mengklaim *preserve* (OfficeCLI, OpenXML langsung) dan selalu **validasi setelah edit**.
3. **Loop visual wajib:** tanpa render (pdftoppm/soffice/HTML view), agent "buta" terhadap hasil — inilah yang memisahkan solusi "seperti native" dari sekadar penulis file.
4. **Lisensi:** skill dokumen Anthropic source-available; OfficeKit AGPL — baca sebelum dipakai komersial.
5. **Microsoft Graph MCP ≠ editor dokumen** (fokus Entra, read-only, preview).

---

## 9. Rekomendasi untuk Arsitektur Proyek Ini (5-Lapis MCP + HF Agent Skills)

1. **Lapisan Skills (`/skills/`, format HF Agent Skills):** buat `skills/docx`, `skills/xlsx`, `skills/pptx` dengan pola **appautomaton/document-SKILLs (MIT)** sebagai dasar hukum aman + tiru kualitas instruksi **anthropics/skills** (merge_runs, validate-after-edit, render-before-handoff). Letakkan skill OfficeCLI sebagai alternatif bila memilih jalur binary.
2. **Lapisan Tools/MCP (`/servers/`):**
   - XLSX → `excel-mcp-server` (paling matang & aman, MIT).
   - Multi-format → `gawirable/office-mcp` atau `mhackermsft/OfficeMCP`; atau **OfficeCLI di belakang wrapper MCP tipis** (sekali dapat, fidelitas terbaik + validate/view).
3. **Lapisan fidelitas:** pasang **LibreOffice headless + pandoc + poppler** untuk konversi, validasi, dan render (sesuai kebiasaan skill Anthropic); `markitdown` untuk jalur baca ke LLM.
4. **Bila wajib 100% native:** sediakan backend opsional `win32com` (Windows + Office berlisensi) sebagai "mode native" di belakang interface yang sama.

---

## 10. Referensi Terverifikasi

- https://github.com/iOfficeAI/OfficeCLI
- https://github.com/w31r4/OfficeKit
- https://github.com/anthropics/skills (skills/docx, xlsx, pptx, pdf)
- https://github.com/appautomaton/document-SKILLs
- https://github.com/claude-office-skills/skills
- https://github.com/dayour/agent_office_skills
- https://github.com/haris-musa/excel-mcp-server
- https://github.com/gawirable/office-mcp
- https://github.com/mhackermsft/OfficeMCP
- https://github.com/GongRzhe/Office-Word-MCP-Server (arsip)
- https://github.com/jidechao/Office-PowerPoint-MCP-Server
- https://github.com/microsoft/markitdown
- https://github.com/huggingface/skills (referensi standar Agent Skills)
- https://learn.microsoft.com/en-us/graph/mcp-server/overview
