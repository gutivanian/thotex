# ThoTeX — Phase 1 Validation Report

**Date:** 2026-10-16
**Status:** Phase 1 implementation and validation COMPLETE (compiler worker, builds/files API, IDE frontend, live collaboration wiring); phase exit pending user review
**Repo:** `/home/hatch/workspace/thotex/`
**Related:** `docs/PHASE0_REPORT.md`, `docs/IMPLEMENTATION_PLAN.md`, `docs/DECISIONS.md` (ADR-015, ADR-016), `docs/SECURITY.md`

> This report covers the executed project Phase 1 scope: a real compiler worker,
> real builds/files API, an end-to-end IDE frontend, and live Hocuspocus
> collaboration wiring. It is a vertical slice across plan phases 1–3 (see
> `docs/IMPLEMENTATION_PLAN.md` for the per-item mapping). User decision:
> **no Docker** — OS-level sandboxing accepted for this VM.

---

## 1. Scope

Phase 1 delivers, on top of the Phase 0 foundation:

1. A real compiler worker (separate process, snapshot-based XeLaTeX builds).
2. A real builds/files HTTP API (replacing the Phase 0 `501` stubs).
3. An end-to-end IDE frontend (login → projects → editor → compile → PDF preview).
4. Live collaboration wiring (Hocuspocus service + frontend "Go live" toggle + PG persistence).

Out of scope for Phase 1: container-grade sandboxing (no Docker on this VM),
workspaces/roles, Git GUI, package manager, presence UI, artifact retention
policy, multi-instance scaling.

---

## 2. Results by area

All PASS items are backed by executed commands/tests. FAIL items are recorded
honestly.

| # | Area | Verdict | Evidence |
|---|---|---|---|
| R-01 | Migration `002_builds.sql` | **PASS** | `builds` table applied: uuid PK, `project_id` FK cascade, `status` CHECK over 8 states (`QUEUED/PREPARING/RUNNING/SUCCEEDED/FAILED/TIMED_OUT/CANCEL_REQUESTED/CANCELLED`), engine, root_file, log, error_code, artifact_path, `source_hash` (sha256), attempts, created_at/started_at/completed_at; indexes `(project_id,created_at DESC)`, `(status,created_at)` |
| R-02 | `crates/common` path validation | **PASS** | `validate_relative_path` shared by API + worker identically; rejects absolute paths, `..`, backslashes, NUL; **7 unit tests pass** |
| R-03 | Builds API | **PASS** | `POST /api/v1/projects/{id}/builds` → `201 {"data":{"build_id","status"}}` (engine allowlist exactly `xelatex`, atomic max-2-active guard → `429`); `GET …/builds` → newest-first history (NEW); `GET /api/v1/builds/{id}` → full DTO incl. log tail; `GET /builds/{id}/artifact` → `application/pdf` inline, `404` unless `SUCCEEDED`; `POST /builds/{id}/cancel` → idempotent (`QUEUED→CANCELLED`, `RUNNING→CANCEL_REQUESTED`). All owner-only (non-owner → `404`) |
| R-04 | Files API (`files.rs`) | **PASS** | list / `content?path=` / `PUT` upsert / `DELETE?path=`; owner-only; 1 MiB content cap; 50 files/project cap; same shared path validator |
| R-05 | Compiler worker | **PASS** | `crates/worker` (`thotex-worker`, separate process): startup crash recovery (stuck jobs requeued once, then `FAILED`/`WORKER_CRASH`), `SELECT … FOR UPDATE SKIP LOCKED` claim, DB snapshot → `.build-work/<id>/{src,out}`, sha256 `source_hash`, `xelatex` via explicit argv (no shell, own process group), 120 s timeout → `TIMED_OUT`, 500 ms cancel poll → `CANCELLED`, missing-package detection → `MISSING_PACKAGE`, PDF validation (`%PDF` magic, <50 MiB) → `artifacts/<id>/output.pdf` → `SUCCEEDED` |
| R-06 | Compiler runs as unprivileged user | **PASS** | Runs as `nobody` via `setpriv`; env scrubbed (no secrets/proxy/`DATABASE_URL`); job-local `TEXMFVAR`; direct TeX Live binary path (world-readable). See §4 for what this does **not** cover |
| R-07 | Frontend IDE | **PASS** | `/login` (login/register, token in localStorage), `/projects` (list+create), `/projects/[id]` IDE: `FileTree`, `LatexEditor` (Ctrl+S, dirty indicator, `extraExtensions`/`onViewReady` collab hook), compile pane (2 s polling + cancel), diagnostics panel (`error_code` + log), `PdfViewer` via blob URL, build history. `svelte-check` 0 errors, `npm run build` ✅ |
| R-08 | Collaboration service | **PASS** | `services/collab` (Hocuspocus 4.7.1) on `127.0.0.1:1234`; docName `<projectId>:<path>` validated server-side; `onAuthenticate` = sha256(token) → `sessions` (unexpired) → `projects.owner_id` (owner-only); canonical `Y.Text "content"`; `onLoadDocument` seeds from `files.content` once; `onStoreDocument` (debounced 2 s/10 s) upserts `files` — the snapshot contract the worker reads |
| R-09 | Collaboration verification | **PASS** | 8/8 auth matrix (valid/attacker/forged-docName cases), 2-client convergence, restart recovery from PG, no row created on empty connect |
| R-10 | Frontend collab toggle | **PASS** | `apps/web/src/lib/collab/collab.ts` + additive **"Go live"** toggle in the editor; `npm run build` + `npm run check` pass |
| R-11 | E2E integration (8 checks) | **PASS** | register → build → PDF (19,113 bytes, `%PDF` magic); collab edit → persisted to PG → rebuilt PDF contains the new title (verified via `pdftotext`); cross-user `404`s; attacker collab token rejected; `../x.tex` → `400`; infinite-loop tex → `TIMED_OUT` @~122 s; cancel → `CANCELLED`. Cleanup done; seed intact |

