# ThoTeX — System Architecture

**Document:** `docs/ARCHITECTURE.md`  
**Project:** ThoTeX  
**Status:** Partially validated — Phases 0 and the executed project Phase 1 are implemented and verified (evidence: `docs/PHASE0_REPORT.md`, `docs/PHASE1_REPORT.md`); Git, package manager, workspaces, and production deployment remain proposed  
**Audience:** AI coding agents, backend engineers, frontend engineers, infrastructure engineers  
**Primary stack:** SvelteKit, TypeScript, Rust, PostgreSQL, TeX Live, XeLaTeX, Hocuspocus/Yjs (Docker Compose target unvalidated — no Docker on this VM)

---

## 1. Purpose

This document defines the proposed system architecture for ThoTeX, a browser-based LaTeX authoring platform with real-time collaboration, PDF compilation and preview, graphical Git operations, and graphical LaTeX package management.

It describes:

- System components and their responsibilities.
- Communication between services.
- Data ownership and persistence boundaries.
- Real-time collaboration and project file synchronization.
- Compilation and artifact lifecycle.
- Git operations and package environment management.
- Security and trust boundaries.
- Failure handling, recovery, and deployment.
- Architectural decisions that must be validated before implementation.

This document complements `MASTER_SPECIFICATION.md` and `docs/IMPLEMENTATION_PLAN.md`.

### 1.1 Architecture status

This document describes the intended architecture, not a claim that all components already exist.

The AI agent MUST distinguish among:

- **Proposed:** The preferred initial design.
- **Validated:** Confirmed by an implementation experiment or test.
- **Implemented:** Present in the repository.
- **Deferred:** Intentionally postponed.
- **Rejected:** Evaluated and not selected.

A proposed design MUST NOT be described as validated or implemented without evidence.

---

## 2. Architectural Principles

### 2.1 Modular monolith first

The primary backend SHOULD begin as a modular Rust application.

Authentication, authorization, workspace management, project management, file operations, Git orchestration, and build-job orchestration SHOULD initially live in one deployable API application, separated into clear Rust modules or crates.

Do not split every domain into a separate microservice prematurely.

Separate deployment processes are justified when isolation or runtime characteristics require them. In particular, LaTeX compilation MUST run outside the main API process and within an appropriately isolated execution environment.

> **Phase 1 deviation (recorded, justified):** the implementation runs two Rust
> binaries — `thotex-api` (`crates/api`) and `thotex-worker` (`crates/worker`)
> — sharing path-validation logic via `crates/common`. The split was made
> because compilation requires a different OS identity (`nobody` via
> `setpriv`), a scrubbed environment, and process-group control that cannot
> live in the API process. Shared domain logic stays in `crates/common`.

### 2.2 Explicit ownership

Every piece of data MUST have a clearly defined authoritative owner.

Examples:

- PostgreSQL owns account, workspace, membership, project metadata, permissions, and job state.
- The collaboration subsystem owns the live collaborative editing state until it has been safely persisted and materialized.
- The project filesystem or object storage owns materialized project files.
- Git owns version-control history, branches, commits, and repository references.
- Build storage owns generated PDFs, logs, and other build artifacts.

These systems may contain related representations of the same content, but their consistency rules MUST be explicit.

### 2.3 Security boundaries are architectural requirements

User-authored LaTeX and project files MUST be considered untrusted.

The compiler MUST NOT run with the privileges of the main API service. The API MUST NOT expose internal databases, arbitrary host filesystem access, or unrestricted shell execution to users.

Authorization MUST be enforced by the backend for every protected operation, even when the frontend hides unavailable controls.

### 2.4 Real-time collaboration from the beginning

The editor MUST be designed around collaborative editing rather than adding collaboration as an afterthought.

The chosen collaboration protocol, document model, persistence mechanism, and project-file synchronization behavior MUST be validated together before the editor architecture becomes difficult to change.

### 2.5 Portable project data

A project's `.tex`, `.bib`, image, style, and related source files SHOULD remain exportable as ordinary files.

Git repositories SHOULD remain usable outside ThoTeX. Exporting a project MUST NOT require access to a proprietary document format or a running ThoTeX service.

### 2.6 Reproducible builds

A build SHOULD record enough information to explain how its PDF was generated, including:

- Project revision or source snapshot.
- Selected TeX engine.
- Compiler and relevant toolchain versions.
- Package environment identifier.
- Compiler options.
- Build result and diagnostic information.

Reproducibility may be limited by fonts, external resources, timestamps, or non-deterministic packages. The system MUST record known limitations rather than promise byte-for-byte identical PDFs without verification.

---

## 3. High-Level System Architecture

The initial deployment targets a single Linux host running Docker Compose. Components MUST nevertheless have explicit boundaries so that collaboration and compilation can be moved to separate hosts later.

