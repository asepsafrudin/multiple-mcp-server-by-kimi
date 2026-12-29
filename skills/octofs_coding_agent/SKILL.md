---
name: octofs_coding_agent
description: Alur kerja coding agent memakai 8 tool Octofs (tree, read, write, edit, patch, search, find, git) untuk membaca, mengubah, dan memverifikasi kode secara aman di dalam ALLOWED_DIRECTORIES.
---

# Keterampilan: Octofs Coding Agent

Keterampilan ini dipakai saat agen perlu **menjelajah, membaca, mengubah, atau memverifikasi kode** pada proyek yang bisa diakses oleh MCP server `octofs` (`servers/octofs`). Semua tool Octofs berjalan dalam sandbox `ALLOWED_DIRECTORIES` dan mengembalikan dict `{"status": "ok" | "error", ...}`.

## Kapan Memakai

- User meminta baca/analisis/edit/refactor/buat file kode di proyek.
- Perlu mencari definisi/pemakaian simbol lintas file.
- Perlu menerapkan perubahan multi-baris atau multi-hunk.
- Perlu memeriksa perubahan lewat git sebelum melapor selesai.

## 8 Tool Octofs

| Tool | Gunakan untuk | Catatan penting |
|---|---|---|
| `octofs_tree(path, root?, max_depth=3)` | Memahami struktur proyek | Otomatis mengabaikan `.git`, `node_modules`, `__pycache__`, `.venv`, `dist`, `build`, dll. |
| `octofs_read(path, root?, start_line, end_line, max_chars)` | Membaca file dengan nomor baris | Menolak file biner dan file > `MAX_FILE_SIZE_MB`; output bisa terpotong (`truncated=true`). |
| `octofs_write(path, content, root?)` | Membuat/menimpa file | Atomik, parent directory dibuat otomatis. |
| `octofs_edit(path, old_text, new_text, root?, replace_all)` | Perubahan kecil yang persis | Gagal bila `old_text` tidak ada atau ambigu (>1 match). Perluas konteks atau pakai `replace_all=true`. |
| `octofs_patch(path, patch, root?)` | Perubahan multi-baris / unified diff | Semua context line divalidasi; mismatch = file tidak disentuh. |
| `octofs_search(pattern, path, root?, glob=...)` | Mencari regex lintas file | Kembalikan `file`, `line`, `text`; file biner & vendor dilewati. |
| `octofs_find(pattern, path, root?)` | Mencari file via glob | Cocokkan path relatif atau nama file. |
| `octofs_git(root, subcommand, ref?, path?, limit?, staged?)` | Verifikasi read-only | Hanya `status`, `diff`, `log`, `show`, `branch`. |

## Alur Kerja Standar

1. **Orientasi** — `octofs_tree(root="/path/ke/proyek", max_depth=2)`.
2. **Lokasi** — `octofs_search("nama_simbol", path=root, glob="*.py")` atau `octofs_find("*.toml", path=root)`.
3. **Baca** — `octofs_read("src/modul.py", root=root, start_line=1, end_line=120)`. Selalu baca bagian yang akan diubah sebelum mengedit.
4. **Ubah** — pilih yang paling sempit:
   - satu blok kecil → `octofs_edit(path, old_text, new_text, root=root)`;
   - banyak hunk / dari `git diff` → `octofs_patch(path, patch, root=root)`;
   - file baru / timpa penuh → `octofs_write(path, content, root=root)`.
5. **Verifikasi** — jalankan test/lint lewat tool shell core (bukan Octofs), lalu `octofs_git(root, "diff")` dan `octofs_git(root, "status")`.
   Jika `octofs_edit`/`octofs_patch` gagal atau ingin belajar dari pengalaman masa lalu, panggil `hindsight_search_advice("octofs edit patch")` — Octofs otomatis me-retain pengalaman edit/patch dan me-reflect kegagalannya menjadi advice (Lapisan 4).

## Aturan Keselamatan

- Gunakan `root` proyek + `path` relatif agar tidak salah sasaran; path absolut juga diterima selama berada di `ALLOWED_DIRECTORIES`.
- Jangan menebak isi file: `octofs_edit` harus didahului `octofs_read`.
- Jika `octofs_edit` melaporkan `matched N times`, tambahkan konteks unik (beberapa baris) alih-alih langsung `replace_all=true`.
- Jika `octofs_patch` melaporkan `Context mismatch`, baca ulang file (mungkin sudah berubah) lalu buat patch baru; jangan paksa tulis ulang file penuh tanpa alasan.
- `octofs_git` bersifat read-only; jangan mengharapkan commit/branch creation darinya.
- Hormati `truncated=true`: perkecil rentang `start_line`/`end_line` atau persempit `glob`.

## Contoh Urutan Panggilan

```text
octofs_tree(".") dengan root="/home/aseps/Workspace/app"
octofs_search("def create_app", path=root, glob="*.py")
octofs_read("src/app.py", root=root, start_line=10, end_line=60)
octofs_edit("src/app.py", "DEBUG = True", "DEBUG = False", root=root)
octofs_write("tests/test_app.py", "def test_ok():\n    assert True\n", root=root)
octofs_git(root, "status")
octofs_git(root, "diff", path="src/app.py")
```

## Post-Condition (Kriteria Sukses)

- Perubahan yang diminta sudah tertulis dan `octofs_git(root, "diff")` menampilkan perubahan yang diharapkan saja.
- Tidak ada operasi yang keluar dari `ALLOWED_DIRECTORIES`.
- Semua pengeditan didasarkan pada hasil `octofs_read` terbaru, dan hasil verifikasi dilaporkan ke user.