### PROVEN vs NOT YET BUILT

- **PROVEN:** DB-backed build queue with crash recovery; snapshot-based XeLaTeX
  builds with timeout/cancel/missing-package handling; owner-only builds/files
  API with path-traversal rejection; unprivileged compiler execution with
  scrubbed env; live Yjs collaboration with token auth and PG persistence;
  end-to-end edit → build → PDF flow including a collab-edit round-trip.
- **NOT YET BUILT:** container-grade compiler sandbox; workspaces/roles;
  Git GUI; package manager; presence UI; artifact retention/quota; rate
  limiting; multi-instance scaling; rename/delete lifecycle wiring for live
  collab documents; collab store retry.

---

## 3. Known contract inconsistency (recorded, not hidden)

`POST /api/v1/projects` returns the project DTO **directly**, without the
`{"data": …}` envelope used by every other success response. This is a known
inconsistency — flagged for normalization in Phase 2 (see §6). The frontend
client handles it explicitly.

---

## 4. Honest limitations — sandboxing

The user explicitly accepted "no Docker" for this environment. The worker's
OS-level sandbox (`nobody` via `setpriv`, explicit argv, own process group,
env scrub, per-job dirs, serial execution) is what runs here. It does **not**
provide:

- network-namespace isolation,
- cgroup memory/CPU quotas (only the 120 s wall-clock kill),
- seccomp / read-only rootfs.

The compiler can read world-readable host files and consume CPU/RAM until the
timeout fires. **Production MUST use the container sandbox per
`docs/SECURITY.md`.** The single swap-in point is `spawn_compiler` in
`crates/worker/src/job.rs` (line ~282). Recorded as ADR-015.

---

## 5. Other honest limitations