```mermaid
flowchart TB
    Browser["Browser"]
    Proxy["Reverse Proxy / HTTPS"]
    Web["SvelteKit Web Application"]
    API["Rust API"]
    Auth["Authentication and Authorization"]
    Projects["Workspace and Project Modules"]
    Git["Git Service"]
    Jobs["Build Job Orchestrator"]
    Collab["Collaboration Service"]
    DB[("PostgreSQL")]
    ProjectStore[("Project File Storage")]
    RepoStore[("Git Repository Storage")]
    Queue[("Optional Redis / Queue")]
    Worker["Compiler Worker"]
    Tex["Isolated TeX Live Environment"]
    Artifacts[("Build Artifact Storage")]

    Browser --> Proxy
    Proxy --> Web
    Proxy --> API
    Proxy --> Collab

    Web --> API
    Web --> Collab

    API --> Auth
    API --> Projects
    API --> Git
    API --> Jobs

    Auth --> DB
    Projects --> DB
    Projects --> ProjectStore
    Git --> RepoStore
    Jobs --> DB
    Jobs --> Queue
    Collab --> DB
    Collab --> ProjectStore

    Queue --> Worker
    Worker --> Tex
    Worker --> Artifacts
    Worker --> DB
```

The diagram represents logical responsibilities. It does not mandate a separate network service for every Rust module.

### 3.1 Required components

| Component | Responsibility | Initial deployment |
|---|---|---|
| Browser | Editing, collaboration UI, PDF preview, project navigation | User's device |
| SvelteKit frontend | Application routes, UI, editor integration | Web container |
| Rust API | Business logic, authorization, project operations, jobs | API container |
| Collaboration service | Concurrent document editing and synchronization | Separate service or dedicated process |
| PostgreSQL | Relational metadata and durable application state | Database container |
| Project storage | Materialized source files | Private volume or storage service |
| Git storage | Git repositories and version-control objects | Private volume or storage service |
| Compiler worker | Execute builds and collect results | Separate worker container |
| TeX environment | XeLaTeX, latexmk, TeX Live packages, supporting tools | Restricted build environment |
| Artifact storage | PDFs, logs, and build outputs | Private volume or object storage |
| Reverse proxy | TLS termination and request routing | Proxy container |
| Redis or queue | Optional coordination and job delivery | Add only if needed |

### 3.2 Optional components

Redis MUST NOT become the authoritative store for project contents, permissions, or build history.

Redis may support job dispatch, ephemeral coordination, rate limiting, or presence features. If Redis is unavailable, the system MUST behave according to a documented retry or degraded-operation policy.

The application SHOULD initially avoid adding infrastructure that does not solve a demonstrated requirement.

---

## 4. Component Responsibilities

### 4.1 SvelteKit frontend

The frontend is responsible for presentation and client-side interaction.

Primary modules:

- Authentication screens.
- Workspace and project dashboard.
- File tree and file operations.
- CodeMirror 6 editor integration.
- Collaborative editing bindings.
- Collaborator cursors and presence indicators.
- Build controls and diagnostic panels.
- PDF.js preview.
- Source-to-PDF navigation when SyncTeX support is available.
- Graphical Git interface.
- Graphical package manager.
- Project settings and member management.

The frontend MUST NOT be the authority for:

- Permission checks.
- Git remote authorization.
- Compiler sandbox configuration.
- Filesystem path validation.
- Package installation privileges.
- Build resource limits.
- Secret storage.

All security-sensitive decisions MUST be enforced by the backend or the relevant isolated service.

### 4.2 Rust API

The Rust API owns application business logic and acts as the primary trusted entry point for ordinary application operations.

Responsibilities:

- Authentication and session validation.
- Workspace membership and project authorization.
- Project creation, deletion, import, and export orchestration.
- File metadata and safe file operations.
- Build-job creation and status queries.
- Git operation authorization and orchestration.
- Package environment configuration and operation requests.
- Artifact access authorization.
- Audit events and rate limiting.
- Coordination among PostgreSQL, storage, collaboration, and worker components.

The API SHOULD use Axum and Tokio, with SQLx for database access.

Business rules SHOULD remain independent of HTTP handlers and database-specific implementation details where practical.

The API MUST NOT compile arbitrary user projects inside its own process.

### 4.3 Collaboration service

The collaboration subsystem handles concurrent editing and real-time document synchronization.

> **Decision implemented (ADR-013, verified in Phase 1 — see `docs/COLLABORATION_ARCHITECTURE.md` §21).**
> **Option A — Hocuspocus with Yjs** was selected. `services/collab/`
> (Node + TypeScript, Hocuspocus 4.7.1 + `yjs`) listens on `127.0.0.1:1234`.
> Auth: the client sends the ThoTeX session token in the Hocuspocus auth
> message; `onAuthenticate` checks SHA-256(token) → `sessions` (unexpired) →
> `projects.owner_id` (**owner-only** in Phase 1 — ADR-016). Document name is
> `<projectId>:<path>`, validated server-side. Canonical state is one `Y.Text`
> named `"content"`. Persistence: `onLoadDocument` seeds from `files.content`
> once; `onStoreDocument` (debounced 2 s/10 s) upserts `files` — this upsert is
> the snapshot contract the compiler worker reads. Option B (Rust `yrs`)
> remains a documented future migration path (same Yjs wire protocol, no
> browser changes needed).

The collaboration service MUST:

- Authenticate connections.
- Authorize access to each workspace and project.
- Prevent cross-project document access.
- Support reconnecting clients and state recovery.
- Persist updates according to an explicit durability policy.
- Handle client disconnection without corrupting document state.
- Support safe project-file materialization.
- Expose only the minimum operational information necessary.

Presence information, such as cursors and online status, is ephemeral and MUST NOT be treated as authoritative project content.

### 4.4 Compiler worker

The compiler worker consumes build requests and runs LaTeX compilation inside a restricted execution environment.

