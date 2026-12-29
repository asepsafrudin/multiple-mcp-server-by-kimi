# Task 11: Implement Office Agentic Pipeline (DOCX / XLSX / PPTX)

## Latar Belakang
Berdasarkan hasil riset `docs/riset_agentic_office.md` dan PRD `tasks/prd_office_agentic.md`, infrastruktur MCP Aseps perlu kapabilitas untuk **membaca, membuat, mengedit, dan merender dokumen Office** (Word/Excel/PowerPoint) sedekat mungkin dengan Microsoft Office native. Kunci fidelitasnya adalah pola **render → look → fix** (agent melihat hasil render, lalu memperbaiki) plus **validate-after-edit**, bukan sekadar menulis file OOXML. Implementasi ini melengkapi Task 07 (PDF/OCR) dan menjadi artefak deliverable bagi workflow Task 08–10.

## Objektif
1. **Konversi & Render:** Menyiapkan infrastruktur pembaca (markitdown) dan renderer/validator (LibreOffice headless, pandoc, poppler) sebagai lapisan fidelitas.
2. **MCP Tools Office:** Mendaftarkan server MCP untuk operasi docx/xlsx/pptx (kandidat: OfficeCLI wrapper / gawirable/office-mcp + excel-mcp-server) dengan sandbox `shared/security.py`.
3. **Agent Skills Office:** Menyusun `skills/docx`, `skills/xlsx`, `skills/pptx` berformat HF Agent Skills (SKILL.md) yang mengajarkan alur kerja edit→validate→render→fix.
4. **Pipeline Kualitas:** Menjalankan validasi XSD/format dan render pra-penyerahan secara otomatis setiap kali dokumen diubah.
5. **Integrasi Orchestrator & RAG:** Menghubungkan pipeline ke knowledge harvester (baca Office → chunk → vektor) dan graph workflow MAF.

## Rencana Implementasi Bertahap (Phased Approach)

### Phase 0: Spike Pemilihan Stack & Kontrak (Checkpoint CP0)
*(Fokus: Keputusan berbasis bukti, bukan asumsi)*
*   [ ] Uji cepat 3 kandidat pada file sampel di `operasional/sandbox/office/`: (a) OfficeCLI binary, (b) `excel-mcp-server`, (c) `gawirable/office-mcp` — skor untuk buat/edit/validasi/render.
*   [ ] Pilih stack final & catat keputusan (ADRsingkat di bagian Referensi) dengan kriteria: lisensi MIT/Apache-2.0, aktif dirawat, mendukung loop render.
*   [ ] Pasang dependensi sistem: LibreOffice headless, pandoc, poppler-utils (`Makefile`/`scripts/setup-office.sh`).
*   [ ] Komitmen pin versi (OfficeCLI binary atau paket PyPI) agar kontrak tool stabil.

### Phase 1: Infra Konversi & Render (Checkpoint CP1)
*(Fokus: Lapisan fidelitas — "mata" agent)*
*   [ ] Tambahkan `markitdown` ke dependensi & bungkus fungsi baca Office→Markdown untuk harvester (FR-01).
*   [ ] Buat modul util `shared/office_render.py` (atau `servers/document/office_tools.py`): `render_to_pdf`, `render_to_png` (soffice + pdftoppm), `recalculate_xlsx` (soffice recalc).
*   [ ] Buat fungsi `validate_document` (XSD/`officecli validate` atau pemeriksaan struktur OOXML) dengan laporan error yang bisa dibaca agent.
*   [ ] Unit test: sampel docx/xlsx/pptx → render → assert output ada & valid.

### Phase 2: MCP Server Office (Checkpoint CP2)
*(Fokus: Tool terdaftar untuk agent)*
*   [ ] Bangun/muat server MCP office (wrapper tipis OfficeCLI **atau** `office-mcp` sesuai CP0) di `servers/office/` mengikuti pola `shared/server_runner.py`.
*   [ ] Daftarkan `excel-mcp-server` (uvx) di `config/*.json` & `mcp_config.json` dengan `EXCEL_FILES_PATH` mengarah ke folder kerja ter-sandbox.
*   [ ] Semua tool menulis wajib melewati allow-dir `shared/security.py` + `audit_log` (FR-08, AC-4).
*   [ ] Uji kontrak: create → edit → read round-trip untuk 3 format via MCP Inspector.

