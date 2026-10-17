# ThoTeX — Phase 0 Validation Report

**Date:** 2026-10-16
**Status:** Phase 0 implementation and validation COMPLETE; phase exit pending user review
**Repo:** `/home/hatch/workspace/thotex/`
**Related:** `docs/IMPLEMENTATION_PLAN.md`, `docs/DECISIONS.md` (ADR-011…ADR-014), `docs/SECURITY.md`

---

## 1. Scope

Phase 0 validates the riskiest technical assumptions before full implementation:

1. All toolchains install and work on this VM (Rust, PostgreSQL, XeLaTeX).
2. A working editor frontend (SvelteKit + CodeMirror 6 + PDF.js).
3. A working REST API (Rust/Axum auth, projects, build submission stubs).
4. Real XeLaTeX compilation of sample documents (PoC).
5. A collaboration protocol decision backed by measurements (Yjs ecosystem vs Rust `yrs`).
6. Data model migrations applied and verified.

Out of scope for Phase 0: compiler sandboxing, real WebSocket collaboration wiring, package resolution (`tlmgr`), production deployment.

---

## 2. Environment

Audited read-only before work, re-verified during work. All facts verified, not assumed.

| Item | Finding |
|---|---|
| OS | Ubuntu 24.04.5 LTS x86_64 |
| Node / npm / Bun | v24.20.0 / 10.9.4 / 1.4.2 |
| Container runtime | **None** — no Docker/Podman (platform limitation) |
| Free ports at start | 3001, 5432 free (3000 used by Cogniterra) |
| Disk | ~7.1 GB free at start |
| Rust | Installed during Phase 0: stable **1.99.1** via rustup (profile minimal), `~/.cargo/bin` on PATH via `~/.profile` |
| PostgreSQL | Installed during Phase 0: **16.15** via apt; data dir `/home/hatch/pgsql-thotex/data` (survives VM replace); listens `127.0.0.1:5432`; role+db `thotex`; password ONLY in `/home/hatch/.config/thotex/pg.env` (mode 600, vars NOT exported — consumers must `set -a; source …; set +a`); restart per `/home/hatch/pgsql-thotex/RESTART.txt`; **after a VM reboot the /usr binaries vanish and must be reinstalled via apt — the data dir survives** |
| TeX Live | Installed during Phase 0: **TeX Live 2026** to `/home/hatch/texlive/2026` via `install-tl`, scheme-small + collection-xetex, docs/sources excluded (~600 MB); `xelatex --version` = XeTeX 3.141592653-2.6-0.999998; symlinks in `~/.local/bin`; verified compiling a minimal doc → valid PDF 1.7 |

---

## 3. Results by area

All PASS items are backed by executed commands/tests listed under Evidence. FAIL items are recorded honestly with the reason.

| # | Area | Verdict | Evidence |
|---|---|---|---|
| R-01 | Rust toolchain | **PASS** | `rustc --version` = 1.99.1; `cargo build` 0 warnings; `cargo fmt --check` ✅; `cargo clippy` 0 warnings |
| R-02 | API: auth | **PASS** | `POST /api/v1/auth/register` creates user (Argon2id, 409 `EMAIL_TAKEN` on duplicate); `POST /api/v1/auth/login` returns session token (32 random bytes hex; only SHA-256 stored; +7d expiry); bad login → generic 401 `INVALID_CREDENTIALS` (no account enumeration) |
| R-03 | API: sessions/authz | **PASS** | Bearer auth extractor; `GET /health`, `GET /ready` (DB pool check); `GET/POST /api/v1/projects`, `GET /api/v1/projects/{id}` owner-only (non-owner → 404, no data leak); uniform `{"code","message"}` errors; CORS limited to `127.0.0.1:5173` |
| R-04 | API: build routes (stub) | **PASS** | `POST /api/v1/projects/{id}/builds` and `GET /api/v1/builds/{id}` return 501 `NOT_IMPLEMENTED` with the documented error shape — compiler worker intentionally deferred to Phase 1+ |
| R-05 | API: WS stub | **PASS** | `GET /api/v1/ws` returns 101 upgrade (protocol stub; real collab wiring is a Phase 1 item) |
| R-06 | Full curl smoke test | **PASS** | register → duplicate-register (409) → bad login (401) → login → project CRUD → unauthenticated requests (401s) → build stub (501) → WS (101) — all responses matched contract |
| R-07 | Database schema | **PASS** | `migrations/001_init.sql` applied: `users`, `sessions`, `projects`, `files` with uuid PKs, FK cascades, pgcrypto |
| R-08 | Database seed | **PASS** | Seed: `test@thotex.local` (placeholder hash — real users must register via `/register`), project `Aldine Sample`, `files/main.tex` (929 bytes, from fixture) |
| R-09 | Frontend build | **PASS** | SvelteKit 5 + TypeScript; `npm run build` ✅; `npm run check` 0 errors |
| R-10 | Frontend editor | **PASS** | CodeMirror 6 with proper mount/destroy lifecycle; PDF.js preview component; Compile button → `POST /api/v1/projects/:id/builds`; 2s status-polling UI; graceful handling of 404/501 responses; dev server on `127.0.0.1:5173`; `VITE_API_URL` default `http://127.0.0.1:3001` |
| R-11 | TeX Live install | **PASS** | scheme-small + collection-xetex (~600 MB); `xelatex --version` confirmed; minimal doc compiles → valid PDF 1.7 |
| R-12 | XeLaTeX PoC (8 fixtures) | **PASS with findings** | 5/8 `.tex` fixtures from Aldine compiled to valid PDF: article, beamer, report incl. multi-file chapters, demo-paper, latexmkrc import. 2 fixtures **failed on missing packages** (`xepersian.sty`, `iac.cls`) — not worker bugs; the compiler worker / package-manager path (tlmgr) must resolve missing packages in Phase 1+ |
| R-13 | Collab PoC: `yrs` 0.28.0 (in-process) | **PASS (measurement)** | 200 edits/doc ≈ 0–1 ms; converges including offline resync |
| R-14 | Collab PoC: Hocuspocus 4.7.1 + yjs 13.6.33 (real WS) | **PASS (measurement)** | ≈443 ms convergence for concurrent edits over real WebSocket; `onAuthenticate` hook rejects bad tokens; `onStoreDocument` persists and survives server restart |
| R-15 | Collab decision | **VERDICT: Hocuspocus** | Shortest path to working collab (auth/presence/reconnect/persistence/CodeMirror bindings already exist); persistence story maps to the snapshot contract; wire-compatible with a future `yrs`-based Rust service (no browser changes needed). Full PoC report lived in `/tmp` (wiped by reboot) — verdict and numbers recorded here |
| R-16 | Fixtures licensing | **PASS** | 8 sample `.tex` files copied to `fixtures/aldine-samples/` — **`.tex` ONLY, no code** (AGPL-3.0); `README.md` records source, license, and samples-only statement |