Responsibilities:

1. Receive a validated build request.
2. Obtain the exact authorized source snapshot.
3. Prepare a temporary build workspace.
4. Select the configured engine and package environment.
5. Execute the compiler under resource and security limits.
6. Capture logs and generated files.
7. Validate and publish allowed artifacts.
8. Report the result to the application.
9. Clean up temporary files.

The worker MUST NOT trust filenames, paths, TeX commands, or package metadata supplied by the browser.

A compiler process MUST NOT inherit unrestricted access to application credentials, database credentials, the Docker socket, or other users' files.

### 4.5 PostgreSQL

PostgreSQL stores durable relational application data.

It SHOULD contain:

- User and session metadata.
- Workspaces and memberships.
- Projects and configuration.
- Build-job records.
- Artifact metadata.
- Package environment references.
- Git remote configuration metadata.
- Audit events.
- Collaboration persistence metadata where appropriate.

Large PDFs and large project-file contents SHOULD NOT be stored as ordinary relational rows by default unless a tested design justifies that choice.

Use SQL migrations and explicit transactions for related state changes.

### 4.6 Project file storage

Project storage contains the materialized source files used for browsing, exporting, and compiling.

Possible implementations include:

- Private local filesystem volumes for the initial single-host deployment.
- Object storage for later deployments where appropriate.

The initial choice MUST be validated against concurrent file operations, backup and restore, Git integration, and collaboration persistence.

Project files MUST NOT be exposed through an unrestricted static web-server directory.

### 4.7 Git service

The Git service coordinates safe Git operations for authorized projects.

It MUST:

- Validate the requesting user's permissions.
- Restrict operations to the intended repository.
- Avoid constructing shell commands by concatenating user-controlled strings.
- Apply timeouts and resource limits.
- Validate remote URLs and credential handling.
- Prevent accidental access to other repositories.
- Report conflicts and failures without silently discarding work.

Git execution MAY use the Git CLI through Rust process APIs, provided process invocation, arguments, environment, paths, and credentials are controlled.

Git operations SHOULD run outside the HTTP request's critical path when they may take significant time.

### 4.8 Reverse proxy

The reverse proxy terminates HTTPS and routes traffic to internal services.

It MUST support WebSocket upgrades for the collaboration service and configure appropriate connection timeouts.

It MUST NOT expose PostgreSQL, Redis, compiler internals, or private storage directly to the public internet.

---

## 5. Deployment and Network Boundaries

### 5.1 Initial Docker Compose topology

The initial deployment SHOULD contain:

- `web`
- `api`
- `collaboration`
- `postgres`
- `compiler-worker`
- `reverse-proxy`

Optional services:

- `redis`
- An external object-storage service
- A monitoring or log-collection service

The actual number of containers MAY differ from this logical list. For example, a Rust collaboration implementation could be deployed as a separate process using shared application code.

### 5.2 Network separation

Recommended logical network boundaries:

- **Public ingress:** Reverse proxy receives external HTTPS requests.
- **Application network:** Web, API, and collaboration services communicate internally.
- **Data network:** Database and private storage are accessible only to authorized internal services.
- **Build isolation boundary:** Compiler execution environments have restricted connectivity and restricted filesystem access.

These boundaries SHOULD be expressed through Docker networks, container permissions, mounts, and firewall rules where supported.

A Docker network alone is not a sufficient compiler sandbox.

### 5.3 External access

Only the reverse proxy SHOULD expose public HTTP/HTTPS ports by default.

PostgreSQL, Redis, and worker-control endpoints MUST NOT be published to the host's public interfaces.

Administrative database access, if required, SHOULD use a controlled private network, SSH tunnel, or equivalent authenticated access mechanism.

### 5.4 Cloudflare Tunnel

Cloudflare Tunnel MAY be used as an alternative ingress arrangement when the deployment does not need publicly exposed inbound ports.

The selected topology MUST ensure that HTTPS, WebSocket upgrades, authentication cookies, and forwarded headers are configured correctly.

The tunnel configuration MUST NOT bypass application-level authentication or authorization.

---

## 6. Data Ownership and Consistency

### 6.1 Separate representations of project content

ThoTeX may hold project content in several representations:

1. Live collaborative document state.
2. Materialized source files.
3. Git commits and branches.
4. Immutable build source snapshots.
5. Generated build artifacts.

These representations serve different purposes and MUST NOT be treated as interchangeable.

### 6.2 Recommended conceptual model

- Live collaborative state is optimized for concurrent editing.
- Materialized files represent the current filesystem view of the project.
- Git records version-control history.
- Build snapshots capture the exact inputs used for a compilation.
- Artifacts represent the output of a specific build.

The system MUST define how updates flow between these representations and how it recovers when one step fails.

### 6.3 Materialization flow

```mermaid
sequenceDiagram
    participant Browser
    participant Collab as Collaboration Service
    participant Persist as Durable Collaboration Storage
    participant Files as Project File Storage
    participant API
    participant Worker as Compiler Worker

    Browser->>Collab: Document updates
    Collab->>Persist: Persist collaborative state
    Collab->>Browser: Acknowledge synchronized state
    Collab->>Files: Materialize current file version
    Browser->>API: Request build
    API->>Files: Resolve consistent source snapshot
    API->>Worker: Submit build request
    Worker->>Worker: Compile isolated snapshot
```

