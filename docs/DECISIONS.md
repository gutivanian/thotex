# DECISIONS — Architecture Decision Records (ThoTeX)

> Draf 2026-10-16, direvisi setelah `MASTER_SPECIFICATION.md` resmi diterima
> malam harinya. Setiap keputusan dirujuk ke **hasil audit nyata**,
> bukan asumsi. Format: Konteks → Keputusan → Konsekuensi → Status.
> Penyimpangan dari spesifikasi (mis. tanpa Docker di VM ini) dicatat eksplisit
> sebagai trade-off, sesuai prinsip §1.1 butir 10 spesifikasi.
>
> Catatan: dokumen ini adalah log ADR kerja agen (keputusan berlatar audit
> lingkungan). Keputusan arsitektur yang terverifikasi lewat PoC dicatat di
> `docs/ARCHITECTURE.md` sesuai `docs/IMPLEMENTATION_PLAN.md` §0.6.

---

## ADR-001 — Stack: SvelteKit (frontend) + Rust (backend)

- **Konteks:** User meminta stack ini secara eksplisit. Audit: Node v24.20.0 +
  npm 10.9.4 tersedia dan registry npm terjangkau (200); Rust belum terinstal
  tetapi crates.io terjangkau (200 dengan User-Agent).
- **Keputusan:** Frontend SvelteKit, backend Rust (axum + tokio). Satu binary
  Rust untuk REST + WebSocket + compiler worker.
- **Konsekuensi:** Perlu instalasi `rustup` sekali (~1 GB disk untuk toolchain;
  disk bebas 6,9 GB — muat, tetapi harus diwaspadai bersama TeX Live).
- **Status:** Disetujui (permintaan user). Instalasi ditunda ke eksekusi Phase 0.

## ADR-002 — Kolaborasi real-time: protokol Yjs, state di Rust via `yrs`

- **Konteks:** Butuh editing dua browser yang conflict-free. Kandidat: (a) Yjs
  + server Node (y-websocket), (b) protokol Yjs dengan state di Rust via crate
  `yrs` (implementasi Rust resmi dari Yjs, kompatibel wire-protocol dengan
  client `yjs` di browser), (c) Automerge.
- **Keputusan:** (b). Client browser memakai `yjs` + `y-websocket`; server Rust
  memakai `yrs` dan berbicara protokol y-websocket yang sama. Tidak perlu
  service Node tambahan.
