# ThoTeX — Compiler Architecture & Build Pipeline

**File:** `docs/COMPILER_ARCHITECTURE.md`  
**Status:** Partially validated — Phase 1 worker implemented and verified (snapshot builds, timeouts, cancel, missing-package detection, unprivileged execution); container-grade isolation NOT validated; SyncTeX/`latexmk` NOT implemented  
**Primary engine:** XeLaTeX  
**Compiler distribution:** TeX Live  
**Build tool:** `latexmk` where appropriate (Phase 1 runs `xelatex` directly — see §8.2 note)  
**Backend:** Rust + Tokio  
**Database:** PostgreSQL + SQLx  
**Frontend:** SvelteKit + TypeScript  
**Related specifications:** `MASTER_SPECIFICATION.md`, `docs/API.md`, `docs/DATABASE.md`, `docs/SECURITY.md`

---

## 1. Purpose

This document specifies how ThoTeX turns an editable LaTeX project into a compiled PDF.

The system must support:

- Compiling a project using XeLaTeX.
- Managing asynchronous compilation jobs.
- Compiling a consistent snapshot of the source files.
- Showing build progress and compiler diagnostics.
- Displaying the resulting PDF in the browser.
- Navigating between source locations and corresponding PDF positions through SyncTeX.
- Cancelling jobs and enforcing resource limits.
- Retaining build history and artifact metadata.
- Supporting multiple users without allowing one build to access another user's data.

The architecture must be suitable for a multi-user deployment from the beginning. Compilation must not run inside the browser-facing API process.

## 2. Core terminology

Understanding the distinction between these components is essential.

| Component | Responsibility |
|---|---|
| XeLaTeX | TeX engine that processes LaTeX input and generates PDF output |
| TeX Live | Distribution containing TeX engines, packages, fonts, and supporting tools |
| `latexmk` | Build automation tool that determines and runs the required compilation passes |
| SyncTeX | Source-to-output synchronization mechanism for navigating between source locations and PDF positions |
| Compiler worker | Trusted service that coordinates and monitors a build |
| Compiler sandbox | Restricted execution environment for untrusted compilation inputs |
| Build job | A single requested compilation with a tracked lifecycle |
| Source snapshot | Immutable set of project files used as build input |
| Artifact | Generated output such as a PDF, SyncTeX file, or compiler log |

**Important:** Installing TeX Live does not mean every package is already installed. The distribution, selected release, package manifest, fonts, and engine configuration must be managed explicitly.

## 3. High-level architecture

```mermaid id="t4z8mf"
flowchart TD
    UI[ThoTeX Editor] -->|POST build request| API[Rust API]
    API --> AUTH[Authorization and Quota Checks]
    AUTH --> SNAP[Consistent Source Snapshot]
    SNAP --> DB[(PostgreSQL)]
    API --> JOB[Durable Build Job]
    JOB --> QUEUE[Build Queue]
    QUEUE --> WORKER[Compiler Worker]
    WORKER --> SANDBOX[Isolated XeLaTeX Sandbox]
    SANDBOX --> LOGS[Bounded Logs]
    SANDBOX --> OUTPUT[Generated Output]
    OUTPUT --> VALIDATE[Artifact Validation]
    VALIDATE --> STORE[Artifact Storage]
    VALIDATE --> DB
    UI -->|Poll or subscribe| API
    API -->|Status and diagnostics| UI
    UI -->|Authorized PDF request| API
    API --> STORE
```

The diagram describes logical components. A queue may initially be implemented using PostgreSQL-backed job records and a worker polling mechanism. Redis or another queue system may be introduced if operational requirements justify it.

## 4. Build lifecycle

Every build must have a unique ID and a durable state.

The proposed lifecycle is:

```text
QUEUED
  |
  v
PREPARING
  |
  v
RUNNING
  |
  +----> SUCCEEDED
  |
  +----> FAILED
  |
  +----> TIMED_OUT
  |
  +----> CANCEL_REQUESTED ----> CANCELLED
```

A queued job may also be cancelled before execution begins.

The state machine must be enforced by the backend. The frontend must never decide that a build succeeded merely because a request returned HTTP 200.

