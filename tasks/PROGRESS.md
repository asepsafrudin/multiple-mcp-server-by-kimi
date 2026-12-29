# PROGRESS — Checkpoint Tracker

Papan pantau progres semua tugas. Perbarui file ini (dan checklist di `TASKS.md`) setiap kali satu checkpoint diselesaikan.

**Legenda:** ✅ selesai · 🟡 sedang berjalan · ⬜ belum mulai · ⛔ terblokir

---

## Status Umum Task

| Task | Judul | Status | Catatan |
|---|---|---|---|
| 01 | MAF Orchestrator | ✅ | Selesai |
| 02 | Hindsight Memory | ✅ | Selesai |
| 03 | SemIf Decision | ✅ | Selesai |
| 04 | OMP Runtime Setup | ✅ | Selesai |
| 05 | Riset Alternatif OMP | ✅ | Selesai |
| 06 | smolagents Runtime | ✅ | Selesai |
| 07 | Document Vision & OCR | ✅ | Selesai (harvester PDF → OCR) |
| 08 | Full-Stack Agentic Workflow | 🟡 | Tersisa Uji E2E generasi full-stack app |
| 09 | Enterprise Agentic & HITL | ✅ | Selesai |
| 10 | Agentic Dashboard UI | ✅ | Selesai |
| 11 | **Office Agentic Pipeline (DOCX/XLSX/PPTX)** | ⬜ | PRD + rencana siap, eksekusi belum mulai |

---

## Task 11 — Checkpoint Office Agentic Pipeline

Detail: `tasks/prd_office_agentic.md` (PRD) · `tasks/11_implement_office_agentic_pipeline.md` (rencana)

| CP | Fase | Kriteria Lolos (ringkas) | Status | Tanggal | Bukti/Catatan |
|---|---|---|---|---|---|
| CP0 | Spike stack & PRD | PRD disetujui; stack terpilih (OfficeCLI vs excel-mcp vs office-mcp); LibreOffice/pandoc/poppler terpasang | ⬜ | — | PRD berstatus "Draf" |
| CP1 | Infra konversi & render | markitdown baca Office; render→PNG/PDF; recalc xlsx; validate jalan + unit test | ⬜ | — | |
| CP2 | MCP server office | Server terdaftar (config + start-all.sh); round-trip 3 format lulus; sandbox & audit aktif | ⬜ | — | |
| CP3 | Agent skills office | `skills/docx`, `skills/xlsx`, `skills/pptx` (SKILL.md) terdaftar & terpanggil `skill_recall` | ⬜ | — | |
| CP4 | Pipeline kualitas | Otomatis validate + render setelah tiap tulis; retry max 2; eskalasi HITL | ⬜ | — | |
| CP5 | Integrasi orchestrator & Harvester | Harvester menelan .docx/.xlsx/.pptx; workflow MAF e2e menghasilkan dokumen | ⬜ | — | |
| CP6 | UAT & rilis | Test hijau, `ruff` bersih, UAT fidelity MS Office/LibreOffice lulus, audit lisensi lulus | ⬜ | — | |

---

## Pekerjaan Tertunda Lain (dari TASKS.md)

- [ ] Task 08: Uji coba End-to-End generasi Full-Stack App (mis. SvelteKit + FastAPI)
- [ ] Bridge: verifikasi end-to-end Gmail/Telegram/Vision dengan credential asli
- [ ] Infra: typecheck `mypy --strict` bersih
- [ ] Dokumen: License file (MIT)
- [ ] Infra: Backup DB terjadwal (otomatis)

---

## Cara Update

1. Saat satu CP lolos: ubah ⬜ → ✅ di tabel Task 11, isi kolom **Tanggal** & **Bukti** (mis. hash commit, path hasil uji).
2. Sinkronkan checkbox fase di `tasks/11_implement_office_agentic_pipeline.md` dan baris "Task 11" di `TASKS.md`.
3. Bila satu CP macet >2 hari kerja: tandai ⛔ dan tulis hambatan di kolom catatan.