This sequence is conceptual. The exact persistence ordering and acknowledgement semantics MUST be defined during the collaboration proof of concept.

### 6.4 Durability requirement

The application MUST define what it means for an edit to be saved.

At minimum, the design must distinguish:

- An edit visible only in a local browser buffer.
- An edit synchronized to the collaboration service.
- An edit durably persisted.
- An edit materialized into the project filesystem.
- An edit committed to Git.

A successful synchronization acknowledgement MUST NOT be presented as a durable-save guarantee unless the chosen implementation actually provides that guarantee.

The UI SHOULD communicate pending synchronization or persistence failures.

### 6.5 Build consistency

A build MUST compile a consistent snapshot rather than read files that are changing unpredictably during compilation.

The system SHOULD record a source snapshot identifier or equivalent immutable revision reference.

If a project changes while a build is running, the current build MAY complete using its original snapshot. The UI SHOULD identify which revision was compiled.

---

## 7. Project Filesystem and Path Safety

### 7.1 Project layout

A project's materialized filesystem may resemble:

```text
project/
├── main.tex
├── references.bib
├── chapters/
│   ├── introduction.tex
│   └── conclusion.tex
├── figures/
├── styles/
└── .thotex/
    └── project-config.json
```

This is an example, not a mandatory project template.

Internal ThoTeX metadata SHOULD be kept separate from user-visible source files where practical.

### 7.2 Path normalization

All project paths MUST be validated before filesystem access.

The implementation MUST prevent:

- Directory traversal such as `../`.
- Absolute-path escape.
- Symlink escape from the authorized project root.
- Unsafe archive extraction.
- Unexpected access to hidden internal files.
- File overwrite outside the project boundary.

Path validation MUST remain effective after resolving filesystem paths. Lexical string checks alone are insufficient where symlinks or filesystem races may occur.

### 7.3 File operations

Create, rename, move, delete, import, and export operations MUST check project permissions and validate their paths.

Operations that can overwrite or delete substantial content SHOULD provide appropriate confirmation or recovery behavior.

Concurrent operations on the same path MUST have defined conflict semantics.

### 7.4 Import and export

Project archives MUST be treated as untrusted input.

Archive extraction MUST validate entries and reject paths that escape the target directory. Limits SHOULD be enforced for compressed size, extracted size, entry count, and other relevant resource consumption.

Export MUST include only authorized project content and intentionally selected metadata.

---

## 8. Real-Time Collaboration Architecture

### 8.1 Editor model

Use CodeMirror 6 for the source editor.

The editor integration MUST separate:

- Editor state and rendering.
- Collaborative document state.
- Transport and connection management.
- Presence and cursor state.
- Persistence status.
- File selection and lifecycle.

Avoid implementing collaboration by repeatedly replacing the entire editor buffer with server updates. Use the selected CRDT/editor-binding integration so concurrent edits can be merged correctly.

### 8.2 Document identity

Each collaborative document MUST be scoped to an authorized project and a stable file identity or well-defined path identity.

The implementation MUST define what happens when a file is renamed, deleted, restored, or moved while clients still have it open.

A client MUST NOT be able to subscribe to an arbitrary document merely by guessing its identifier.

### 8.3 Conflict handling

Concurrent text edits SHOULD be reconciled through the chosen collaborative document model.

Filesystem operations such as renaming, deleting, or moving files are not equivalent to concurrent text edits and require separate conflict semantics.

The system MUST prevent a stale client from unintentionally recreating a deleted file or overwriting a newer filesystem state.

### 8.4 Reconnection

When a client reconnects, the collaboration service MUST reconcile the client's state with the authoritative persisted document state.

If the document cannot be recovered safely, the system MUST surface an error and preserve recoverable local data where feasible instead of silently replacing it.

### 8.5 Collaboration authorization

Authorization MUST be checked when establishing a connection and whenever the system's design requires revalidation.

The implementation MUST account for membership revocation while a user is connected. Revoking access SHOULD terminate or invalidate affected connections promptly.

### 8.6 Required proof-of-concept tests

The collaboration proof of concept MUST test:

1. Two clients editing the same file concurrently.
2. A third client joining an active session.
3. Reconnection after a temporary network outage.
4. Service restart and document recovery.
5. Concurrent edits followed by file materialization.
6. A user losing workspace access during an active session.
7. A file rename or deletion while another client has it open.
8. Concurrent edits followed by a consistent build snapshot.

The selected architecture MUST NOT be finalized until the required cases pass or the remaining limitations are documented and accepted.

---

## 9. Compilation and Build Pipeline

### 9.1 Build request

A build request SHOULD include:

- Project identifier.
- Authorized source revision or snapshot identifier.
- Selected engine.
- Main document.
- Compiler options from an allowlisted configuration.
- Package environment identifier.
- Requesting user and authorization context.
- Request timestamp and correlation identifier.

The browser MUST NOT be allowed to submit an arbitrary shell command or unrestricted worker configuration.

### 9.2 Job lifecycle

Recommended states:

- `QUEUED`
- `PREPARING`
- `RUNNING`
- `SUCCEEDED`
- `FAILED`
- `CANCEL_REQUESTED`
- `CANCELLED`
- `TIMED_OUT`

State transitions MUST be explicit and validated.