### 4.1 State meanings

- `QUEUED`: the request is durably recorded and waiting for execution.
- `PREPARING`: the worker is resolving the source snapshot, environment, and sandbox configuration.
- `RUNNING`: the compiler process is executing.
- `SUCCEEDED`: compilation completed successfully and required artifacts were validated and persisted.
- `FAILED`: compilation or a required post-processing step failed.
- `CANCEL_REQUESTED`: cancellation was requested but execution has not yet been fully terminated.
- `CANCELLED`: the process tree has stopped and the operation is considered cancelled.
- `TIMED_OUT`: an execution limit was exceeded and the workload was terminated.

Do not mark a build `SUCCEEDED` before the PDF artifact has been persisted and validated.

If compilation exits successfully but artifact persistence fails, the build must not appear as a fully successful, downloadable build.

### 4.2 State transition rules

The implementation must:

- Validate every transition.
- Reject stale worker updates.
- Handle worker crashes and restarts.
- Make cancellation idempotent.
- Record timestamps for queueing, execution, and completion.
- Preserve sanitized failure diagnostics.
- Recover abandoned jobs using leases or another reliable ownership mechanism.

Do not rely exclusively on an in-memory worker map to determine which builds are running.

## 5. Build request workflow

When a user presses Compile:

1. The frontend submits a build request.
2. The API authenticates the caller.
3. The API checks project access and build permissions.
4. The API applies rate limits and quota checks.
5. The backend requests a consistent source snapshot.
6. The backend validates the root document and file manifest.
7. The backend resolves the selected engine and package environment.
8. The backend creates a durable build record and queue entry.
9. The API returns a build ID and initial status.
10. A worker claims the job.
11. The worker prepares an isolated workspace.
12. The worker runs the configured compiler.
13. The worker captures bounded output and diagnostics.
14. The worker validates generated artifacts.
15. The worker stores artifacts and updates the build record.
16. The frontend receives the final status and displays the PDF or errors.

A build request must not hold a database transaction open while compilation runs.

### 5.1 API contract

Use the routes defined in `docs/API.md`. The following illustrates the expected shape.

Request:

```http
POST /api/v1/projects/{project_id}/builds
Content-Type: application/json
```

```json
{
  "root_file": "main.tex",
  "engine": "xelatex"
}
```

The frontend should not choose an arbitrary executable, filesystem path, compiler command, or unrestricted command-line flag.

Successful submission:

```json
{
  "data": {
    "build_id": "generated-build-uuid",
    "status": "QUEUED"
  }
}
```

The actual API response must follow the shared error and response conventions in `docs/API.md`.

### 5.2 Repeated requests

Repeated clicks or network retries may create duplicate jobs unless idempotency is implemented.

Use an idempotency key for build submissions where appropriate. Define whether repeated requests for the same source snapshot can reuse an existing build.

Do not automatically deduplicate builds solely because the source hash matches if the compiler environment or configuration differs.

## 6. Source snapshot model

Compilation must use immutable input.

The active project directory may change while a build is running because collaborators can edit source files in real time. Therefore, the compiler must not read arbitrary files from the live working directory.

### 6.1 Snapshot contents

A snapshot should contain:

- A unique snapshot identifier.
- Project ID.
- Root document path.
- A manifest of included files.
- File contents or immutable references to file contents.
- Content hashes.
- The collaboration checkpoint or version used.
- Creation timestamp.

The exact representation can be an immutable directory, a content-addressed file set, or a storage archive with a manifest.

### 6.2 Snapshot creation

The snapshot subsystem must:

1. Obtain a consistent view of collaboration state.
2. Materialize that state into a complete source tree.
3. Validate relative paths and file types.
4. Calculate the content manifest and hash.
5. Persist the snapshot.
6. Return an immutable snapshot reference.

If the snapshot is incomplete or collaboration state cannot be safely synchronized, the build must fail before compilation begins.

### 6.3 Snapshot identity

Each build must record:

- `source_snapshot_id`.
- `source_hash`.
- Root file.
- Compiler engine and version.
- Package environment version or manifest hash.
- Relevant compiler options.
- Build configuration version.