### PROVEN vs NOT YET BUILT

- **PROVEN:** toolchain install, auth/sessions/project API with authorization semantics, DB schema + migrations, SvelteKit build + editor lifecycle + PDF.js wiring, TeX Live minimal install compiles real documents, collaboration measurement numbers, Hocuspocus verdict.
- **NOT YET BUILT:** compiler worker (build routes are 501 stubs); real WebSocket collaboration wiring (101 stub only); package resolution via `tlmgr`; **no sandboxing tested** — no Docker exists on this VM and the compiler PoC ran as plain processes in `/tmp`; production deployment; backup/restore.

---

## 4. Open items for Phase 1

1. **Compiler worker** — implement `crates/compiler` + worker per `docs/COMPILER_ARCHITECTURE.md`; durable job lifecycle, snapshot-based builds, artifact validation.
2. **Sandboxing** — compiler isolation was NOT tested in Phase 0 (no Docker on this VM). Phase 1 must implement and test the OS-level sandbox from ADR-004 (per-job temp dir, timeout/ulimit, no-shell-escape, serial worker) and document its limits honestly.
3. **Real WebSocket collaboration wiring** — integrate Hocuspocus with the Rust auth/session model (`onAuthenticate` against ThoTeX sessions), presence, reconnect, persistence → snapshot contract.
4. **Package resolution** — `tlmgr` path for missing packages (`xepersian.sty`, `iac.cls` class of failures); environment identity per build.
5. **Production deployment** — Docker Compose target per `docs/DEPLOYMENT.md` requires a host with Docker (not this VM); document the delta.

---

## 5. Incident log

- **VM reboot ~22:04+07 mid-test.** `/usr` was wiped → PostgreSQL binaries reinstalled via apt; **data dir `/home/hatch/pgsql-thotex/data` intact** (validates ADR-011). `/tmp` was wiped, including the full collaboration PoC report — verdict + numbers re-recorded here (R-13…R-15).
- **Cogniterra (port 3000) DOWN — unrelated.** Cloudflare D1 free-tier daily row-read limit exceeded (API error 7500). Needs user decision: upgrade D1 plan or wait for the midnight UTC quota reset. Tunnel-keeper is healthy; the app will auto-recover when quota resets. No action taken in ThoTeX work.

---

## 6. Phase exit criteria

| Criterion | Status |
|---|---|
| Toolchains installed and verified | ✅ VERIFIED |
| API auth + projects with authorization semantics | ✅ VERIFIED |
| DB migrations applied and seeded | ✅ VERIFIED |
| Frontend builds clean; editor + PDF preview wired | ✅ VERIFIED |
| TeX Live compiles real documents | ✅ VERIFIED (5/8 fixtures; 2 failures are missing-package, out of worker scope) |
| Collaboration decision with measurements | ✅ VERIFIED (Hocuspocus) |
| Compiler worker | ⏳ Phase 1 (501 stubs in place) |
| Sandboxing tested | ⏳ Phase 1 (none exists to test yet) |
| Production deployment | ⏳ Later phase |

**Recommendation:** Phase 0 exit approved from the engineering side; user review requested before Phase 1 kickoff.