A worker crash MUST NOT leave a job permanently marked as running. The system SHOULD implement leases, heartbeats, timeouts, or equivalent recovery mechanisms.

### 9.3 Compilation sequence

```mermaid
sequenceDiagram
    participant User
    participant API
    participant DB as PostgreSQL
    participant Queue
    participant Worker
    participant Sandbox as Isolated Build Environment
    participant Artifacts

    User->>API: Request compilation
    API->>API: Authorize project access
    API->>DB: Create build job
    API->>Queue: Dispatch job
    Worker->>Queue: Claim job
    Worker->>DB: Mark PREPARING
    Worker->>Sandbox: Provide source snapshot
    Worker->>Sandbox: Run selected engine
    Sandbox-->>Worker: Exit status and outputs
    Worker->>Artifacts: Validate and store artifacts
    Worker->>DB: Record result and artifact metadata
```

The queue may be implemented initially with PostgreSQL-backed job claiming or a separate queue service. That decision MUST be based on delivery guarantees, retry behavior, and implementation complexity.

### 9.4 Compiler environment

XeLaTeX is a supported target engine. TeX Live provides the distribution and packages, while `latexmk` can orchestrate repeated compilation passes.

The implementation MUST distinguish the engine, distribution, package environment, and orchestration tool.

The system SHOULD support engine configuration through validated server-side settings.

### 9.5 Sandbox requirements

Each build MUST execute with:

- A non-root operating-system identity.
- A restricted filesystem view.
- No access to application secrets.
- No access to other users' projects.
- CPU, memory, process-count, disk, and execution-time limits.
- Restricted or disabled network access by default.
- Controlled output and log collection.
- Cleanup of temporary execution state.

User-authored TeX can invoke external programs when shell escape or related functionality is enabled. Such functionality MUST be disabled by default or enabled only through a specifically reviewed, isolated policy.

Container isolation MUST be evaluated against the threat model. A container alone may not provide sufficient isolation for hostile workloads on every deployment.

### 9.6 Artifact publication

Only validated build outputs SHOULD be published.

The worker MUST NOT publish arbitrary filesystem paths or allow generated symlinks to expose host files.

Artifact access MUST be authorized against the project and the requesting user's current permissions.

Build artifacts SHOULD be associated with their source revision and build configuration.

### 9.7 Build diagnostics

Store sufficient information to diagnose failed builds, including exit status and relevant logs.

Logs MUST be treated as untrusted output. The UI MUST safely render log content and avoid interpreting it as executable HTML.

Sensitive values MUST be redacted from logs where feasible.

---

## 10. Graphical Git Architecture

### 10.1 Repository ownership

Each project that enables Git integration SHOULD map to a controlled repository location or an explicitly managed repository reference.

Repository paths MUST be derived from trusted internal identifiers rather than user-supplied paths.

The API MUST validate the user's permission to access the project before starting a Git operation.

### 10.2 Git operation model

Potential operations include:

- Initialize repository.
- Inspect status.
- View diffs.
- Stage selected files.
- Commit changes.
- Create and switch branches.
- View commit history.
- Fetch and pull.
- Push.
- Configure a remote.
- Resolve merge conflicts.

Each operation MUST have an explicit supported scope and failure model.

### 10.3 Long-running operations

Operations that can block or wait on external services SHOULD execute as managed jobs with:

- A timeout.
- A cancellation policy.
- A captured result.
- Safe logging.
- Clear status transitions.

Do not keep an HTTP request open indefinitely while waiting for Git network operations.

### 10.4 Remote security

Remote URLs and credentials are security-sensitive.

The implementation MUST consider:

- Blocking access to loopback, private, link-local, and internal infrastructure destinations unless explicitly allowed.
- Revalidating destinations after DNS resolution where applicable.
- Preventing redirects or URL forms from bypassing policy.
- Avoiding credential leakage through command arguments or logs.
- Preventing repository URLs from becoming an arbitrary server-side network-access mechanism.

Remote validation MUST be robust against DNS rebinding and equivalent address-resolution edge cases.

The exact policy for public Git providers and custom remotes MUST be documented.

### 10.5 Collaboration and Git consistency

Git operations MUST use a consistent view of materialized project files.

Before committing, the system SHOULD ensure that collaborative edits intended for the commit have been durably materialized.

The UI MUST NOT silently discard uncommitted changes when switching branches or checking out a different revision.

Branch switching and merge operations require explicit policies for unsaved buffers and active collaborative sessions.

A safe initial implementation may restrict operations that would overwrite modified files until the user resolves or preserves the changes.

---

## 11. Package Manager and TeX Environments

### 11.1 Product requirement

ThoTeX intends to provide a graphical package manager so users can discover and manage LaTeX packages without manually executing `tlmgr` commands.

The package manager MUST present package operations through a controlled application interface.

### 11.2 Architecture options

The environment model remains a Phase 0 decision.

**Option A — Shared preinstalled environment**

- Packages are installed in a common managed TeX environment.
- Operational overhead is lower.
- Installing or updating packages may affect multiple projects.
- Reproducibility requires explicit version and change management.

**Option B — Versioned package environments**

- Projects reference a defined package environment.
- Environment changes can be versioned or promoted.
- Builds can be associated with specific package sets.
- Storage and environment lifecycle management are more complex.

**Option C — Immutable environment images**

- Build environments are created from pinned images or image layers.
- Builds can reference a specific environment version.
- Environment creation and storage require additional orchestration.