These values enable debugging, provenance, and future reproducible-build support.

## 7. Compiler worker design

The compiler worker is responsible for orchestration, not for unrestricted execution of user-controlled source files.

Its responsibilities include:

- Claiming eligible jobs.
- Acquiring a lease or operation lock.
- Resolving the source snapshot.
- Resolving the immutable compiler environment.
- Creating the sandbox.
- Preparing input and output directories.
- Starting the compiler with fixed executable paths and validated arguments.
- Monitoring runtime and resource usage.
- Capturing stdout and stderr.
- Handling cancellation and timeouts.
- Validating output files.
- Persisting artifacts and diagnostics.
- Updating build status.
- Cleaning temporary resources.

### 7.1 Suggested Rust modules

> **Phase 1 implementation (VERIFIED).** Actual layout: `crates/worker/`
> (`main.rs`, `job.rs` — job claiming, snapshot, `spawn_compiler`, timeout/
> cancel, artifact validation), `crates/api/` (`builds.rs` — job recording,
> cancel, artifact serving), `crates/common/` (`lib.rs` —
> `validate_relative_path` shared by API + worker). There is no
> `crates/compiler/`; the module list below is conceptual.

The exact crate boundaries should follow the repository architecture. The logical modules may include:

```text
crates/compiler/
├── build_request.rs
├── build_state.rs
├── snapshot.rs
├── environment.rs
├── scheduler.rs
├── worker.rs
├── sandbox.rs
├── process.rs
├── diagnostics.rs
├── artifacts.rs
├── synctex.rs
├── cancellation.rs
└── errors.rs
```

This is a conceptual layout, not a requirement to create a separate crate for every file.

Keep domain logic separate from HTTP handlers and database-specific implementation.

### 7.2 Worker leases

A worker should claim a job through an atomic database operation or a reliable queue mechanism.

A lease should identify:

- The job.
- The worker or worker instance.
- Lease expiration.
- The most recent heartbeat, where applicable.

A crashed worker must not leave a job permanently stuck in `RUNNING`.

Recovery logic must distinguish between a genuinely active build and an abandoned one. Do not blindly launch duplicate compilation for a job whose prior execution may still be running.

### 7.3 Concurrency limits

Support limits at several levels:

- Global worker concurrency.
- Per-user active builds.
- Per-workspace active builds.
- Per-project active builds.
- Per-build resource budgets.

Use durable quota enforcement when multiple API replicas can accept requests concurrently.

Start with conservative defaults and make the limits configurable for self-hosted administrators.

## 8. XeLaTeX execution

### 8.1 Engine selection

The initial production engine should be XeLaTeX.

The API should accept a logical engine identifier such as `xelatex`, then resolve it through a server-side allowlist.

The executable path must come from trusted configuration. Never use an executable name or path supplied by the browser.

Future engines such as pdfLaTeX or LuaLaTeX may be added through the same controlled engine abstraction.

### 8.2 `latexmk`

> **Phase 1 implementation (VERIFIED).** `latexmk` is NOT used. The worker runs
> `xelatex -interaction=nonstopmode -halt-on-error
> -output-directory=<out> <root_file>` directly via explicit argv (no shell,
> own process group). Multi-pass builds (references/bibliography) are a Phase 2
> item; the direct-xelatex choice keeps the Phase 1 sandbox surface minimal.

`latexmk` can automate the repeated compilation passes required for references, citations, and other generated auxiliary files.

If `latexmk` is used:

- Pin its version through the compiler image.
- Configure a fixed engine command.
- Avoid shell expansion of untrusted arguments.
- Use a controlled working directory.
- Restrict auxiliary-file generation.
- Configure a bounded maximum execution time.
- Ensure the process tree can be terminated.

The exact command and flags must be tested against the selected TeX Live image. Do not copy arbitrary command-line options from user input into the execution command.

### 8.3 Fonts and Unicode

XeLaTeX is useful for Unicode and system/OpenType font workflows, but the result depends on the available fonts and font configuration.

The compiler environment must:

- Install a documented, versioned baseline font set.
- Use a predictable font cache and font configuration.
- Record the compiler environment identity.
- Provide actionable errors when requested fonts are missing.
- Avoid unrestricted host-font access.

Self-hosted administrators may need to provide licensed fonts. Document how custom fonts can be added to an approved compiler environment without exposing host paths to users.

### 8.4 Working directory

Each build must have a unique, isolated working directory.

The root document should be referenced by a validated relative path. The compiler must not be able to select a working directory outside the assigned sandbox.

Generated auxiliary files should remain inside the build workspace.

## 9. Sandbox requirements

Treat every compilation input as potentially malicious.

The compiler sandbox must meet the requirements in `docs/SECURITY.md`, including:

- Non-root execution.
- No Docker socket.
- No unnecessary host mounts.
- Read-only input snapshot where practical.
- Separate writable output directory.
- No application secrets.
- No unrestricted network access.
- CPU, memory, process-count, disk, and wall-clock limits.
- Bounded logs and output.
- Reliable process-tree termination.
- Cleanup after success, failure, cancellation, and timeout.

Use a dedicated container or stronger isolation technology based on the deployment threat model. Do not run untrusted compilation in the Rust API process.

> **Phase 1 implementation note (2026-10-16, dev VM — no Docker, operator-accepted).**
> The `thotex-worker` implements OS-user-level sandboxing, which meets the
> *mechanism* requirements above except container-grade isolation:
> - Compiler runs as unprivileged `nobody` via `setpriv --reuid/--regid/--clear-groups`
>   (the worker binary itself runs as the service user). Quirk found on this VM:
>   group-permission checks fail for `nobody` on some mounts, so the worker uses
>   the direct TeX Live binary path (`/home/hatch/texlive/2026/bin/x86_64-linux/xelatex`,
>   world-readable by design) and owner-permissioned job dirs — never group perms.
> - Explicit argv, no shell; child in its own process group; SIGKILL of the whole
>   group on 120 s timeout or cancel; stdout/stderr capped (200 KiB tail kept).
> - Environment cleared and rebuilt minimally (`HOME`, `TEXMFVAR`, `TEXMFCONFIG`,
>   `XDG_CACHE_HOME` → job-local dirs; `PATH=/usr/bin:/bin`) — no secrets, no proxy
>   config, no `DATABASE_URL` can leak into the compiler.
> - Per-job dirs (`.build-work/<build_id>/{src,out,texmfvar,fcache}`), removed after
>   every terminal state; validated artifacts copied to `artifacts/<build_id>/`.
> - NOT implemented here (no containers on this VM): network-namespace isolation,
>   cgroup memory/CPU quotas, seccomp, read-only rootfs. The compiler can read
>   world-readable host files and use CPU/RAM until the timeout kill fires.
>   **Production MUST use the container sandbox per docs/SECURITY.md** — the worker's
>   spawn site (`crates/worker/src/job.rs::spawn_compiler`) is the single place to
>   swap in `docker run` / rootless container execution later.

### 9.1 Resource accounting

Track at least:

- Queue wait time.
- Execution duration.
- Peak memory where measurable.
- Exit status.
- Timeout or cancellation reason.
- Input and output sizes.
- Number of generated artifacts.
- Log size.

Resource-accounting failures should be visible to operators. A missing metric must not be treated as evidence that a workload respected its limits.

### 9.2 Failure isolation

One build's failure must not:

- Stop the API process.
- Corrupt the shared compiler image.
- Modify another project's files.
- Leak another project's logs or output.
- Leave a runaway process behind.
- Permanently consume a worker slot.

If a sandbox cannot be cleaned up safely, isolate or terminate the affected worker and report the condition for operator intervention.

## 10. Compiler diagnostics

Users need useful errors without receiving raw internal infrastructure details.

### 10.1 Diagnostic model

A normalized diagnostic may contain:

- Severity: `error`, `warning`, or `info`.
- Message.
- Source file, when identifiable.
- Line and column, when available.
- Diagnostic code or category, when available.
- Raw-log offset or reference.
- Related source locations, when supported.

Diagnostics should be parsed from compiler output where possible. Parsing must tolerate different TeX error formats and incomplete logs.

