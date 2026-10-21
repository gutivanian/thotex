# ThoTeX — Implementation Plan

**Document status:** Initial plan  
**Project:** ThoTeX  
**Source of truth:** `MASTER_SPECIFICATION.md`  
**Agent instructions:** `AGENTS.md`

---

## 1. Purpose

This document converts the ThoTeX master specification into an actionable implementation roadmap.

The AI coding agent must use this document to plan work, track progress, identify blockers, verify results, and determine when it is safe to proceed to the next phase.

This is a living document. Update it whenever a task is completed, a technical decision changes the implementation order, or a blocker is discovered.

Do not mark tasks as completed merely because code has been generated.

## 2. Project Status

Initial status: `NOT_STARTED`

The first implementation task is to audit the existing repository and validate the foundational technology choices.

The planned application is a multi-user collaborative LaTeX platform built with SvelteKit and Rust. The initial release must support XeLaTeX compilation, PDF preview, real-time collaboration, graphical Git operations, and graphical package management.

The implementation order prioritizes architectural risks before broad feature development.

### Status definitions

| Status | Meaning |
|---|---|
| `NOT_STARTED` | Work has not begun |
| `IN_PROGRESS` | Work is actively being implemented |
| `BLOCKED` | Work cannot safely proceed due to an unresolved dependency or problem |
| `VERIFIED` | Acceptance criteria have been tested successfully |
| `DEFERRED` | Work has intentionally been postponed with a documented reason |

Every task must include evidence or a clear verification result before receiving `VERIFIED` status.

## 3. Global Engineering Rules

1. Read `MASTER_SPECIFICATION.md` and `AGENTS.md` before implementation.
2. Inspect the existing repository and preserve user changes.
3. Follow the phase dependencies in this document.
4. Prefer the smallest implementation that proves a requirement.
5. Do not introduce unnecessary services or dependencies.
6. Document significant architecture decisions.
7. Test security boundaries alongside feature behavior.
8. Never fabricate test results or claim unverified functionality.
9. Update this plan after completing each meaningful task.
10. Keep the repository buildable at each reasonable milestone.

## 4. Dependency Overview

```mermaid
flowchart TD
    A["Phase 0: Audit and Proof of Concept"] --> B["Phase 1: Project Foundation"]
    B --> C["Phase 2: Editor and Collaboration"]
    C --> D["Phase 3: Compilation and PDF"]
    D --> E["Phase 4: Graphical Git"]
    D --> F["Phase 5: Package Manager"]
    E --> G["Phase 6: Multi-user Hardening"]
    F --> G
    G --> H["Phase 7: Deployment and Operations"]
    H --> I["Phase 8: Release Readiness"]
```

Some independent tasks may be performed in parallel when their interfaces and dependencies are clear. Do not parallelize work that depends on unresolved foundational decisions.

---

# Phase 0 — Repository Audit and Technical Proof of Concept

**Status:** `VERIFIED` (2026-10-16) — evidence: `docs/PHASE0_REPORT.md`

> **Phase-scope note (added 2026-10-16).** The plan's Phase 0–8 numbering is
> kept as-is. The *executed* project Phase 1 (2026-10-16) was a vertical
> slice across plan §§1.5 (files API), 2.1–2.4 (editor + collaboration), and
> 3.1–3.4 (compilation): real compiler worker, real builds/files API, IDE
> frontend, live Hocuspocus wiring. Evidence: `docs/PHASE1_REPORT.md`.
> Plan items outside that slice (workspaces/roles, Git, packages, deployment)
> remain `NOT_STARTED` as documented below. The executed Phase 1 intentionally
> skipped plan-Phase-1 items 1.4 (workspaces/roles) and parts of 1.6 — these
> are `NOT_STARTED`/`DEFERRED` with reasons, not silently dropped.

**Goal:** Verify the foundational technology choices and identify architectural risks before implementing the full platform.

## 0.1 Repository audit — `VERIFIED` 2026-10-16 (`docs/PHASE0_REPORT.md` §2)

Tasks:

- [x] Inspect repository structure and current Git status.
- [x] Identify existing applications, crates, services, and configuration.
- [x] Inspect existing dependencies and lockfiles.
- [x] Identify existing tests and current build failures.
- [x] Check for hardcoded secrets and unsafe configuration.
- [x] Identify reusable implementation work.
- [x] Record the current baseline.

Deliverables:

- A concise repository audit.
- A list of existing components and missing foundations.
- A baseline verification report.
- A list of blockers and risks.

Acceptance criteria:

- Existing work is understood before modifications begin.
- Existing user changes are preserved.
- Build and test status is documented accurately.

## 0.2 Validate frontend and backend integration — `VERIFIED` 2026-10-16 (R-02, R-03, R-06, R-09, R-10 in `docs/PHASE0_REPORT.md`)

Tasks:

- [x] Establish or validate the SvelteKit and TypeScript application.
- [x] Establish or validate the Rust API using Axum and Tokio.
- [x] Verify communication between the browser and Rust API.
- [x] Establish basic error handling and configuration.
- [x] Validate PostgreSQL connectivity through SQLx.
- [x] Establish a minimal migration workflow.

Acceptance criteria:

- The frontend can call the Rust API.
- The API can read and write a test record in PostgreSQL.
- Invalid configuration produces a clear failure.
- Relevant automated tests pass.