- **Owner-only everything.** Projects, files, builds, artifacts, and
  collaboration all check `projects.owner_id`. No workspaces, no sharing
  roles, no viewer/editor distinction (ADR-016; plan §1.4 deferred).
- **Collab revocation gap:** a revoked/deleted session token does not kill an
  already-established WebSocket until it reconnects (re-auth happens on
  reconnect only).
- **Collab durability window:** edits sync immediately but reach PG on a
  ≤10 s debounce; a crash inside the window can lose trailing edits; a failed
  `onStoreDocument` (PG down) keeps edits in memory with no retry queue.
- **No presence UI** (cursors/avatars) — awareness channel exists, not rendered.
- **No artifact retention policy** — artifacts retained indefinitely; no quota.
- **No rate limiting** yet on auth or build endpoints.
- **Rename/delete vs live docs:** renaming a file in the explorer does not
  migrate the live Yjs document; concurrent rename+edit is untested.
- **Frontend stores the session token in `localStorage`** (accepted for this
  dev phase; HttpOnly-cookie migration is a later hardening item).
- Single-instance worker and collab service; no horizontal-scaling story yet.
- `latexmk` not used — the worker runs `xelatex` directly (single pass).

---

## 6. Open items for Phase 2

1. **Production sandbox** — swap `spawn_compiler` to container execution;
   add cgroup quotas, netns isolation, read-only rootfs; run the security
   test suite from `docs/COMPILER_ARCHITECTURE.md` §20 in an isolated env.
2. **Sharing model** — workspaces + roles (owner/admin/editor/viewer) per
   plan §1.4/§6; collab auth against membership; revocation kills live sockets.
3. **Artifact retention & quotas** — retention policy, per-user/project
   quotas, cleanup job, cleanup of orphaned `artifacts/` dirs.
4. **API contract normalization** — fix the `POST /projects` envelope
   inconsistency; consider OpenAPI spec generation (§19.5 of `docs/API.md`).
5. **Presence UI** — render awareness (cursors, avatars) in `LatexEditor`.
6. **Collab durability** — store retry queue / write-ahead handling for
   failed `onStoreDocument`; file rename/delete lifecycle with live docs.
7. **Rate limiting** — auth endpoints, build submission, collab message rates.
8. **Git GUI** (plan Phase 4) and **package manager** (plan Phase 5) remain
   NOT_STARTED.
9. **Session token storage** — evaluate HttpOnly cookie migration.
10. **Worker health checks** — `/health` on the worker; operator supervision.

---

## 7. Phase exit criteria

| Criterion | Status |
|---|---|---|
| Real compiler worker (separate process, snapshot builds) | ✅ VERIFIED |
| Builds/files API with owner-only authorization | ✅ VERIFIED |
| IDE frontend: login → project → edit → compile → PDF | ✅ VERIFIED |
| Live collaboration wired with auth + persistence | ✅ VERIFIED (owner-only) |
| E2E integration incl. collab-edit round-trip | ✅ VERIFIED (8/8) |
| Container-grade sandboxing | ⏳ Phase 2 (OS-level only here; user accepted no-Docker) |
| Workspaces/roles | ⏳ Phase 2 |
| Git GUI / package manager | ⏳ Phases 4/5 |

> **Deployment note (added after the report was written):** the API is publicly
> reachable at `https://thotex.gutivanian.id` (Cloudflare dashboard-managed
> tunnel → `localhost:3001`; `/health` verified OK). `thotex-api` and
> `thotex-worker` were started manually (pidfiles/logs in the repo root) and
> are **not** supervised — they die on VM reboot and need manual restart
> (PostgreSQL must be up first). Frontend (5173) and collab service (1234)
> are not publicly exposed. Added to the Phase 2 queue in
> `docs/IMPLEMENTATION_PLAN.md` §6.

**Recommendation:** Phase 1 exit approved from the engineering side; user
review requested before Phase 2 kickoff.