Do not assume every LaTeX error includes a reliable line number.

### 10.2 Error categories

Provide useful categories, such as:

- Missing package.
- Missing font.
- Undefined control sequence.
- Missing input file.
- Syntax or environment error.
- Bibliography or citation problem.
- Image or asset problem.
- Compiler timeout.
- Resource limit exceeded.
- Sandbox or environment failure.
- Internal compiler infrastructure error.

These are presentation categories, not a guarantee that every compiler message can be classified perfectly.

### 10.3 Raw logs

Keep the original compiler log available to authorized project members, subject to size and retention limits.

- Truncate or stream logs safely.
- Avoid returning an unbounded log in a single JSON response.
- Avoid exposing internal absolute paths.
- Redact sensitive environment information.
- Escape terminal control sequences before displaying logs.
- Treat compiler output as untrusted text.

The frontend should distinguish between a LaTeX error and a ThoTeX infrastructure error.

## 11. PDF artifact generation and storage

### 11.1 Artifact validation

Before persisting a PDF:

1. Verify the compiler process finished.
2. Verify the expected output exists.
3. Check that the output is a plausible PDF file.
4. Apply configured size limits.
5. Calculate its content hash.
6. Store it under a generated artifact key.
7. Persist metadata linking it to the build.
8. Mark the build successful only after required persistence completes.

A filename extension alone is not sufficient validation.

### 11.2 Artifact metadata

A build artifact record should identify:

- Artifact ID.
- Build ID.
- Artifact type.
- Storage key.
- Content type.
- Size.
- Content hash.
- Creation time.
- Expiration or retention state.

The build record must retain the source snapshot and environment identity used to create the artifact.

### 11.3 Artifact access

PDFs and logs must be delivered only after checking authorization against the associated project.

Never expose permanent public URLs for private artifacts by default.

If presigned object-storage URLs are used, make them short-lived and ensure their creation follows authorization checks.

For local storage, use a server-mediated download or another explicitly secured delivery mechanism. Do not expose arbitrary storage paths.

### 11.4 Retention

Define retention for:

- Successful PDFs.
- Failed build logs.
- Intermediate files.
- SyncTeX files.
- Cancelled build output.

Remove temporary workspaces after execution unless a short-lived diagnostic-retention policy explicitly requires them.

Artifact cleanup must not remove a file still referenced by a retained build or active download operation.

## 12. PDF preview in Svelte

Use PDF.js for browser-side PDF rendering.

The PDF preview component should support:

- Loading state.
- Page navigation.
- Zoom controls.
- Fit-to-width or fit-to-page.
- Text selection where supported.
- Loading and rendering errors.
- Reopening the latest successful build.
- Navigating to a requested page.
- Source-to-PDF and PDF-to-source synchronization.

The frontend should load only artifacts the current user is authorized to access.

### 12.1 Suggested components

```text
apps/web/src/lib/components/compiler/
├── CompileButton.svelte
├── BuildStatus.svelte
├── BuildHistory.svelte
├── BuildDiagnostics.svelte
├── BuildLogViewer.svelte
├── PdfPreview.svelte
├── PdfToolbar.svelte
├── PdfPage.svelte
└── SyncTeXNavigator.svelte
```

Adapt this structure to the existing SvelteKit repository. Avoid duplicating build state independently across components.

### 12.2 Build state management

Maintain a single authoritative frontend representation of the current build state.

- A new build creates a new build ID.
- Status updates apply to the matching build ID.
- Stale responses must not replace a newer build's status.
- A successful build updates the displayed PDF only after artifact availability is confirmed.
- A failed build should preserve the previous successful PDF unless product behavior explicitly specifies otherwise.

This prevents a slow older request from replacing a newer compilation result.

## 13. SyncTeX source-to-PDF navigation

SyncTeX enables navigation between a location in the source and the corresponding position in the generated PDF.

### 13.1 Compilation output

When supported by the selected XeLaTeX and `latexmk` configuration, generate the SyncTeX data alongside the PDF.

The exact output filename and behavior must be verified against the pinned compiler image.

Store the SyncTeX artifact with the same build ID as the PDF. It must never be paired with a PDF from another build.