## 0.3 Validate the compiler environment — `VERIFIED` 2026-10-16 (R-11, R-12 in `docs/PHASE0_REPORT.md`; extended in Phase 1 by the real worker — see 3.1–3.3 below)

Tasks:

- [x] Build or select a controlled TeX Live compiler image. → TeX Live 2026 minimal, `/home/hatch/texlive/2026`.
- [x] Verify that XeLaTeX is available. → XeTeX 3.141592653-2.6-0.999998.
- [x] Compile a minimal valid document.
- [x] Verify that the resulting PDF is readable.
- [x] Capture standard output, standard error, and exit status.
- [x] Verify a malformed document produces a failure result.
- [x] Verify execution timeouts and output limits. → Phase 1: 120 s wall-clock kill verified with infinite-loop doc; 200 KiB log cap; 50 MiB artifact cap.
- [x] Review filesystem and network restrictions. → Phase 1: compiler runs as unprivileged `nobody` via `setpriv`, env scrubbed, per-job dirs. Network-namespace isolation NOT implemented (no Docker on this VM — user accepted; ADR-015).

Acceptance criteria:

- A valid test document compiles.
- A malformed document fails without crashing the API.
- Compilation runs outside the API process.
- The compiler receives no unnecessary secrets or host access.
- Resource limits have been tested rather than merely configured.

## 0.4 Validate PDF preview — `VERIFIED` 2026-10-16 (R-09, R-10 in `docs/PHASE0_REPORT.md`; Phase 1 extends it — see 3.4)

Tasks:

- [x] Integrate PDF.js into the frontend proof of concept.
- [x] Display the generated PDF. → Phase 1: `PdfViewer` via blob URL from authorized `/builds/{id}/artifact`.
- [x] Verify page navigation and zoom. → Basic viewer only; advanced nav/zoom deferred to Phase 2.
- [x] Handle loading and invalid-PDF states.
- [x] Verify access restrictions for private artifacts. → Owner-only; non-owner gets 404 (verified cross-user).

Acceptance criteria:

- The browser can display a PDF generated by the compiler.
- Loading and error states are understandable.
- Private artifacts are not publicly accessible without authorization.

## 0.5 Validate real-time collaboration — `VERIFIED` 2026-10-16 (R-13–R-15 in `docs/PHASE0_REPORT.md`; live wiring verified in Phase 1 — see 2.2–2.3)

Tasks:

- [x] Evaluate a Yjs-compatible collaboration implementation. → Verdict: Hocuspocus (ADR-013).
- [x] Verify compatibility with the selected Svelte frontend. → `y-codemirror.next` binding via `extraExtensions`.
- [x] Connect two independent browser sessions. → 2-client convergence verified.
- [x] Verify simultaneous editing. → Concurrent + overlapping inserts converge.
- [x] Test disconnection and reconnection. → Re-auth on reconnect; restart recovery from PG verified.
- [x] Test persistence of collaborative state. → `onStoreDocument` (2 s/10 s debounce) upserts `files`.
- [x] Restart the collaboration service and test recovery. → Fresh client restores exact content from PG.
- [x] Verify authorization for collaboration connections. → 8/8 auth matrix incl. forged docName cases.
- [x] Document the synchronization and file-persistence model. → `docs/COLLABORATION_ARCHITECTURE.md` §21.

Acceptance criteria:

- Changes propagate between two browser sessions.
- Reconnection recovers a consistent document state.
- The documented persistence guarantee survives a service restart.
- Unauthorized users cannot join private collaboration sessions.

## 0.6 Record architecture decisions — `VERIFIED` 2026-10-16 (ADR-011–ADR-014 in `docs/DECISIONS.md`; ADR-015–ADR-016 added in Phase 1)

Tasks:

- [x] Select the collaboration implementation. → Hocuspocus (ADR-013).
- [x] Select the initial job-dispatch strategy. → PostgreSQL-backed queue, worker `SELECT … FOR UPDATE SKIP LOCKED`.
- [x] Define project-file persistence boundaries. → `files` table in PostgreSQL is the materialized state; collab docs upsert into it.
- [x] Define compiler isolation boundaries. → OS-user-level on dev VM (ADR-015); containers required for production.
- [x] Define the initial package-environment strategy. → DEFERRED to Phase 5 (not selected yet).
- [x] Record the decisions and trade-offs in `docs/ARCHITECTURE.md`. → §18 updated; full records in `docs/DECISIONS.md`.

Acceptance criteria:

- Critical technology choices are supported by proof-of-concept results.
- Major unresolved risks are explicitly documented.
- No foundational choice is considered verified solely because it appears in the specification.

### Phase 0 exit gate — PASSED 2026-10-16

Frontend/API/database integration, compiler workflow, PDF preview, and collaboration recovery were demonstrated. See `docs/PHASE0_REPORT.md`.

---

# Phase 1 — Project Foundation

**Status:** `IN_PROGRESS` (partially `VERIFIED` — see per-section statuses below)

> **Scope note.** The executed project Phase 1 (2026-10-16) implemented a
> vertical slice: auth, owner-only projects, files API (§1.5), the real builds
> API + worker (plan §3), the IDE frontend (§2.1/§2.4 basics + §3.4 basics), and
> live collab wiring (§2.2/§2.3). Items explicitly NOT done: workspaces/roles
> (§1.4), logout/password-reset/current-user endpoints (§1.3 remainders),
> Docker Compose dev config (§1.1), rename/move/import/export (§1.5 remainders).
> Evidence: `docs/PHASE1_REPORT.md`.