### Phase 3: Agent Skills Office (Checkpoint CP3)
*(Fokus: Pengetahuan prosedural agent — format HF Agent Skills)*
*   [ ] Buat `skills/docx/SKILL.md` — alur buat dari markdown, edit XML terbuka, merge_runs, tracked changes, **validate setelah edit** (adaptasi pola MIT `appautomaton/document-SKILLs`; jangan menyalin kode source-available Anthropic).
*   [ ] Buat `skills/xlsx/SKILL.md` — tulis formula, format, chart, **recalc wajib** sebelum baca nilai, aturan formula berbahaya.
*   [ ] Buat `skills/pptx/SKILL.md` — buat dari template, inventory/replace teks, render thumbnail→cek overflow→perbaiki.
*   [ ] Sertakan skrip pendukung per skill (`scripts/`) + contoh input/output; daftarkan ke registry `servers/skills/` dan uji `skill_recall`.

### Phase 4: Pipeline Kualitas Otomatis (Checkpoint CP4)
*(Fokus: Loop render → look → fix)*
*   [ ] Pasang hook/step wajib: setiap operasi tulis dokumen → `validate` → `render` → kembalikan path PNG/PDF ke agent untuk inspeksi.
*   [ ] Retry-otomatis terbatas: bila render menunjukkan overflow/error validasi, agent memperbaiki maksimal 2 iterasi lalu eskalasi HITL.
*   [ ] Backup versi sebelum edit (`<file>.bak` atau folder `outputs/<nama-dokumen>/` mengikuti konvensi repo).

### Phase 5: Integrasi Orchestrator & Harvester (Checkpoint CP5)
*(Fokus: Masuk ke pipeline 5-lapis)*
*   [ ] `servers/knowledge/harvester.py`: deteksi .docx/.xlsx/.pptx → markitdown → chunk → vektor (bersampingan dengan jalur PDF Task 07).
*   [ ] Daftarkan server office di `scripts/start-all.sh` dan `Makefile`.
*   [ ] Uji workflow MAF end-to-end: instruksi "buat laporan Q4 jadi docx + xlsx" menghasilkan 2 file di folder output.
*   [ ] Perbarui `TASKS.md`, `ROADMAP.md`, dan `SKILLS.md` dengan kemampuan baru.

### Phase 6: Testing, UAT & Checkpoint Akhir (Checkpoint CP6)
*(Fokus: Bukti fidelitas)*
*   [ ] Unit test pytest: render/validate/recalc/sandbox-path (mock `soffice` bila tidak ada di CI).
*   [ ] UAT fidelity: buka hasil di MS Office/LibreOffice manual — checklist format (heading, tabel, gambar, formula, chart) tidak rusak.
*   [ ] Benchmark loop visual: deck 10 slide & laporan 5 halaman, minimal 1 siklus perbaikan tercatat.
*   [ ] `ruff check` / `ruff format` bersih; seluruh test hijau; audit lisensi (AC-6) lulus.

## Checkpoint & Definisi Selesai

| CP | Kriteria Lolos (DoD) | Status |
|---|---|---|
| CP0 | PRD disetujui + stack terpilih & terdokumentasi + dependensi sistem terpasang | ⬜ |
| CP1 | `markitdown`, render, recalc, validate berfungsi + unit test hijau | ⬜ |
| CP2 | Server MCP office terdaftar, round-trip 3 format lulus, sandbox aktif | ⬜ |
| CP3 | 3 skill (docx/xlsx/pptx) terdaftar & terpanggil via `skill_recall` | ⬜ |
| CP4 | Setiap tulis dokumen otomatis validate+render; fallback HITL bekerja | ⬜ |
| CP5 | Harvester menelan Office & workflow MAF menghasilkan dokumen e2e | ⬜ |
| CP6 | Test hijau, lint bersih, UAT fidelity lulus, audit lisensi lulus | ⬜ |

## Metrik Keberhasilan
*   Satu perintah natural language menghasilkan file .docx/.xlsx/.pptx yang **lolos validasi dan tampil benar saat dirender** tanpa intervensi manual.
*   Formula Excel membaca nilai benar setelah recalculate (bukan kosong).
*   Skill office terpanggil otomatis oleh agent saat user menyebut "buat laporan/deck/spreadsheet".
*   Semua file tulis berada di dalam sandbox; tidak ada path traversal yang lolos.
*   Test suite + lint tetap hijau; tidak ada dependensi lisensi non-kompatibel.

## Referensi & Konteks Diskusi
*   **Riset:** `docs/riset_agentic_office.md` (kandidat terverifikasi & matriks perbandingan).
*   **PRD:** `tasks/prd_office_agentic.md` (FR/NFR/AC, risiko).
*   **Konvensi skill:** `skills/hello_world_agent/SKILL.md`, `SKILLS.md`.
*   **Kandidat stack (hasil CP0):** iOfficeAI/OfficeCLI (Apache-2.0) · haris-musa/excel-mcp-server (MIT) · gawirable/office-mcp (MIT) · appautomaton/document-SKILLs (MIT).