The implementation MAY combine these approaches, but it MUST define the ownership and lifecycle of each environment.

### 11.3 Package operations

Package installation, update, removal, and environment creation MUST be performed by trusted server-side components.

Users MUST NOT receive unrestricted `tlmgr` execution or root privileges inside a shared environment.

Package operations MUST have timeouts, controlled network access, logs, and a recoverable failure policy.

### 11.4 Package metadata

The package interface SHOULD expose available package names, descriptions where available, installation status, versions where supported, and dependency information where reliably available.

The UI MUST distinguish between:

- A package available from a repository.
- A package installed in an environment.
- A package selected for a project.
- A package successfully available to a completed build.

Do not report an installation as successful until the resulting environment has been verified.

### 11.5 Phase 0 validation

Before finalizing the package architecture, verify:

1. XeLaTeX compilation with the intended TeX Live distribution.
2. Package discovery from the chosen repository.
3. Installation and dependency handling.
4. Package environment persistence after restart.
5. Environment selection by a build job.
6. Resource and network controls.
7. Concurrent package operations.
8. Rollback or recovery after a failed operation.

---

## 12. Database and Storage Model

The following is a conceptual model, not a final SQL schema.

### 12.1 Relational entities

| Entity | Purpose |
|---|---|
| `users` | User accounts and profile metadata |
| `sessions` | Authenticated session records |
| `workspaces` | Workspace ownership and settings |
| `workspace_members` | Membership and role assignments |
| `projects` | Project metadata and configuration |
| `project_files` | Optional file metadata and revision information |
| `build_jobs` | Build request, state, and execution metadata |
| `build_artifacts` | Artifact location, source revision, and metadata |
| `git_remotes` | Controlled remote configuration |
| `package_environments` | Environment definitions and version references |
| `package_operations` | Package operation status and logs metadata |
| `audit_logs` | Security-relevant and administrative events |

Additional collaboration tables or records may be required depending on the selected persistence strategy.

### 12.2 Relationships

```mermaid
erDiagram
    USERS ||--o{ WORKSPACES : owns
    WORKSPACES ||--o{ WORKSPACE_MEMBERS : has
    USERS ||--o{ WORKSPACE_MEMBERS : joins
    WORKSPACES ||--o{ PROJECTS : contains
    PROJECTS ||--o{ BUILD_JOBS : requests
    BUILD_JOBS ||--o{ BUILD_ARTIFACTS : produces
    PROJECTS ||--o{ GIT_REMOTES : configures
    PROJECTS ||--o{ PACKAGE_ENVIRONMENTS : references
    USERS ||--o{ BUILD_JOBS : requests
```

The final schema MUST include appropriate foreign keys, indexes, uniqueness constraints, and deletion policies.

### 12.3 Transactions

Related database updates SHOULD be performed in a transaction when they share one database consistency boundary.

External filesystem operations, Git operations, and worker execution cannot generally be made atomic with a PostgreSQL transaction. Those operations MUST use explicit lifecycle states, idempotency, compensating actions, or reconciliation jobs where appropriate.

### 12.4 Large content

Do not place all project source files, PDFs, collaboration updates, and compiler logs into relational rows without measuring the implications.

The storage strategy MUST consider:

- Maximum expected project size.
- Number of active projects.
- Collaboration update volume.
- Artifact retention.
- Backup and restore time.
- Storage growth.
- Access patterns.

---

## 13. API and Service Communication

### 13.1 HTTP API

The Rust API exposes versioned application endpoints.

A proposed API namespace is `/api/v1`.

Responsibilities include:

- Authentication and account operations.
- Workspace and membership operations.
- Project metadata and file operations.
- Build creation and status retrieval.
- Git operation requests and results.
- Package environment management.
- Authorized artifact access.

The detailed endpoint contract belongs in `docs/API.md`.

### 13.2 WebSocket communication

The collaboration connection MUST use an authenticated, authorized protocol.

The implementation MUST define:

- How authentication credentials are provided.
- How project and document identities are verified.
- How origin and cross-site connection policies are enforced.
- How revoked membership affects existing connections.
- How messages are validated and limited.
- How reconnect and persistence work.

WebSocket authorization MUST NOT rely solely on a document identifier supplied by the client.

### 13.3 Internal worker communication

Worker requests MUST carry trusted identifiers and validated build configuration.

The worker MUST obtain source data through a controlled handoff mechanism, not arbitrary client-supplied host paths.

The worker's result MUST be validated before being accepted into the application's durable state.

### 13.4 Idempotency

Operations that may be retried SHOULD define idempotency behavior.

Examples include:

- Creating a build request.
- Publishing a build result.
- Applying a package operation.
- Processing an external Git operation result.

Retries MUST NOT accidentally create duplicate artifacts, apply a destructive operation twice, or overwrite a newer job state.

---

## 14. Authentication and Authorization Boundaries

### 14.1 Backend-enforced authorization

Every protected operation MUST verify:

1. The user has a valid authenticated identity.
2. The relevant workspace or project exists.
3. The user has the required permission.
4. The operation is allowed in the current resource state.

The system MUST deny access by default when authorization information is missing or cannot be verified.

### 14.2 Workspace roles

The initial role model MAY include:

- Owner.
- Admin.
- Editor.
- Viewer.