### 13.2 Source to PDF

When the user activates a source location:

1. Identify the source file and cursor line/column.
2. Send the location to the SyncTeX navigation service.
3. Resolve the location against the matching build's SyncTeX data.
4. Return the target PDF page and position.
5. Navigate the PDF viewer to the relevant page.
6. Scroll to the resolved position when supported.

If no mapping exists, navigate to the relevant page when available or report that synchronization is unavailable.

### 13.3 PDF to source

When the user activates a location in the PDF:

1. Determine the PDF page and coordinates.
2. Resolve the coordinates using the matching SyncTeX data.
3. Obtain the source file and line/column.
4. Verify that the source location belongs to the build's project snapshot.
5. Navigate to the source editor.
6. Highlight the location where practical.

Do not trust returned paths blindly. Resolve them against the snapshot manifest and reject paths outside the project.

### 13.4 Version mismatch

A PDF may correspond to an older source snapshot than the currently open editor.

The UI must communicate this clearly. Navigating from an older PDF must not silently claim that its source position is guaranteed to match the current unsaved document.

Retain the build-to-snapshot relationship so that the application can identify the source version associated with the PDF.

## 14. Build progress and frontend updates

The API must expose the status and diagnostics contract defined in `docs/API.md`.

Two initial strategies are reasonable:

- Poll the build-status endpoint.
- Subscribe to authenticated server-sent events or WebSocket notifications.

Polling is simpler to implement and debug for the first MVP. A push-based mechanism can be introduced after the build state machine is stable.

Whichever approach is selected:

- Persist build state before notifying clients.
- Treat notifications as hints, not as the authoritative source of truth.
- Recover correctly after browser refresh or reconnection.
- Avoid unbounded polling frequency.
- Handle stale or out-of-order events.
- Stop unnecessary polling after a terminal state.

The client must be able to retrieve the final status from the API even if it missed every live notification.

## 15. Queue and scheduling

A multi-user platform needs durable scheduling and backpressure.

### 15.1 Initial implementation

For a small MVP, PostgreSQL-backed jobs with worker polling and atomic job claiming may be sufficient.

A separate queue service can be introduced later if required by scale or operational behavior.

Do not add Redis solely because it is common in job-processing architectures. Add it when a defined requirement justifies its operational cost.

### 15.2 Queue fairness

Consider:

- Global concurrency.
- Per-user quotas.
- Per-workspace quotas.
- Priority for interactive builds versus background work.
- Maximum queue age.
- Cancellation of obsolete jobs.
- Retry policy for infrastructure failures.
- Retry prohibition for invalid source or deterministic compilation errors.

Retries must be bounded. A failing build must not retry forever.

### 15.3 Queue status

Expose useful information to authorized users, such as:

- Current state.
- Queue position, if it can be calculated reliably.
- Queue wait duration.
- Start time.
- Completion time.
- Failure category.

Do not promise an accurate completion-time estimate without sufficient scheduling data.

## 16. Build caching and reproducibility

Caching is an optimization, not a correctness requirement for the first MVP.

If caching is introduced, define a cache key that accounts for all inputs that can affect the result, including:

- Complete source snapshot content.
- Compiler executable and version.
- TeX Live release.
- Resolved package environment.
- Fonts and font configuration.
- Compiler options.
- Build configuration.
- Relevant environment variables.

Do not cache only by the hash of `main.tex`. Included files, images, bibliography files, packages, fonts, and generated dependencies can change the output.

Use immutable cache entries with content verification. Cache hits must still obey project authorization and artifact-retention policies.

Do not share mutable compiler environments between concurrent jobs in a way that allows one build to change another build's inputs.

## 17. Failure handling and recovery

### 17.1 Failure classes

Distinguish between:

- Source compilation errors.
- Missing package or font.
- Invalid project configuration.
- Resource-limit violations.
- User cancellation.
- Compiler process crash.
- Worker crash.
- Artifact storage failure.
- Database failure.
- Sandbox provisioning failure.
- Internal service errors.

Return stable error codes to the frontend and preserve detailed diagnostics in appropriately protected logs.