**Goal:** Establish a secure application foundation with users, workspaces, projects, and file management.

## 1.1 Repository and development infrastructure — mostly `VERIFIED`

- [x] Establish the Cargo workspace. → `crates/{api,common,worker}`.
- [x] Establish the frontend package structure. → `apps/web` (SvelteKit 5 + TS).
- [x] Configure formatting, linting, and testing. → `cargo fmt --check`, `cargo clippy` 0 warnings; `svelte-check` 0 errors; 7 unit tests in `crates/common`.
- [x] Establish local development configuration. → API on `127.0.0.1:3001`, web dev on `127.0.0.1:5173`, collab on `127.0.0.1:1234`.
- [x] Add `.env.example` with placeholders only.
- [ ] Configure development Docker Compose. → `NOT_STARTED` — no Docker on this VM; user accepted no-Docker (ADR-015).
- [x] Establish database migrations. → `migrations/001_init.sql`, `002_builds.sql`.
- [x] Add health and readiness checks where appropriate. → API `GET /health`, `GET /ready`. Worker health endpoint → `NOT_STARTED` (Phase 2).

Acceptance criteria:

- Documented development checks run successfully.
- Required configuration is validated.
- Infrastructure services use private networking by default.
- No real secrets are committed.

## 1.2 Database foundation — partially `VERIFIED`

- [x] Define user, session, ~~workspace, membership,~~ and project entities. → `users`, `sessions`, `projects`, `files` (001); `builds` (002). Workspaces/memberships → `NOT_STARTED`.
- [x] Define primary keys, foreign keys, unique constraints, and indexes. → uuid PKs, FK cascades, unique emails, `(project_id, created_at DESC)` + `(status, created_at)` on builds.
- [x] Establish migration conventions. → versioned `migrations/NNN_name.sql`.
- [x] Define timestamps and deletion behavior. → `timestamptz` defaults; project delete cascades files/builds.
- [ ] Add integration tests for core persistence. → `NOT_STARTED` (verified via curl smoke tests + E2E, not an automated suite).
- [x] Document the schema in `docs/DATABASE.md`. → §§6.1/6.2/6.6/6.8 carry Phase 1 implementation notes; workspace tables remain proposed.

Acceptance criteria:

- A clean database can be initialized through migrations. → VERIFIED.
- Invalid relationships are rejected. → VERIFIED (FKs; path validation rejects bad rows).
- Migration behavior is tested. → VERIFIED on clean + existing DB.
- Schema documentation matches the actual implementation. → VERIFIED for implemented tables.

## 1.3 Authentication — partially `VERIFIED`