The precise permission matrix belongs in `MASTER_SPECIFICATION.md` and `docs/SECURITY.md`.

### 14.3 Resource isolation

User-controlled identifiers MUST NOT be treated as proof of authorization.

This rule applies to project IDs, document IDs, build IDs, artifact IDs, Git repository references, and package environment IDs.

### 14.4 Session revocation

Session revocation and membership changes MUST have defined effects on active API requests, collaboration connections, and pending jobs.

A user losing project access MUST NOT retain access to old build artifacts merely because the user previously received their identifiers.

---

## 15. Failure Handling and Recovery

### 15.1 PostgreSQL unavailable

The application SHOULD fail closed for operations that require current authorization or durable writes.

The API MUST NOT claim a write succeeded if the database transaction failed.

### 15.2 Collaboration service unavailable

The editor SHOULD indicate the disconnected state clearly.

The UI MUST distinguish local unsynchronized edits from durably saved edits. It SHOULD preserve recoverable local changes where feasible.

The application MUST NOT silently present offline edits as synchronized.

### 15.3 Compiler worker unavailable

Build requests MAY remain queued if queue durability and retry behavior support that outcome.

The UI MUST expose a useful status instead of leaving jobs indefinitely pending without explanation.

### 15.4 Worker crash

A crashed worker MUST NOT permanently own a job.

The system SHOULD detect expired leases, mark abandoned attempts, and retry only when retrying is safe.

### 15.5 Artifact storage failure

A build MUST NOT be marked fully successful if the expected artifact cannot be published.

The system SHOULD distinguish compilation success from artifact-publication failure when this helps diagnosis.

### 15.6 Git operation failure

The system MUST preserve repository state and report the failure.

If an operation partially changes a repository, the service SHOULD record enough information to reconcile its state rather than assuming the repository is unchanged.

### 15.7 Backup and restore

Backups MUST cover the relational database, project files, Git repositories, collaboration persistence data where independently stored, and required environment metadata.

Artifact backups and retention policies may differ according to their value and storage cost.

The team MUST periodically test restoring a complete project and verifying its files, Git history, permissions, and ability to compile.

---

## 16. Observability

### 16.1 Structured logging

Services SHOULD produce structured logs containing, where applicable:

- Timestamp.
- Service name.
- Log level.
- Request or correlation ID.
- Project and job identifiers.
- Operation type.
- Duration.
- Outcome.
- Error category.

Logs MUST NOT contain passwords, session tokens, private keys, or raw credentials.

Sensitive source content SHOULD NOT be logged by default.

### 16.2 Metrics

Useful initial metrics include:

- API latency and error rate.
- Active collaboration connections.
- Collaboration persistence failures.
- Build queue depth.
- Build duration and failure rate.
- Worker utilization.
- Compiler timeouts.
- Artifact storage usage.
- Git operation failures.
- Database connection saturation.

### 16.3 Health checks

Liveness checks SHOULD establish whether a process is functioning.

Readiness checks SHOULD establish whether the service can accept its intended workload.

A compiler worker SHOULD NOT be marked healthy merely because its process exists if it cannot access the required compiler environment.

Health endpoints MUST NOT disclose secrets or sensitive internal details.

---

## 17. Scaling Strategy

### 17.1 Initial deployment

The initial target is a single-host Docker Compose deployment.

This is appropriate for validating the product and supporting an initial user population, provided resource limits, backups, and isolation are implemented.

The architecture MUST NOT assume that a single host provides high availability.

### 17.2 Horizontal scaling considerations

Before scaling the API or collaboration service across hosts, validate:

- Shared durable project storage.
- Session and authorization behavior.
- Collaboration room ownership and routing.
- Cross-instance presence and document synchronization.
- Job delivery and worker claiming.
- Distributed concurrency control.
- Artifact access across instances.
- Database connection limits.
- Backup and recovery procedures.

A local filesystem path that works on one host MUST NOT be assumed to work across multiple hosts.

### 17.3 Compiler scaling

Compiler workers are the most natural initial candidates for independent scaling because compilation has different resource and security characteristics from ordinary API requests.

Scaling MUST preserve per-user quotas, job ownership, isolation, and fair scheduling.

### 17.4 Avoid premature distributed complexity

Do not introduce Kubernetes, a large microservice fleet, or a complex event-streaming platform solely to anticipate hypothetical future demand.

Adopt additional infrastructure when measured needs justify its operational cost.

---

## 18. Key Architecture Decisions

These decisions MUST be recorded and updated as evidence becomes available.