### 17.2 Worker crash recovery

When a worker crashes:

1. Detect expired job ownership or lease.
2. Determine whether the previous execution is safely terminated.
3. Clean up or isolate the abandoned sandbox.
4. Requeue eligible infrastructure failures, subject to retry limits.
5. Mark unrecoverable operations failed.
6. Preserve sufficient diagnostics for investigation.

Never assume that killing the worker process also terminated every child compiler process.

### 17.3 Partial artifacts

Do not expose partially written artifacts as completed build outputs.

Write artifacts to temporary storage, validate them, and publish them only after the persistence workflow succeeds.

Use temporary keys or directories and an explicit publication step to avoid clients reading incomplete output.

## 18. Observability

Track:

- Build submission count.
- Build success and failure rate.
- Queue depth and queue wait time.
- Compilation duration.
- Timeouts and cancellations.
- Per-user and per-workspace resource consumption.
- Worker availability.
- Sandbox provisioning failures.
- Artifact storage failures.
- Snapshot creation failures.
- Compiler image and environment versions.

Use request IDs, build IDs, and worker IDs to correlate events.

Do not place full private source files or credentials in operational logs.

Set alerts for persistent queue growth, repeated worker crashes, unusual resource usage, and failed cleanup operations.

## 19. Deployment model

### 19.1 Initial containers

A proposed Docker Compose deployment may include:

- `web`: SvelteKit frontend.
- `api`: Rust API.
- `collaboration`: selected collaboration service, if separate.
- `worker`: trusted compiler orchestration service.
- `postgres`: metadata database.
- `redis`: optional queue/cache service.
- `compiler`: pinned compiler image or isolated execution environment.

The `compiler` component is a logical execution boundary. The implementation must decide whether it is instantiated per job, managed by a dedicated worker runtime, or implemented through a separate sandbox service.

Do not use one shared unrestricted compiler container for every tenant's concurrent builds.

### 19.2 Volumes and networking

- Keep PostgreSQL private.
- Keep internal queues private.
- Store project files on persistent storage with explicit ownership and permissions.
- Store artifacts separately from temporary compiler output.
- Avoid unnecessary writable mounts.
- Do not expose compiler ports publicly.
- Do not mount the Docker socket into the compiler or API.
- Ensure the compiler cannot reach database or credential services.

The exact Docker Compose configuration must be validated against `docs/SECURITY.md`.

## 20. Testing strategy

### Unit tests

- Build state transitions.
- Engine selection.
- Root-file validation.
- Diagnostic parsing.
- Artifact metadata validation.
- Snapshot manifest validation.
- Error-code mapping.

### Integration tests

- Submit a build and retrieve its status.
- Compile a minimal XeLaTeX document.
- Compile a Unicode document using a known font.
- Compile a document with references requiring multiple passes.
- Retrieve the generated PDF.
- Retrieve authorized logs and diagnostics.
- Cancel a running build.
- Handle a timeout.
- Recover from a worker restart.
- Verify SyncTeX navigation when supported.
- Ensure a viewer cannot retrieve another project's PDF.

### Security tests

- Path traversal in root-file names.
- Attempts to read files outside the sandbox.
- Excessive compilation duration.
- Excessive memory or output generation.
- Malformed compiler configuration.
- Unauthorized build requests.
- Unauthorized artifact downloads.
- Network access attempts from the sandbox.
- Worker termination and child-process cleanup.

### Consistency tests

- Editing the project during compilation does not change that build's input.
- Build metadata identifies the correct source snapshot.
- PDF and SyncTeX artifacts belong to the same build.
- Artifact storage failure does not result in a false success.
- Duplicate requests follow the idempotency contract.
- A failed build preserves the previous successful PDF.

All security tests must run in an isolated environment.

## 21. Implementation roadmap