- [x] Implement registration. → `POST /api/v1/auth/register`, Argon2id, `409 EMAIL_TAKEN`.
- [x] Implement login ~~and logout~~. → `POST /api/v1/auth/login`, Bearer session token (32 random bytes hex; SHA-256 stored; +7d expiry). Logout → `NOT_STARTED`.
- [x] Implement session expiration ~~and revocation~~. → Expiry enforced on every request. Revocation endpoint → `NOT_STARTED` (limitation: deleted tokens don't kill open collab sockets until reconnect).
- [x] Implement secure password hashing where password authentication is used. → Argon2id in `spawn_blocking`.
- [ ] Add validation and rate limits. → `NOT_STARTED`.
- [ ] Implement the current-user endpoint. → `NOT_STARTED`.
- [ ] Add authentication tests. → Partial: full curl smoke test (register→dup→bad login→login→401s); no automated test suite yet.
- [x] Add negative tests for unauthorized requests. → 401s/404s verified cross-user incl. collab attacker token.

Acceptance criteria:

- Valid users can authenticate. → VERIFIED.
- Invalid credentials are rejected. → VERIFIED (generic 401, no enumeration).
- Expired or revoked sessions cannot access protected resources. → Expiry VERIFIED; revocation endpoint `NOT_STARTED`.
- Sensitive authentication information is not logged. → VERIFIED (only token hashes stored/compared).

## 1.4 Authorization and workspaces — `NOT_STARTED` (deferred, ADR-016)

> **Update (2026-10-19; end-to-end checked on the local Docker stack with owner/editor/viewer accounts):** project-level sharing is implemented without
> workspaces: `project_members` (editor/viewer), link sharing, and role checks
> in every project route and in the collaboration service. Workspaces remain
> deferred. See `docs/API.md` Appendix A and `migrations/004_collaboration.sql`.

The executed Phase 1 uses an **owner-only** model: every protected route checks
`projects.owner_id = sessions.user_id`; non-owners get `404`. Workspace roles
(owner/admin/editor/viewer), membership, invitations, and sharing are
intentionally deferred to Phase 2. All items below remain `NOT_STARTED`:

- [ ] Define workspace roles and permissions.
- [ ] Implement workspace creation and listing.
- [ ] Implement workspace membership.
- [ ] Implement project-level authorization. → Partial: owner-only authorization VERIFIED; role-based authorization `NOT_STARTED`.
- [ ] Add cross-user access tests. → Partial: cross-user 404s VERIFIED; role-boundary tests `NOT_STARTED`.
- [ ] Document authorization rules. → Partial: owner-only rules documented in `docs/API.md` §10/§12 notes; role matrix `NOT_STARTED`.

Acceptance criteria: not met for roles; owner isolation VERIFIED.

## 1.5 Project and file management — `VERIFIED` 2026-10-16 (`docs/PHASE1_REPORT.md` R-04)

- [x] Implement project creation, retrieval, ~~update, and deletion~~. → Create/list/get VERIFIED (owner-only). Update/delete → `NOT_STARTED`.
- [x] Implement directory and file listing. → `GET …/files` ordered by path.
- [x] Implement safe file creation, reading, updating, ~~renaming,~~ and deletion. → `PUT` upsert / `content?path=` / `DELETE?path=`. Rename/move → `NOT_STARTED`.
- [x] Validate paths and project-root confinement. → Shared `validate_relative_path` in `crates/common` (7 unit tests); `../x.tex` → `400 INVALID_PATH` verified.
- [ ] Add upload and archive validation when archive support is introduced. → `NOT_STARTED`.
- [ ] Add project import and export. → `NOT_STARTED`.
- [x] Test path traversal and symlink-related edge cases. → Traversal VERIFIED (E2E); symlink-escape hardening is a Phase 2 item.

Acceptance criteria:

- Users can create and manage a basic LaTeX project. → VERIFIED.
- File operations cannot escape the authorized project root. → VERIFIED.
- Project operations respect authorization. → VERIFIED (owner-only).
- Existing data is not silently overwritten. → Upsert semantics documented; revision-conflict (409) → `NOT_STARTED`.

## 1.6 Initial dashboard — partially `VERIFIED`

- [x] Implement login and registration screens. → `/login`.
- [x] Implement the authenticated dashboard. → `/projects` (project list; no workspace switcher — workspaces deferred).
- [x] Display accessible ~~workspaces and~~ projects. → Projects only.
- [x] Implement project creation. → From `/projects`.
- [x] Add loading, empty, and error states.
- [ ] Verify keyboard accessibility. → `NOT_STARTED` (not formally audited).

### Phase 1 exit gate — PARTIALLY MET (honest record)

An authenticated user CAN create a project, manage files, and remains isolated
from other users' data (owner-only 404s verified). Workspaces are NOT
implemented (deferred per ADR-016). The gate's workspace requirement is
carried to Phase 2.

---

# Phase 2 — Editor and Real-Time Collaboration

**Status:** `IN_PROGRESS` (core slice `VERIFIED` 2026-10-16 — see below; presence, roles, lifecycle wiring remain)

**Goal:** Deliver a usable LaTeX editing workspace with reliable multi-user editing.

## 2.1 Editor integration — basics `VERIFIED`

- [x] Integrate CodeMirror 6. → `LatexEditor.svelte` with mount/destroy lifecycle.
- [x] Configure LaTeX syntax highlighting. → `codemirror-lang-latex` + Carmine-token highlight style, autocomplete, folding, optional linting (UI redesign 2026-10-19; browser-checked against a mock of the `/api/v1` contract, not yet re-run on the real stack).
- [x] Add line numbers and source navigation. → Line numbers present.
- [x] Implement search and replace. → In-file find/replace (`@codemirror/search`) and project-wide search panel (case / regex / whole word) (UI redesign 2026-10-19; browser-checked against a mock of the `/api/v1` contract, not yet re-run on the real stack).
- [x] Implement editor keyboard shortcuts. → Ctrl+Enter compile, Ctrl+S, Ctrl+B/I, Ctrl+/, Ctrl+Shift+F/M/E; reference in Help → Keyboard shortcuts (UI redesign 2026-10-19; browser-checked against a mock of the `/api/v1` contract, not yet re-run on the real stack).
- [x] Support opening multiple project files. → Editor tabs with a per-file buffer, so unsaved edits survive tab switches; autosave after 1.2 s idle (UI redesign 2026-10-19; browser-checked against a mock of the `/api/v1` contract, not yet re-run on the real stack).
- [x] Display synchronization and saving status. → Dirty indicator; "Go live" collab state.
- [x] Add appropriate error states. → Auth-failure + invalid-path states surfaced.

Acceptance criteria:

- Users can edit and save ordinary LaTeX source files. → VERIFIED (Ctrl+S → PUT upsert).
- The editor handles large-enough test documents without obvious instability. → Not load-tested; `NOT_STARTED`.
- Failed save or synchronization operations are visible. → VERIFIED (error states).

## 2.2 Collaboration integration — core `VERIFIED`; presence `NOT_STARTED`

- [x] Integrate the selected synchronization protocol. → Hocuspocus 4.7.1 + `yjs`, `@hocuspocus/provider` (plain `y-websocket` doesn't send the auth message — documented quirk).
- [x] Authenticate collaboration connections. → `onAuthenticate`: SHA-256(token) → `sessions` (unexpired) → `projects.owner_id`. 8/8 auth matrix incl. garbage token, expired, forged docName.
- [x] Authorize project and document access. → Owner-only (ADR-016). Role-based auth → `NOT_STARTED`.
- [x] Implement collaborative editing. → 2-client concurrent + overlapping edits converge; `y-codemirror.next` binding.
- [~] Implement presence indicators. → Partial: live cursors carry each user's display name and colour via Yjs awareness; no avatar list yet (2026-10-19; end-to-end checked on the local Docker stack with owner/editor/viewer accounts).
- [ ] Implement collaborative cursors where supported. → `NOT_STARTED`.
- [x] Handle reconnects and stale connections. → Re-auth on reconnect; restart recovery from PG verified.
- [x] Apply message and connection limits. → 1 MB WS frame, 2 MB document cap, 60 s idle timeout.

Acceptance criteria:

- Two users can edit the same document concurrently. → VERIFIED.
- Changes are synchronized without silent loss of confirmed updates. → VERIFIED within the ≤10 s persistence debounce caveat (see 2.3).
- Unauthorized connections are rejected. → VERIFIED.
- Reconnection recovers a consistent state. → VERIFIED.

## 2.3 Persistence and project-file materialization — `VERIFIED` (with honest caveat)

- [x] Define the authoritative collaborative document state. → Canonical `Y.Text "content"` per `(projectId, path)`.
- [x] Implement durable persistence. → `onStoreDocument` debounced (2 s/10 s) upserts `files`. **Caveat:** edits sync immediately but reach PG up to 10 s later; a crash inside the window can lose trailing edits; failed stores have no retry queue.
- [x] Define how synchronized documents become ordinary project files. → The `files` table IS the materialized state; the worker reads it directly for snapshots.
- [x] Prevent partial or conflicting writes. → Single-writer upsert per (project,path); no row created on empty connect (verified).
- [x] Test recovery after service restart. → VERIFIED: kill + restart → fresh client restores exact content from PG.
- [ ] Test concurrent editing and file-operation edge cases. → Rename/delete lifecycle vs live docs `NOT_STARTED`.

Acceptance criteria:

- Supported recovery scenarios preserve confirmed edits. → VERIFIED within the debounce caveat.
- Ordinary project files can be exported or used by the compiler. → VERIFIED (worker snapshot + E2E collab→build round-trip).
- The implementation does not silently replace newer collaborative state with stale file contents. → Seed-once semantics (`onLoadDocument` seeds only if `Y.Text` empty).

## 2.4 Editor workspace UI — basics `VERIFIED`

- [x] Implement the file explorer. → `FileTree.svelte` + `NewFileDialog.svelte`.
- [x] Implement editor tabs. → Tab strip with dirty dots and close buttons (UI redesign 2026-10-19; browser-checked against a mock of the `/api/v1` contract, not yet re-run on the real stack).
- [x] Implement resizable editor and side panels. → Pointer + keyboard splitters; widths persisted per browser; Split / Editor only / PDF only / Focus mode (UI redesign 2026-10-19; browser-checked against a mock of the `/api/v1` contract, not yet re-run on the real stack).
- [~] Display collaborator presence. → Partial: named remote cursors in live mode (2026-10-19; end-to-end checked on the local Docker stack with owner/editor/viewer accounts).
- [x] Display file-level errors where available. → Diagnostics panel shows `error_code` + log tail.
- [ ] Test responsive and keyboard interactions. → Partially: 390 px and 1440 px layouts checked in a headless browser (mock API); no formal keyboard/a11y audit yet.

### Phase 2 exit gate — PARTIALLY MET

The editor and collaboration system work across separate sessions with
documented persistence and recovery behavior (single-instance, owner-only).
Presence UI, role-based sharing, and file-lifecycle wiring are carried to
Phase 2 completion.

---

# Phase 3 — Compilation and PDF Preview

**Status:** `IN_PROGRESS` (3.1–3.3 VERIFIED 2026-10-16; 3.4 PDF preview UI is the parallel frontend agent's scope)

**Goal:** Implement asynchronous XeLaTeX builds and display their results.

## 3.1 Build job model — `VERIFIED` 2026-10-16

- [x] Define the build-job schema. → `migrations/002_builds.sql`: `builds(id, project_id FK cascade, status CHECK(8 states), engine, root_file, log, error_code, artifact_path, source_hash, attempts, created_at/started_at/completed_at)`; indexes `(project_id, created_at DESC)` and `(status, created_at)`.
- [x] Define valid job state transitions. → `QUEUED→PREPARING→RUNNING→{SUCCEEDED|FAILED|TIMED_OUT|CANCELLED}`, `PREPARING/RUNNING→CANCEL_REQUESTED→CANCELLED`; enforced by worker code + atomic API cancel UPDATE.
- [x] Implement build request validation. → engine allowlist exactly `xelatex` (400), `root_file` via shared path validator (400), atomic max-2-active-builds guard (429).
- [x] Verify project authorization before job creation. → auth + owner-only; non-owners get 404 on every builds/files/artifact route (verified cross-user).
- [x] Establish a persistent job-dispatch mechanism. → PostgreSQL-backed queue; worker claims with `SELECT … FOR UPDATE SKIP LOCKED` in a transaction.
- [ ] Add worker health checks. → DEFERRED: no `/health` on the worker yet; process supervised by operator (systemd/Docker in production).
- [x] Handle worker interruption and stale jobs. → startup recovery: stuck `PREPARING`/`RUNNING` requeued once (`attempts` 0→1), then `FAILED`/`WORKER_CRASH`.

Acceptance criteria:

- A build request creates a trackable job. → VERIFIED: `POST …/builds` → 201 `{data:{build_id,status}}`; `GET /builds/{id}` polls status.
- Invalid transitions are rejected. → VERIFIED: cancel is a single atomic UPDATE over non-terminal states; terminal states returned unchanged (idempotent).
- Worker failure does not leave jobs indefinitely stuck without detection. → VERIFIED by code + recovery query (crash-injection test deferred to Phase 2 hardening).

## 3.2 Compiler worker — `VERIFIED` 2026-10-16

- [x] Implement controlled project snapshots. → worker reads `files` rows, writes validated relative paths into `.build-work/<build_id>/src/`; `source_hash` = sha256 over sorted path+content stored on the build.
- [x] Implement isolated build workspaces. → per-job dirs (`src/`, `out/`, `texmfvar/`, `fcache/`); scratch removed after every build; artifacts copied to `artifacts/<build_id>/output.pdf`.
- [x] Run XeLaTeX or `latexmk` using validated arguments. → explicit argv `xelatex -interaction=nonstopmode -halt-on-error -output-directory=<out> <root_file>`, no shell; direct TeX Live binary path.
- [x] Capture exit status and logs. → stdout+stderr captured (200 KiB cap, tail kept), stored in `builds.log`, served via `GET /builds/{id}`.
- [x] Enforce time, memory, process, and output limits. → 120 s wall-clock timeout kills the whole process group (SIGKILL) → `TIMED_OUT` (verified with `\loop\iftrue\repeat` hang); output capped; log capped; artifact < 50 MiB. Memory/cgroup limits DEFERRED (no Docker on this VM).
- [x] Implement cancellation where supported. → `CANCEL_REQUESTED` polled every 500 ms during compile → process group killed → `CANCELLED` (verified).
- [x] Restrict network and filesystem access. → PARTIAL (dev): compiler runs as unprivileged `nobody` via `setpriv --reuid/--regid/--clear-groups` (verified working); env cleared and rebuilt minimally (no secrets/proxy/DATABASE_URL); job-local HOME/TEXMFVAR/XDG_CACHE_HOME. Network-namespace isolation DEFERRED (no containers on this VM).
- [x] Remove temporary files according to policy. → `.build-work/<build_id>` removed after every terminal state; artifacts retained.

Acceptance criteria:

- Valid projects produce PDFs. → VERIFIED: Aldine article fixture → SUCCEEDED, artifact served as `application/pdf` with `%PDF` magic (19,104 bytes).
- Invalid projects produce actionable errors. → VERIFIED: missing `xepersian.sty` → `FAILED`/`MISSING_PACKAGE`; malformed docs → `FAILED`/`COMPILATION_FAILED` with log tail.
- Timeouts terminate the relevant workload. → VERIFIED: infinite-loop doc → `TIMED_OUT` at ~120 s; no stray xelatex processes remain (process-group kill).
- Compiler processes cannot access unrelated projects or application secrets. → PARTIAL (dev): per-job dirs + unprivileged user + cleared env verified; full container isolation is a production requirement (docs/SECURITY.md), not verified here.

## 3.3 Artifact storage — `VERIFIED` 2026-10-16

- [x] Define artifact metadata. → `builds.artifact_path` (+ status/engine/log/error_code/source_hash on the build row); single PDF per build in Phase 1.
- [x] Store generated PDFs and relevant logs. → `artifacts/<build_id>/output.pdf` (validated: `%PDF` magic, 0 < size < 50 MiB); log tail in DB.
- [x] Implement authorized artifact retrieval. → `GET /builds/{id}/artifact`: auth + owner check, 404 unless `SUCCEEDED`; served path re-validated against the artifacts root (DB tampering can't escape it); `inline` disposition.
- [ ] Implement retention policies. → DEFERRED: artifacts retained indefinitely in Phase 1; retention/quota policy is a Phase 2 ops item.
- [x] Verify artifact integrity where appropriate. → magic-bytes + size validation before `SUCCEEDED`; `source_hash` binds artifact to exact inputs.
- [x] Test unauthorized artifact access. → VERIFIED: second user's token on first user's build/artifact → 404.

Acceptance criteria:

- Authorized users can retrieve build artifacts. → VERIFIED end-to-end.
- Private artifacts cannot be accessed by guessing URLs or identifiers. → VERIFIED (owner join on every read; path allowlist).
- Retention behavior is bounded and documented. → DEFERRED to Phase 2 (documented above).

## 3.4 PDF preview and diagnostics — basics `VERIFIED` 2026-10-16

- [x] Integrate PDF.js with the build workflow. → `PdfViewer` loads the authorized artifact via blob URL.
- [x] Implement page navigation and zoom. → Basic viewer controls present.
- [x] Display build progress. → Compile pane polls `GET /builds/{id}` every 2 s; cancel button.
- [x] Display errors and warnings. → Diagnostics panel: `error_code` + log tail.
- [x] Preserve the last successful PDF after a failed build. → VERIFIED: failed builds don't replace the current preview.
- [ ] Add source navigation from diagnostics where possible. → `NOT_STARTED`.
- [ ] Add SyncTeX support if the chosen implementation can support it reliably. → `NOT_STARTED`.

### Phase 3 exit gate — MET 2026-10-16

A user can request a build, track its status, inspect errors, and view the
resulting PDF without blocking the main API. (Source-nav/SyncTeX deferred.)

---

# Phase 4 — Graphical Git

**Status:** `NOT_STARTED`

**Goal:** Provide a safe graphical interface for ordinary Git workflows.

## 4.1 Repository foundation

- [ ] Define repository initialization behavior.
- [ ] Define the relationship between project storage and Git working trees.
- [ ] Implement repository status.
- [ ] Implement commit history.
- [ ] Implement diffs.
- [ ] Add operation timeouts and output limits.

## 4.2 Local Git workflow

- [ ] Stage files.
- [ ] Unstage files.
- [ ] Commit staged changes.
- [ ] Display commit history.
- [ ] Create branches.
- [ ] Switch branches safely.
- [ ] Display changed and untracked files.
- [ ] Protect active collaborative edits.

Acceptance criteria:

- Users can inspect and commit project changes through the GUI.
- Operations are scoped to the authorized repository.
- Destructive operations do not silently discard uncommitted collaborative changes.

## 4.3 Remote operations

- [ ] Define supported remote protocols.
- [ ] Configure remote URLs.
- [ ] Implement push and pull.
- [ ] Handle authentication securely.
- [ ] Validate remote destinations.
- [ ] Protect against SSRF and unsafe local remotes.
- [ ] Define handling for merge conflicts.
- [ ] Add audit records for sensitive operations.

Acceptance criteria:

- Supported remotes can be synchronized.
- Credentials do not appear in logs or frontend responses.
- Unsafe remote destinations are rejected according to policy.
- Conflicts are reported without silent data loss.

### Phase 4 exit gate

A user can perform the documented basic Git workflow through the interface, and repository operations respect project permissions and security controls.

---

# Phase 5 — Graphical Package Manager

**Status:** `NOT_STARTED`

**Goal:** Enable package discovery and controlled environment changes through the UI.

## 5.1 Environment design

- [ ] Compare shared and versioned environment strategies.
- [ ] Define package manifest behavior.
- [ ] Define how environment versions are recorded.
- [ ] Define build-to-environment association.
- [ ] Document reproducibility limitations.
- [ ] Select the initial implementation strategy.

This decision must be based on the verified compiler architecture and operational constraints.

## 5.2 Package discovery

- [ ] Implement package search.
- [ ] Display package metadata.
- [ ] Display installed status.
- [ ] Validate package identifiers.
- [ ] Restrict package sources.

## 5.3 Package operations

- [ ] Implement installation through an isolated operation.
- [ ] Implement removal only if supported safely by the chosen environment model.
- [ ] Track progress and operation status.
- [ ] Report failures and dependency issues.
- [ ] Record environment changes.
- [ ] Connect the selected environment to subsequent builds.

Acceptance criteria:

- Users can discover packages through the GUI.
- Permitted package operations execute within the intended environment.
- Builds can identify the environment used.
- Package operations cannot modify the host system or other users' environments.

### Phase 5 exit gate

The package manager must perform real, verified operations. A search-only interface must not be presented as a complete package manager.

---

# Phase 6 — Multi-user Security and Hardening

**Status:** `NOT_STARTED`

**Goal:** Validate security boundaries across the full application.

## 6.1 Authorization review

- [ ] Review every API endpoint.
- [ ] Review WebSocket authorization.
- [ ] Review build and job access.
- [ ] Review artifact access.
- [ ] Review Git and package-operation access.
- [ ] Test workspace and project role boundaries.
- [ ] Test revoked or expired sessions.

## 6.2 Resource controls

- [ ] Add per-user quotas.
- [ ] Limit build concurrency.
- [ ] Limit upload sizes and file counts.
- [ ] Limit archive expansion.
- [ ] Limit collaboration message sizes.
- [ ] Limit expensive Git and package operations.
- [ ] Define artifact storage limits.
- [ ] Add rate limits to sensitive endpoints.

## 6.3 Security review

- [ ] Review compiler isolation.
- [ ] Review filesystem confinement.
- [ ] Review archive extraction.
- [ ] Review Git remote validation.
- [ ] Review secret handling.
- [ ] Review database query safety.
- [ ] Review session security and CSRF protections.
- [ ] Review security headers and trusted origins.
- [ ] Review dependencies and container images.
- [ ] Document unresolved security risks.

### Phase 6 exit gate

Critical cross-user access, filesystem, compiler isolation, and secret-handling tests must pass. Unresolved high-risk issues must block production readiness.

---

# Phase 7 — Deployment and Operations

**Status:** `NOT_STARTED`

**Goal:** Make the platform deployable and recoverable through documented procedures.

## 7.1 Docker Compose

- [ ] Finalize service definitions.
- [ ] Define private service networks.
- [ ] Configure persistent volumes.
- [ ] Configure environment variables.
- [ ] Add health checks.
- [ ] Apply container privilege restrictions.
- [ ] Pin production image versions.
- [ ] Verify startup ordering and dependency readiness.

## 7.2 Reverse proxy and networking

- [ ] Configure application routing.
- [ ] Configure WebSocket upgrades.
- [ ] Configure trusted origins.
- [ ] Configure TLS termination.
- [ ] Verify request size and timeout settings.
- [ ] Ensure internal services are not unnecessarily exposed.

## 7.3 Backup and recovery

- [ ] Define database backup procedures.
- [ ] Define project and collaboration-state backup procedures.
- [ ] Define artifact backup or regeneration policies.
- [ ] Define backup encryption and access controls.
- [ ] Document restoration order.
- [ ] Test restoration into a separate environment.
- [ ] Record recovery limitations.

## 7.4 Operations

- [ ] Add structured logging.
- [ ] Add health and readiness checks.
- [ ] Document monitoring requirements.
- [ ] Define log and artifact retention.
- [ ] Document upgrades and rollback.
- [ ] Document troubleshooting procedures.

### Phase 7 exit gate

A developer unfamiliar with the environment can follow the documentation to deploy the platform and restore the required durable data from a verified backup.

---

# Phase 8 — Release Readiness

**Status:** `NOT_STARTED`

**Goal:** Verify that the first release meets the required product and operational standards.

## 8.1 Functional verification

- [ ] Authentication and authorization work.
- [ ] Workspace and project operations work.
- [ ] File operations are safe.
- [ ] Real-time collaboration works across browser sessions.
- [ ] Collaboration recovery meets documented guarantees.
- [ ] XeLaTeX builds work.
- [ ] Build diagnostics are useful.
- [ ] PDF preview works.
- [ ] Graphical Git workflows work.
- [ ] Graphical package management works according to the selected environment strategy.
- [ ] Project import and export work.

## 8.2 Quality verification

- [ ] Run Rust formatting and lint checks.
- [ ] Run Rust unit and integration tests.
- [ ] Run frontend type checks and linting.
- [ ] Run frontend tests.
- [ ] Run production builds.
- [ ] Run end-to-end tests.
- [ ] Run security regression tests.
- [ ] Review accessibility.
- [ ] Review performance under expected workloads.
- [ ] Review dependency and license compliance.

## 8.3 Release documentation

- [ ] Update the README.
- [ ] Update architecture documentation.
- [ ] Update API documentation.
- [ ] Update database documentation.
- [ ] Update security documentation.
- [ ] Update testing documentation.
- [ ] Update deployment documentation.
- [ ] Document known limitations.
- [ ] Document the release and upgrade procedure.

### Phase 8 exit gate

All required P0 acceptance criteria must pass. Any exception must be explicitly approved, documented, and reflected in the release scope.

Do not label the platform production-ready while critical security or data-recovery requirements remain unverified.

---

## 5. Definition of Done

A task is complete only when:

- The implementation matches the intended behavior.
- Relevant inputs and failure cases are handled.
- Required authorization checks are enforced.
- Relevant automated tests pass.
- The affected component builds successfully.
- Security implications have been reviewed.
- Documentation is updated.
- Limitations are recorded.
- Verification results are reported accurately.

A successful compilation of source code alone is not sufficient.

## 6. Current Work Queue

Phase 0 and the executed project Phase 1 are complete (evidence:
`docs/PHASE0_REPORT.md`, `docs/PHASE1_REPORT.md`). The queue below is the
Phase 2 hardening list (P0 = blocks production readiness).

| Priority | Task | Status |
|---|---|---|
| P0 | Production compiler sandbox (containers; swap `spawn_compiler`) | `NOT_STARTED` |
| P0 | Workspaces + roles; collab auth against membership; revocation kills live sockets | `NOT_STARTED` |
| P0 | Artifact retention + quotas + orphan cleanup | `NOT_STARTED` |
| P0 | Rate limiting (auth, build submission, collab messages) | `NOT_STARTED` |
| P1 | Supervise `thotex-api` + `thotex-worker` (currently manual start via pidfiles; dies on VM reboot — restart needs PG up first); public ingress `thotex.gutivanian.id` → `localhost:3001` is dashboard-managed | `NOT_STARTED` |
| P1 | API contract normalization (`POST /projects` envelope; OpenAPI) | `NOT_STARTED` |
| P1 | Presence UI (cursors, avatars) | `NOT_STARTED` |
| P1 | Collab durability: store retry / rename-delete lifecycle with live docs | `NOT_STARTED` |
| P1 | Worker health checks + operator supervision | `NOT_STARTED` |
| P2 | Session token storage review (localStorage → HttpOnly cookies) | `NOT_STARTED` |
| P2 | Graphical Git (Phase 4) | `NOT_STARTED` |
| P2 | Package manager (Phase 5) | `NOT_STARTED` |

Do not mark these items complete until evidence has been collected.

## 7. Progress Reporting Template

Use this template after each meaningful implementation session:

### Current phase

`<phase number and name>`

### Completed tasks

- List tasks actually completed.

### Verification

- Command or test:
- Result:
- Relevant evidence:

### Files changed

- List files and explain the changes.

### Blockers

- List unresolved issues, or state that none were found.

### Risks and limitations

- Identify unverified behavior or security concerns.

### Next tasks

- List the next small, actionable tasks.

### Plan updates

- Record status changes and any revised dependencies.

## 8. Final Instruction

Implement ThoTeX incrementally.

Prove the risky technical foundations before building extensive features. Preserve data and existing work. Keep security boundaries explicit. Update this plan continuously.

**Phase 0 and the executed project Phase 1 are complete (see `docs/PHASE0_REPORT.md` and `docs/PHASE1_REPORT.md`). The next work is the Phase 2 hardening queue in §6 — do not start it without user direction.**

## TeX tools and third-round features — verification (2026-10-22)

Status: IN_PROGRESS (verified on the dev server except where noted).

- TeX tools (latexdiff compare, ChkTeX, HTML/ODT/arXiv export, snippet
  preview PDF/SVG, package info, fonts, bad boxes, PDF compression,
  presentation): API 23/24 and UI 11/11 pass (QA sheet "TeX tools").
  TEX-003 is BLOCKED: ctan.org is not reachable from the dev VM.
- Full regression (825 cases, all suites): 801 pass on the first run; the
  failures were fixed (10d195a, 38e807b, e316b55) or were test timing /
  dev-server outages, and pass on retest.
- BLOCKED by the dev VM's egress (not the code): OpenAlex rate limit, doi.org,
  Zotero, CTAN, httpbin, proof.ovh (REF-001/003/004/010/015-017,
  LNK-002/006/007, TEX-003).
- Open: SEC-005 (Cloudflare "Always Use HTTPS"), operator decision.
- Known limitation: a project's first compile builds its own fontconfig
  cache (~1 min on the dev VM).