| Decision | Initial position | Status |
|---|---|---|
| Frontend | SvelteKit + TypeScript | Implemented |
| Editor | CodeMirror 6 | Implemented |
| Backend | Rust + Axum + Tokio | Implemented |
| Database | PostgreSQL + SQLx | Implemented |
| Collaboration | Hocuspocus/Yjs (single instance, owner-only) | Implemented (ADR-013, ADR-016) |
| Collaboration persistence | Durable persistence with defined acknowledgement semantics | Implemented with caveat: `onStoreDocument` debounce ≤10 s; no retry queue (`docs/PHASE1_REPORT.md` §5) |
| Project storage | Phase 1 stores file contents in the `files` table (PostgreSQL), not a filesystem volume; filesystem/object storage deferred | Implemented (deviation from initial position — recorded) |
| Git execution | Controlled Git CLI invocation from Rust | Proposed (Phase 4) |
| Compiler | TeX Live + XeLaTeX (direct argv, no `latexmk` in Phase 1) | Implemented |
| Compiler isolation | Separate worker process, OS-user-level sandbox on dev VM | Implemented (dev); container-grade NOT verified — required for production (ADR-015) |
| Job queue | PostgreSQL-backed queue (`SELECT … FOR UPDATE SKIP LOCKED`) | Implemented |
| Package management | Shared, versioned, or immutable environment model | To be validated (Phase 5) |
| Build snapshots | Consistent immutable source snapshot per build | Implemented (`source_hash` sha256 over sorted path+content) |
| Deployment | Docker Compose on a single host initially | Proposed — NOT validated (no Docker on this VM); dev runs processes directly; public ingress via dashboard-managed Cloudflare tunnel |
| Ingress | HTTPS reverse proxy; optional Cloudflare Tunnel | Partially implemented: `thotex.gutivanian.id` → `localhost:3001` via dashboard-managed tunnel |
| Artifact storage | Private storage with authorized access | Implemented (`artifacts/<build_id>/output.pdf`, owner-only, no retention policy yet) |

### 18.1 Architecture Decision Records

Significant decisions SHOULD be recorded in individual files under `docs/adr/`.

Recommended initial ADRs:

- `0001-modular-monolith.md`
- `0002-collaboration-engine.md`
- `0003-project-storage.md`
- `0004-build-job-queue.md`
- `0005-compiler-isolation.md`
- `0006-package-environment-model.md`
- `0007-build-snapshot-consistency.md`

Each ADR SHOULD contain:

1. Context and problem.
2. Requirements.
3. Options considered.
4. Decision.
5. Reasons for the decision.
6. Consequences and trade-offs.
7. Validation evidence.
8. Conditions that would justify revisiting the decision.

Do not create an ADR claiming a choice is final before the relevant experiment or review has occurred.

---

## 19. Phase 0 Architecture Validation

> **Completed 2026-10-16.** The experiments below were executed and recorded in
> `docs/PHASE0_REPORT.md` (§3, R-11–R-15) and `docs/DECISIONS.md` (ADR-011–ADR-014).
> Phase 1 additionally built the real worker and live collaboration wiring
> (`docs/PHASE1_REPORT.md`). The compiler and package-environment items below
> that remain open are marked.

Before implementing the full product, the AI agent MUST complete small experiments that reduce the largest architectural risks.

### 19.1 Collaboration proof of concept

Demonstrate:

- Two or more clients editing one document.
- Concurrent edits without lost updates.
- Persistence and restart recovery.
- Correct file materialization.
- Authentication and project authorization.
- Reconnection after network interruption.
- Consistent source snapshots for compilation.

Document the selected library, protocol, limitations, and integration approach.

### 19.2 Compiler proof of concept

Demonstrate:

- TeX Live availability in the intended environment.
- Successful XeLaTeX compilation.
- `latexmk` execution for a representative project.
- PDF and log collection.
- Timeouts and resource limits.
- Non-root execution.
- Restricted filesystem access.
- Network restrictions.
- Cleanup after successful and failed builds.

### 19.3 Package environment proof of concept

Demonstrate:

- Package discovery.
- Installation and dependency handling.
- Environment persistence.
- Reuse by a build worker.
- Safe failure and recovery.
- A practical strategy for environment updates and reproducibility.

### 19.4 Storage and Git proof of concept

Demonstrate:

- Project creation and file persistence.
- Safe path validation.
- Git initialization and commits.
- Correct handling of materialized collaborative edits.
- A consistent build snapshot.
- Export and restoration of a representative project.

### 19.5 Exit criteria

Phase 0 is complete when:

- Major architecture risks have been tested.
- Collaboration and compiler designs have evidence supporting them.
- Package environment trade-offs are documented.
- Storage and Git boundaries are understood.
- Security constraints are practical to implement.
- The necessary ADRs are updated.
- The implementation plan reflects the actual decisions.

If a proof of concept fails, revise the design and document the reason. Do not continue blindly with an architecture that has not met its required criteria.

---

## 20. Guidance for the AI Coding Agent

When implementing ThoTeX, the agent MUST:

1. Read `MASTER_SPECIFICATION.md`, `AGENTS.md`, `README.md`, and `docs/IMPLEMENTATION_PLAN.md`.
2. Read this architecture document before modifying system boundaries.
3. Inspect the existing repository and Git state before making changes.
4. Verify the current implementation instead of assuming it matches this proposal.
5. Complete Phase 0 validation before locking in high-risk architectural decisions.
6. Implement one verifiable vertical slice at a time.
7. Keep API, collaboration, and compiler responsibilities distinct.
8. Enforce authorization and resource isolation on the server side.
9. Add tests for failure behavior, not just the happy path.
10. Update the relevant architecture documentation and ADRs when evidence changes a decision.
11. Avoid adding dependencies or services without a clear requirement.
12. Report what is implemented, what is tested, what remains unverified, and what should happen next.

### Final architectural rule

**Correctness, isolation, durability, and recoverability take precedence over implementation convenience.**

ThoTeX should remain understandable and maintainable as it grows from a single-host MVP into a multi-user platform. Every new subsystem must have a clear owner, a defined security boundary, explicit failure behavior, and tests that demonstrate its essential guarantees.