> **Progress 2026-10-16:** Compiler Phase 0 (PoC) done. **Compiler Phase 1 —
> done and verified** (durable build records, `thotex-worker`, DB snapshot
> input, OS-user-level isolation, status polling via API, PDF artifact
> storage, bounded logs). **Compiler Phase 2 — done** (compile button +
> progress + cancel, diagnostics panel, build history, PDF.js preview).
> **Compiler Phase 3 — partial:** timeouts, cancellation, crash recovery done
> and verified; queue limits (max-2-active per project) done; container
> isolation, quotas, artifact retention NOT done. **Compiler Phase 4
> (SyncTeX) — NOT_STARTED. Compiler Phase 5 (optimization) — NOT_STARTED.**

### Compiler Phase 0 — Proof of concept

Validate:

- The selected TeX Live image.
- XeLaTeX availability and version.
- A minimal compilation.
- Unicode and baseline font behavior.
- `latexmk` behavior for references and bibliography.
- SyncTeX generation and navigation.
- Runtime and output limits.
- Sandbox filesystem and network restrictions.
- PDF.js rendering.

Record the results in an architecture decision record. Do not finalize the worker architecture until the critical assumptions have been tested.

### Compiler Phase 1 — Minimal compilation

Implement:

- Durable build records.
- A simple worker.
- Source snapshot input.
- Isolated compilation.
- Build status polling.
- PDF artifact storage.
- Basic compiler logs.

### Compiler Phase 2 — Editor integration

Implement:

- Compile button and progress state.
- Diagnostics panel.
- Build history.
- PDF.js preview.
- Handling of failed and superseded builds.

### Compiler Phase 3 — Production safety

Implement:

- Queue limits and fair scheduling.
- Cancellation and timeouts.
- Worker crash recovery.
- Artifact cleanup.
- Monitoring and quotas.
- Sandbox security tests.

### Compiler Phase 4 — SyncTeX

Implement:

- SyncTeX artifact management.
- Source-to-PDF navigation.
- PDF-to-source navigation.
- Version-mismatch handling.
- Multi-file source mapping.

### Compiler Phase 5 — Optimization

Only after correctness and isolation are established:

- Incremental build optimizations.
- Immutable environment caching.
- Build-result caching.
- Advanced scheduling.
- Optional distributed workers.

## 22. Definition of Done

The compiler subsystem is ready for its initial production release when:

- [x] A build is created and tracked durably. (VERIFIED 2026-10-16)
- [x] Compilation runs outside the browser-facing API process. (VERIFIED — `thotex-worker` separate binary)
- [x] The compiler uses an immutable source snapshot. (VERIFIED — `source_hash` sha256 over sorted path+content)
- [ ] XeLaTeX and the selected environment are versioned and identifiable. (PARTIAL — engine = direct xelatex path of TeX Live 2026; no versioned package-environment identity yet)
- [x] Every build has enforceable runtime and resource limits. (PARTIAL — 120 s wall-clock kill VERIFIED; cgroup memory/CPU quotas NOT implemented)
- [x] Cancellation terminates the entire build workload. (VERIFIED — process-group kill)
- [x] Build state transitions are validated. (VERIFIED — 8 states CHECK-enforced; atomic cancel UPDATE)
- [x] Logs and diagnostics are bounded and protected. (VERIFIED — 200 KiB tail; owner-only)
- [x] PDFs are validated and stored before success is reported. (VERIFIED — `%PDF` magic, <50 MiB)
- [x] Artifacts require project authorization. (VERIFIED — owner-only, 404 otherwise)
- [x] A failed build does not replace the previous successful preview. (VERIFIED)
- [x] Worker failures can be detected and recovered. (VERIFIED — startup recovery: requeue once, then `FAILED`/`WORKER_CRASH`)
- [x] Source snapshot identity is associated with every build. (VERIFIED)
- [ ] SyncTeX data, when generated, belongs to the correct build. (NOT_STARTED — SyncTeX not implemented)
- [ ] Security, integration, and consistency tests pass. (PARTIAL — E2E 8/8 VERIFIED; container-grade security tests NOT run on this VM)
- [ ] Deployment and recovery procedures are documented. (PARTIAL — PG restart in `RESTART.txt`; worker supervision is manual, Phase 2 item)

**Final instruction to the implementation agent:** Build a reliable, isolated, snapshot-based compilation pipeline before attempting aggressive optimization. Correctness, tenant isolation, artifact integrity, and recoverability take priority over compile speed.