- **Konsekuensi:** Satu backend, satu bahasa untuk state kolaborasi; binding
  editor Svelte ↔ yjs sudah umum. Risiko: API `yrs` sedikit berbeda dari `yjs`
  — perlu verifikasi saat implementasi (termasuk dalam PoC #5/#6).
- **Status:** Disetujui. Validasi = PoC #5 dan #6.

## ADR-003 — PostgreSQL: instal lokal via apt (opsi A) vs Aiven terpisah (opsi B)

- **Konteks:** Audit: `psql` belum terinstal; kandidat apt `postgresql-16`
  tersedia. Forwarder Aiven di 127.0.0.1:15432 **hidup**, tetapi itu dipakai
  Cogniterra — memakai database yang sama berisiko tercampur dan kredensialnya
  tidak boleh disalin (aturan keamanan user).
- **Keputusan:** Opsi A (PostgreSQL 16 lokal via apt, data di `/home/...`
  agar selamat dari VM replace — PGDATA diarahkan ke direktori persisten)
  sebagai default Phase 0. Opsi B (database/user baru di Aiven) hanya jika user
  memintanya dan menyiapkan kredensialnya sendiri.
- **Konsekuensi:** Instalasi apt menulis ke `/etc`/`/var` yang tidak persisten;
  perlu skrip idempoten `ensure-postgres` (pola seperti `ensure-sshd`) +
  PGDATA di `/home` agar data selamat. Ini dikerjakan saat eksekusi Phase 0.
- **Status:** Opsi A disetujui; skrip persistensi ditunda ke eksekusi.

## ADR-004 — Isolasi compiler tanpa Docker

- **Konteks:** Spesifikasi minta "lingkungan terisolasi". Audit: VM **tanpa
  Docker/Podman/container** (batasan platform). Referensi Aldine memakai
  container `no-egress` — tidak bisa direplikasi di sini.
- **Keputusan:** Sandbox level-OS: (1) satu direktori sementara unik per job,
  dihapus setelah selesai; (2) `timeout` + `ulimit` (CPU/memori/proses);
  (3) environment minimal, cwd terkunci di tmpdir; (4) tanpa akses network
  untuk proses child (via user non-privileged / `unshare -n` bila tersedia);
  (5) `-no-shell-escape` default; (6) 1 worker serial (FIFO) di Phase 0.
- **Konsekuensi:** Isolasi lebih lemah dari container, tetapi memadai untuk PoC
  dan dokumen tepercaya (sampel sendiri). Naik kelas (VM/jail) dipertimbangkan
  bila dibuka ke publik.
- **Status:** Disetujui untuk Phase 0.

## ADR-005 — TeX Live: instalasi selektif via apt (kendala disk)

- **Konteks:** XeLaTeX belum terinstal. Kandidat apt `texlive-xetex`
  2023.20240207-1 tersedia. Disk bebas **6,9 GB**. TeX Live full tidak muat;
  bahkan koleksi besar harus dipilih hati-hati.
- **Keputusan:** Instal bertahap dan selektif via apt: mulai dari
  `texlive-xetex` + `texlive-latex-recommended` + `texlive-latex-extra` +
  `texlive-fonts-recommended`, tambah paket bahasa/kelas sesuai kebutuhan
  sampel dokumen. Pantau `df` tiap tahap; bila mepet, evaluasi skema upstream
  yang lebih kecil.
- **Konsekuensi:** Dokumen sampel yang butuh paket di luar set ini akan gagal
  kompilasi dengan pesan paket hilang yang jelas (bukan error misterius) —
  lalu paketnya ditambahkan.
- **Status:** Disetujui; eksekusi instalasi ditunda.

## ADR-006 — PDF viewer: PDF.js (`pdfjs-dist`)

- **Konteks:** User meminta PDF.js secara eksplisit. Ini pustaka standar
  Mozilla, tersedia di npm, umum dipakai bersama Vite/SvelteKit.
- **Keputusan:** `pdfjs-dist` via npm; worker di-bundle oleh Vite.
- **Konsekuensi:** Ukuran bundle bertambah (~1–2 MB); dapat diterima.
- **Status:** Disetujui. Validasi = PoC #4.

## ADR-007 — Port 3001 untuk frontend (dev)

- **Konteks:** Audit port: 3000 dipakai Cogniterra (jangan diganggu);
  15432/7844/7845/22/20241 terpakai infra. **3001 bebas.**
- **Keputusan:** SvelteKit dev di `0.0.0.0:3001`; Rust API di `127.0.0.1:3002`
  (internal, diproxy). Produksi: satu proses Rust di 3001 menyajikan SPA.
- **Status:** Disetujui.

## ADR-008 — Tidak menyalin Aldine; UI/UX dibedakan (AGPL-3.0)

- **Konteks:** Aldine berlisensi **AGPL-3.0** (copyleft kuat: karya turunan dari
  kodenya wajib AGPL juga). User memerintahkan: UI/UX jangan terlalu mirip
  agar tidak dianggap mengcopy; dan memakai Aldine hanya sebagai sampel
  dokumen.
- **Keputusan:** (1) Tidak mengambil satu baris kode pun dari repo Aldine —
  seluruh implementasi ditulis orisinal. (2) Desain UI/UX dibuat berbeda secara
  sadar (layout, istilah, alur) — kemiripan konseptual "editor + PDF
  berdampingan" adalah pola umum Overleaf, bukan milik siapa pun, tetapi
  detail visual/interaksi harus orisinal. (3) Klon repo Aldine hanya untuk
  mengekstrak **contoh file `.tex`**, bukan kode aplikasi.
- **Konsekuensi:** Tidak ada kewajiban lisensi AGPL pada proyek ini; risiko
  tuduhan plagiarisme desain ditekan.
- **Status:** Disetujui; mengikat seluruh fase.

## ADR-009 — Monorepo `apps/web` + `apps/api`

- **Konteks:** Dua stack (npm + cargo) dalam satu proyek; user terbiasa dengan
  monorepo (`~/workspace/cogniterra`).
- **Keputusan:** Struktur `apps/web`, `apps/api`, `storage/`, `docs/` (lihat
  ARCHITECTURE.md §4). Satu repo git, `.gitignore` mencakup `.env`, `target/`,
  `node_modules/`, `storage/`.
- **Status:** Disetujui.

## ADR-010 — SvelteKit mem-proxy ke Rust (bukan sebaliknya) saat dev

- **Konteks:** Perlu satu origin di browser agar WebSocket dan fetch sederhana.
- **Keputusan:** Dev: Vite proxy `/api/*` dan `/ws/*` → `127.0.0.1:3002`.
  Prod: Rust menyajikan file statis hasil `vite build`.
- **Konsekuensi:** Tidak ada masalah CORS di dev; deploy prod = satu binary +
  satu direktori statis.
- **Status:** Disetujui.

---

## ADR-011 — PostgreSQL 16 lokal dengan data dir di `/home`

- **Konteks:** ADR-003 opsi A telah dieksekusi. Instalasi apt `postgresql-16`
  16.15 berhasil; forwarder Aiven di 127.0.0.1:15432 tetap milik Cogniterra
  dan tidak dipakai.
- **Keputusan:** PostgreSQL 16 lokal, mendengar `127.0.0.1:5432`, role+db
  `thotex`, data dir `/home/hatch/pgsql-thotex/data`. Password hanya di
  `/home/hatch/.config/thotex/pg.env` (mode 600, variabel TIDAK diekspor —
  konsumen wajib `set -a; source …; set +a`). Prosedur restart tercatat di
  `/home/hatch/pgsql-thotex/RESTART.txt`.
- **Konsekuensi:** VM reboot ~22:04+07 menghapus biner di `/usr` — biner
  diinstal ulang via apt, **data di `/home` utuh** (terbukti selamat).
  Operasional: setiap reboot perlu reinstall biner + start server (skrip
  `ensure-postgres` ala `ensure-sshd` masih perlu ditulis).
- **Status:** Diterima (terverifikasi saat eksekusi; selamat dari reboot).

## ADR-012 — TeX Live 2026: scheme-small + collection-xetex (minimal)

- **Konteks:** ADR-005 merencanakan instalasi selektif via apt. Saat eksekusi,
  dipilih pendekatan `install-tl` dengan skema minimal agar ukuran terkendali
  (~600 MB) dan versi terbaru (2026) tersedia.
- **Keputusan:** TeX Live 2026 di `/home/hatch/texlive/2026`, scheme-small +
  collection-xetex, docs/sources dikecualikan; symlink biner di
  `~/.local/bin`. `xelatex --version` = XeTeX 3.141592653-2.6-0.999998.
- **Konsekuensi:** Dokumen sampel berhasil dikompilasi (5/8 fixture Aldine →
  PDF valid). 2 fixture gagal karena paket hilang (`xepersian.sty`,
  `iac.cls`) — ini kebutuhan jalur resolusi paket via `tlmgr` di Phase 1+,
  bukan kegagalan worker.
- **Status:** Diterima (terverifikasi via kompilasi dokumen minimal → PDF 1.7
  valid).

## ADR-013 — Kolaborasi: Hocuspocus (Yjs) untuk implementasi awal

- **Konteks:** ADR-002 memilih protokol Yjs dengan state di Rust via `yrs`.
  PoC Phase 0 mengukur kedua jalur: (a) `yrs` 0.28.0 in-process — 200
  edit/dokumen ~0–1 ms, konvergen termasuk offline resync; (b) Hocuspocus
  4.7.1 + `yjs` 13.6.33 via WebSocket nyata — ~443 ms konvergensi untuk edit
  konkuren, hook `onAuthenticate` menolak token buruk, `onStoreDocument`
  persisten dan selamat dari restart server.
- **Keputusan:** Implementasi awal memakai **Hocuspocus**. Alasan: jalur
  terpendek menuju kolaborasi yang berfungsi (auth/presence/reconnect/
  persistence/binding CodeMirror sudah ada), cerita persistensi cocok dengan
  kontrak snapshot, dan **wire-compatible** dengan layanan Rust berbasis
  `yrs` di masa depan (browser tidak perlu berubah).
- **Konsekuensi:** Menjalankan service Node tambahan di samping Rust API.
  Migrasi ke `yrs` nanti dimungkinkan tanpa perubahan client karena protokol
  wire Yjs yang sama.
- **Status:** Diterima per hasil PoC (laporan PoC lengkap ada di `/tmp` dan
  terhapus oleh reboot; verdict + angka dicatat di `docs/PHASE0_REPORT.md`
  R-13…R-15).

## ADR-014 — Port: API 3001, web dev 5173 (3000 milik Cogniterra)

- **Konteks:** ADR-007 menugaskan 3001 untuk frontend dev dan 3002 untuk Rust
  API. Saat eksekusi, konfigurasi disederhanakan: port 3000 **harus tetap
  milik Cogniterra**.
- **Keputusan:** Rust API (Axum) bind `127.0.0.1:3001`; SvelteKit dev server
  di `127.0.0.1:5173`; `VITE_API_URL` default `http://127.0.0.1:3001`.
- **Konsekuensi:** Tidak ada konflik dengan Cogniterra di 3000. CORS API
  hanya mengizinkan `127.0.0.1:5173`. Produksi nanti: satu origin via proxy
  sesuai rencana.
- **Status:** Diterima (terverifikasi via smoke test curl + frontend dev).

---

## ADR-015 — Sandbox compiler level-OS tanpa Docker (Phase 1)

- **Konteks:** ADR-004 merencanakan sandbox level-OS karena VM tanpa
  Docker/Podman. User secara eksplisit memutuskan "tanpa docker gapapa"
  (2026-10-16). Phase 1 membangun `thotex-worker` (biner terpisah) yang
  mengeksekusi `xelatex` via argv eksplisit (tanpa shell, process group
  sendiri), timeout 120 detik → `TIMED_OUT`, polling cancel 500 ms →
  `CANCELLED`, deteksi paket hilang → `MISSING_PACKAGE`, validasi PDF
  (`%PDF` magic, <50 MiB) → `artifacts/<id>/output.pdf` → `SUCCEEDED`.
- **Keputusan:** Sandbox level-OS diterima untuk Phase 1/dev: compiler jalan
  sebagai `nobody` via `setpriv` (biner API/worker tetap sebagai service
  user), environment di-scrub (tanpa secrets/proxy/`DATABASE_URL`),
  `TEXMFVAR` job-local, direktori per-job (`.build-work/<id>/{src,out}`)
  yang dihapus setiap terminal state, eksekusi serial, `source_hash` sha256
  atas snapshot. Titik swap-in tunggal untuk eksekusi container di masa
  depan: `spawn_compiler` di `crates/worker/src/job.rs`.
- **Konsekuensi (batas jujur):** tanpa isolasi network-namespace, tanpa kuota
  cgroup memory/CPU, tanpa seccomp/read-only rootfs. Compiler bisa membaca
  file host yang world-readable dan memakai CPU/RAM sampai timeout kill.
  **Produksi WAJIB memakai sandbox container sesuai `docs/SECURITY.md`.**
- **Status:** Diterima untuk Phase 1/dev (terverifikasi via E2E: infinite-loop
  → `TIMED_OUT` ~122 dtk; cancel → `CANCELLED`; `MISSING_PACKAGE` terdeteksi).
  Persyaratan container untuk produksi dicatat sebagai item Phase 2 P0.

## ADR-016 — Kolaborasi owner-only untuk Phase 1 (sharing ditunda)

- **Konteks:** Desain menargetkan workspace + roles (owner/admin/editor/
  viewer), tetapi itu belum diimplementasikan. Untuk mendapatkan kolaborasi
  real yang berfungsi tanpa menunggu model sharing, Phase 1 memakai batas
  kepemilikan langsung.
- **Keputusan:** Seluruh permukaan kolaborasi Phase 1 adalah **owner-only**:
  `onAuthenticate` Hocuspocus memverifikasi `projects.owner_id =
  sessions.user_id`; project/files/builds/artifact API semuanya owner-only
  (non-owner → 404). Tidak ada workspace, roles, undangan, atau sharing
  per-dokumen.
- **Konsekuensi:** Model mental sederhana dan konsisten di semua endpoint.
  Sharing/roles menjadi item Phase 2 eksplisit: auth kolaborasi terhadap
  membership, revokasi yang mematikan socket yang sudah terbuka (saat ini
  token yang dihapus tidak mematikan WebSocket sampai reconnect), dan
  presence UI. Kontrak persistensi (`files` table) tidak bergantung pada
  model auth sehingga tetap berlaku saat roles ditambahkan.
- **Status:** Diterima untuk Phase 1 (terverifikasi: matriks auth 8/8,
  cross-user 404, token penyerang ditolak).

---

## Keputusan yang masih terbuka (menunggu eksekusi / user)

| # | Pertanyaan | Opsi | Butuh dari user? |
|---|-----------|------|------------------|
| T-01 | PostgreSQL opsi B (Aiven baru) | Ya/tidak | Ya — user siapkan DB/user bila mau |
| T-02 | Binding editor Svelte ↔ Yjs | CodeMirror vs textarea | Selesai — `y-codemirror.next` via `extraExtensions` (Phase 1) |
| T-03 | Snapshot Yjs berkala | Ya (tabel sudah disiapkan) | Tidak — boleh skip di PoC, replay penuh |
| T-04 | Nama proyek final | ~~`latex-collab` sementara~~ → **ThoTeX** (diputuskan 2026-10-16 via `MASTER_SPECIFICATION.md`) | Selesai |
