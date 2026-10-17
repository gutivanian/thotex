# ThoTeX — Master Product, Architecture & Implementation Specification

**Document type:** Master Specification  
**Project:** ThoTeX  
**Status:** Initial specification  
**Primary audience:** AI coding agents, software engineers, maintainers  
**Primary language:** English for technical consistency  
**Frontend:** SvelteKit + TypeScript  
**Backend:** Rust  
**Deployment:** Docker Compose, self-hostable, multi-user  
**Core requirement:** Real-time collaborative LaTeX editing from the beginning

---

## 1. Instructions for the AI Coding Agent

You are the primary software engineering agent responsible for designing, implementing, testing, and documenting ThoTeX.

Your responsibility is not merely to produce code that compiles. You must build a secure, maintainable, reliable, and usable collaborative LaTeX platform.

### 1.1 Engineering principles

Follow these principles throughout development:

1. **Correctness before complexity.** Prefer a smaller, verified implementation over a large, fragile implementation.
2. **Security by default.** Treat LaTeX documents, uploaded archives, Git repositories, package definitions, and compilation inputs as untrusted.
3. **Modular architecture.** Separate domain logic, infrastructure, API handlers, background jobs, and frontend presentation.
4. **Real-time collaboration from the beginning.** Do not postpone the collaboration architecture until after implementing a single-user editor.
5. **Reproducible builds.** Compilation environments must be identifiable and reproducible as far as reasonably possible.
6. **No hidden failures.** Report actionable errors and provide structured logs.
7. **Documentation must match implementation.** Update documentation whenever a meaningful architectural or behavioral decision changes.
8. **Verify before claiming.** Never claim a feature works unless its behavior has been tested.
9. **Incremental delivery.** Implement the project in small, verifiable phases.
10. **Explicit trade-offs.** Record important decisions, alternatives, and reasons.

### 1.2 Rules for modifying the repository

Before implementing features:

- Inspect the existing repository and identify its current state.
- Read `MASTER_SPECIFICATION.md`, `AGENTS.md`, and `README.md` if available.
- Identify existing conventions, dependencies, configuration, tests, and unfinished work.
- Avoid overwriting or deleting user-created files without justification.
- Avoid introducing dependencies before checking whether an existing dependency already solves the problem.
- Pin or constrain dependency versions appropriately and commit lockfiles.
- Use database migrations for schema changes.
- Never place secrets in source code, example configuration, frontend bundles, or logs.
- Never disable security controls simply to make a test pass.
- Never expose internal database, Redis, compiler, or collaboration-service ports unnecessarily.

If a requirement is ambiguous, investigate the available options, select a sensible default when safe, and document the decision. Ask for clarification only when a decision materially affects security, cost, compatibility, or product direction and cannot reasonably be made by the agent.

### 1.3 Mandatory verification

For each implementation phase:

1. Run formatting and static checks.
2. Run relevant unit and integration tests.
3. Build the affected applications and services.
4. Test the feature through its actual integration boundary.
5. Document known limitations.
6. Update the implementation checklist.

Do not silently skip failed tests. Explain failures and distinguish environmental problems from implementation defects.

---

## 2. Product Vision

ThoTeX is a browser-based LaTeX writing and research platform inspired by desktop LaTeX editors and collaborative online writing tools.

Its goal is to combine the power and control of a desktop LaTeX environment with the accessibility and collaboration of a modern web application.

Users should be able to write scientific documents, compile them into PDFs, manage dependencies, collaborate with other people, and use Git through a graphical interface without requiring extensive command-line knowledge.

### 2.1 Product objectives

ThoTeX must aim to provide:

- A powerful browser-based LaTeX source editor.
- Real-time collaborative editing.
- XeLaTeX compilation using a TeX Live-based environment.
- Integrated PDF preview and compilation diagnostics.
- Project and file management.
- Graphical Git operations.
- A graphical LaTeX package-management workflow.
- User accounts and project-level permissions.
- Self-hosting through Docker Compose.
- Secure compilation of untrusted documents.
- A clean, accessible, responsive user interface.

### 2.2 Product philosophy

ThoTeX should make advanced LaTeX workflows accessible without hiding their underlying power.

Users should not need to understand Docker, Linux permissions, Git commands, TeX Live internals, or backend infrastructure to perform ordinary writing tasks.

Advanced users must still be able to access source files, control compilation settings, inspect logs, and work with standard Git repositories.

### 2.3 Target users

Primary users include:

- Students writing theses and dissertations.
- Researchers writing academic papers.
- Lecturers and research groups.
- Technical writers.
- Users familiar with LaTeX who want a browser-based workflow.
- Self-hosting individuals, laboratories, and institutions.

### 2.4 Core product constraints

- The application is multi-user.
- Real-time collaboration is a foundational feature.
- The frontend and backend are separate applications.
- Rust is the primary backend language.
- SvelteKit and TypeScript are the primary frontend technologies.
- LaTeX compilation runs outside the main API process.
- The platform must support XeLaTeX.
- Projects should remain portable as ordinary files and, when enabled, ordinary Git repositories.
- The initial deployment target is Docker Compose.
- External managed services must not be mandatory for a basic self-hosted deployment.

---

## 3. Scope and Priorities

Use the following priorities to control scope.

### 3.1 P0 — Foundational requirements

P0 features are required for the first usable release.

- User registration and authentication.
- Workspace and project management.
- Project membership and authorization.
- File and folder management.
- LaTeX source editing.
- Real-time collaborative editing.
- Collaboration reconnection and persistence.
- XeLaTeX compilation.
- Build logs and structured error reporting.
- PDF preview.
- Basic project import and export.
- Graphical Git operations.
- Graphical package-management workflow.
- Secure compilation isolation.
- Docker Compose deployment.
- Database migrations and backup procedures.
- Automated tests for critical functionality.

### 3.2 P1 — Important enhancements

- Source-to-PDF navigation using SyncTeX.
- Rich compilation diagnostics and error navigation.
- Branch comparison and merge assistance.
- Project templates.
- Collaboration cursors and presence indicators.
- Comments and review workflows.
- Build history and artifact retention policies.
- Project-level compilation configuration.
- Improved package and environment management.
- Usage quotas and administrative controls.
- Import/export support for common project archive formats.

### 3.3 P2 — Future enhancements

- Institutional single sign-on.
- External reference-manager integrations.
- Advanced review and approval workflows.
- Optional AI-assisted writing and document operations.
- Template marketplace.
- Additional TeX engines.
- Advanced administrative analytics.
- Distributed compilation workers.
- Horizontal scaling beyond a single-host deployment.

Do not implement P1 or P2 features at the expense of security, correctness, or P0 stability.

---

## 4. Technology Stack

The following stack is the default implementation direction. Validate compatibility during the initial proof of concept before committing to major architectural dependencies.

### 4.1 Frontend

- SvelteKit.
- TypeScript.
- Vite.
- CodeMirror 6 for source editing.
- PDF.js for browser-based PDF rendering.
- A consistent accessible component system.
- A typed API client.
- A dedicated collaboration client compatible with the chosen document synchronization protocol.

Use Svelte stores or the appropriate Svelte reactivity mechanisms for local UI state. Avoid introducing a global state-management framework without a demonstrated need.

### 4.2 Backend

- Rust stable.
- Tokio for asynchronous execution.
- Axum for HTTP and WebSocket APIs where appropriate.
- SQLx for database access.
- PostgreSQL as the primary relational database.
- Serde for serialization and deserialization.
- Tracing for structured logging and diagnostics.
- A maintained authentication and cryptography ecosystem with secure defaults.

Use Cargo workspaces to organize backend crates.

### 4.3 Collaboration

Evaluate two implementation paths:

**Option A: Dedicated Yjs-compatible collaboration service**

Use a maintained collaboration server, such as Hocuspocus, if its protocol, persistence, and authentication requirements meet the product's needs.

**Option B: Rust-native collaboration**

Evaluate `yrs` for a Rust-based implementation compatible with the required Yjs document model and client protocol.

The initial proof of concept must establish:

- Svelte client compatibility.
- Simultaneous editing by at least two browser sessions.
- Persistence and recovery after disconnection.
- Authentication and project authorization.
- Recovery after a collaboration-service restart.
- Defined behavior when a project is accessed by multiple users concurrently.

Choose one implementation for the MVP and document the decision. Do not implement two competing collaboration backends in parallel.

### 4.4 Compilation

- TeX Live.
- XeLaTeX.
- `latexmk` where appropriate.
- A dedicated compiler worker or isolated compilation service.
- PDF and log artifact management.
- Optional SyncTeX support.

Verify package availability and compilation behavior in the actual container image.

### 4.5 Infrastructure

- Docker Compose.
- PostgreSQL.
- Optional Redis for queues, coordination, rate limits, or ephemeral state when justified.
- A reverse proxy supporting HTTP, WebSocket upgrades, and secure TLS termination.
- Optional Cloudflare Tunnel for deployments that do not expose an inbound application port directly.

Redis must not become the authoritative store for project files or collaborative document history.

### 4.6 Dependency management

- Commit Cargo lockfiles for deployable Rust applications.
- Commit the frontend package-manager lockfile.
- Pin production container images to deliberate versions or digests.
- Prefer maintained dependencies with suitable licenses and security histories.
- Document licensing implications for the full dependency stack.

---

## 5. System Architecture

Use a modular architecture with clear service boundaries.

The initial production deployment may run on one host. The architecture must nevertheless isolate the main API from compilation workloads and support a future move to separate workers.

### 5.1 Logical services

**Web application**

Serves the SvelteKit application and handles client-side interaction.

**Rust API**

Responsible for authentication, authorization, workspace and project management, file operations, job creation, Git orchestration, and application metadata.

**Collaboration service**

Maintains active collaborative sessions, synchronizes document changes, manages presence, and persists recoverable collaboration state.

**Compiler worker**

Processes compilation jobs in an isolated environment. It must not share the API process's privileges.

**PostgreSQL**

Stores users, memberships, project metadata, job records, environment metadata, and other structured application data.

**Artifact storage**

Stores build outputs and retained artifacts. A local filesystem volume is acceptable for the initial single-host deployment if access controls, capacity limits, backup, and retention are defined.

**Optional Redis**

Supports job coordination or transient state when necessary. Its role must be explicit.

### 5.2 Request and build flow

A normal compilation should follow this flow:

1. The frontend sends a build request to the Rust API.
2. The API authenticates the user and verifies project-level permission.
3. The API creates a build-job record.
4. The job is placed into the configured queue or dispatch mechanism.
5. A compiler worker receives the job.
6. The worker prepares a controlled project snapshot and compilation environment.
7. XeLaTeX or `latexmk` runs within resource and security limits.
8. The worker records the exit status and produces the permitted artifacts.
9. The job status and artifact metadata are updated.
10. The frontend receives status updates and displays the resulting PDF or actionable errors.

The API must not wait synchronously for a potentially long compilation request.

### 5.3 Architectural boundaries

- Domain logic must not depend directly on Axum handlers.
- Database access must not leak SQL implementation details into domain entities.
- Compilation must not execute inside the API process.
- Git commands must be invoked through a controlled service.
- Collaboration authorization must be enforced on the server, not solely in the frontend.
- External processes must not be launched using untrusted shell command strings.
- User-provided paths must be validated and confined to their authorized project roots.

---

## 6. Repository Structure

Use a Cargo workspace and keep the frontend, infrastructure, and documentation clearly separated.

```text
thotex/
├── MASTER_SPECIFICATION.md
├── AGENTS.md
├── README.md
├── Cargo.toml
├── Cargo.lock
├── package.json
├── pnpm-lock.yaml
├── apps/
│   └── web/
│       ├── src/
│       │   ├── routes/
│       │   ├── lib/
│       │   │   ├── components/
│       │   │   ├── editor/
│       │   │   ├── collaboration/
│       │   │   ├── pdf/
│       │   │   ├── git/
│       │   │   └── api/
│       │   └── app.html
│       ├── static/
│       └── package.json
├── crates/
│   ├── api/
│   ├── domain/
│   ├── auth/
│   ├── workspaces/
│   ├── projects/
│   ├── storage/
│   ├── collaboration/
│   ├── git_service/
│   ├── compiler/
│   ├── package_manager/
│   ├── jobs/
│   └── common/
├── workers/
│   └── compiler-worker/
├── services/
│   └── collaboration/
├── migrations/
├── packages/
│   └── shared-types/
├── infra/
│   ├── docker/
│   ├── compose/
│   └── proxy/
├── tests/
│   ├── integration/
│   ├── security/
│   └── e2e/
└── docs/
    ├── ARCHITECTURE.md
    ├── IMPLEMENTATION_PLAN.md
    ├── API.md
    ├── DATABASE.md
    ├── SECURITY.md
    ├── TESTING.md
    └── DEPLOYMENT.md
```

This is a target structure, not a requirement to create empty files or crates immediately. Introduce each module when its responsibilities are sufficiently clear.

### 6.1 Workspace strategy

Start with a small number of compilable Rust crates. Additional crates should be created when they establish a meaningful boundary, independent testing target, or reusable interface.

Do not create a separate crate for every trivial utility.

The initial API may be a modular monolith. Compilation and collaboration should remain independently deployable processes when their workloads or security needs justify it.

---

## 7. Frontend Product Experience

The interface should feel like a professional writing and development environment rather than a generic administrative dashboard.

### 7.1 Primary application layout

The editor workspace should support:

- A project and file explorer.
- A central LaTeX editor.
- A PDF preview panel.
- A compilation status and diagnostics panel.
- Collaboration presence indicators.
- Project-level actions.
- Git and package-management interfaces.

Users should be able to resize panels, collapse secondary panels, and adapt the workspace to different screen sizes.

### 7.2 Required routes

Suggested routes:

- `/login`
- `/register`
- `/dashboard`
- `/workspaces/[workspaceId]`
- `/projects/[projectId]`
- `/projects/[projectId]/settings`
- `/projects/[projectId]/git`
- `/projects/[projectId]/packages`
- `/settings/profile`

Use the actual routing conventions supported by the selected SvelteKit version.

### 7.3 UI quality requirements

- Consistent spacing, typography, colors, and interaction patterns.
- Loading, empty, error, success, and disabled states.
- Accessible keyboard navigation.
- Clear focus indicators.
- Responsive layouts.
- Useful confirmation dialogs for destructive actions.
- Non-blocking feedback for background jobs.
- Actionable error messages.
- No dead buttons or placeholder controls presented as working features.

Do not rely on color alone to communicate build status, permission, or errors.

### 7.4 Editor interaction requirements

- Syntax highlighting for LaTeX.
- Line numbers.
- Search and replace.
- Undo and redo.
- Keyboard shortcuts.
- Multiple open files or tabs.
- Unsaved and synchronization status indicators.
- Useful cursor and selection behavior.
- Diagnostics linked to source locations where possible.

Use CodeMirror's extension architecture rather than implementing an editor from scratch.

---

## 8. Real-Time Collaboration

Real-time collaboration is a core requirement, not an optional enhancement.

### 8.1 Collaboration capabilities

The system should support:

- Multiple users editing the same project concurrently.
- Near-real-time propagation of edits.
- Presence indicators.
- Collaborative cursors where supported.
- Reconnection after network interruptions.
- Persistence of recoverable document state.
- Authorization for joining and modifying collaborative sessions.
- Graceful handling of service restarts.
- Consistent recovery when a user opens a project from another browser session.

### 8.2 Data model and consistency

Choose a CRDT-based document synchronization approach compatible with the selected client and collaboration server.

The implementation must clearly distinguish:

- The current in-memory editor state.
- Persisted collaborative document state.
- The project's ordinary files.
- Git commits and repository history.
- Generated build artifacts.

Do not treat every keystroke as an independent Git commit.

### 8.3 Saving and file synchronization

Define a reliable mechanism for materializing collaborative document state into ordinary project files.

The mechanism must prevent incomplete or conflicting writes from silently corrupting project files. Use atomic writes or an equivalent safe strategy where applicable.

### 8.4 Collaboration security

- Validate session identity on the server.
- Check workspace membership and project permission.
- Revalidate authorization when necessary for long-lived connections.
- Prevent users from subscribing to unauthorized document channels.
- Apply message-size and connection limits.
- Protect against malformed or excessively expensive updates.
- Avoid trusting project IDs supplied by the client without authorization checks.

### 8.5 Acceptance criteria

Two authenticated browser sessions must be able to edit the same document concurrently and observe each other's changes.

After a forced disconnect and subsequent reconnection, the users must recover a consistent document state.

After a collaboration-service restart, persisted changes must remain recoverable within the documented persistence guarantees.

---

## 9. LaTeX Compilation

Compilation must be implemented as a managed background workload.

### 9.1 Initial engine support

XeLaTeX is the initial required engine.

The compiler environment must include the necessary TeX Live components and tools. Verify actual compilation rather than assuming that the presence of a binary proves the environment is complete.

### 9.2 Build request

A build request should identify:

- The project.
- The selected main `.tex` file.
- The requested engine.
- Permitted compilation options.
- The environment or package profile.
- Any relevant build configuration.

The server must validate all user-supplied options against an explicit policy.

### 9.3 Job state

Suggested states:

- `queued`
- `preparing`
- `running`
- `succeeded`
- `failed`
- `cancelled`
- `timed_out`

Define allowed transitions and ensure that terminal states cannot be accidentally overwritten by late worker messages.

### 9.4 Build artifacts

Support, as appropriate:

- Compiled PDF.
- Standard output and error logs.
- Parsed diagnostics.
- Auxiliary build metadata.
- SyncTeX data.
- Build duration and exit status.

Avoid retaining unnecessary intermediate files indefinitely.

### 9.5 Resource limits

Every compilation must have explicit limits for:

- Execution time.
- Memory.
- CPU usage where supported.
- Process count.
- Output size.
- Temporary storage.
- Concurrent jobs per user and per host.

The limits must be configurable by deployment administrators.

### 9.6 Compiler isolation

The compiler must not:

- Run as root.
- Access the Docker socket.
- Read API secrets or database credentials.
- Modify arbitrary host files.
- Access other users' project directories.
- Access internal infrastructure unnecessarily.
- Use unrestricted network access by default.

Use a dedicated temporary workspace for each build. Mount only the required project snapshot and permitted output locations.

Do not assume that a container alone makes arbitrary document compilation safe. Apply least privilege, resource limits, filesystem restrictions, and network restrictions.

### 9.7 Build acceptance criteria

A minimal project using XeLaTeX must compile successfully and produce a readable PDF.

A deliberately invalid document must return useful diagnostics without crashing the API.

A compilation that exceeds its time limit must be terminated and marked accordingly.

---

## 10. PDF Preview and Diagnostics

Use PDF.js for browser-based PDF rendering.

### 10.1 Required capabilities

- Display the most recent successful PDF.
- Navigate between pages.
- Zoom in and out.
- Fit to width or page.
- Display the page count.
- Download the PDF where authorized.
- Display build status.
- Show compilation errors and warnings.
- Navigate from a diagnostic to the relevant source location when possible.

### 10.2 Build failure behavior

A failed compilation should not silently replace the last successful PDF with a broken artifact.

Clearly distinguish the most recent successful build from the latest failed attempt.

### 10.3 Artifact access

PDF and log access must be authorized server-side. Do not expose private artifacts through predictable public URLs.

---

## 11. Graphical Git Integration

Git must be accessible through a friendly graphical workflow.

### 11.1 Initial capabilities

- Initialize a repository for a project.
- Display repository status.
- Show changed, staged, and untracked files.
- Stage and unstage changes.
- Create commits.
- Display commit history.
- Inspect diffs.
- Create and switch branches.
- Configure a remote.
- Pull and push.
- Display merge conflicts.
- Provide a safe conflict-resolution workflow.

Prioritize a reliable core workflow before implementing advanced Git functionality.

### 11.2 Execution rules

- Invoke Git through a controlled backend service.
- Never construct shell command strings using untrusted user input.
- Prefer explicit argument arrays and validated options.
- Enforce project-root confinement.
- Use bounded execution time and output size.
- Sanitize remote URLs and validate supported protocols.
- Protect credentials from logs and process listings where possible.
- Do not expose server-side credentials to the frontend.

### 11.3 Remote repository security

Git operations can introduce server-side request forgery and credential risks.

The implementation must consider malicious remote URLs, redirects, local file URLs, internal IP ranges, unusual protocols, submodules, hooks, and credential helpers.

Define an explicit policy for supported remote types and network destinations.

Disable or restrict unsafe Git features when their security implications are not adequately controlled.

### 11.4 Collaboration and Git

Collaborative edits and Git commits are different operations.

The application must define how a consistent project snapshot is produced before committing and how branch changes interact with active collaborative sessions.

Do not silently overwrite unsaved collaborative edits during checkout, pull, merge, or reset operations.

### 11.5 Destructive operations

Require clear confirmation for operations that may discard work.

Display the affected branch or files and explain the consequences before performing destructive actions.

---

## 12. Graphical Package Manager

ThoTeX must provide a graphical interface for discovering and managing LaTeX packages.

### 12.1 Terminology

- **TeX Live:** the TeX distribution.
- **XeLaTeX:** the compilation engine.
- **`tlmgr`:** the TeX Live package manager.

Do not confuse the engine with the distribution or package manager.

### 12.2 User experience

The interface should aim to support:

- Searching for packages.
- Viewing package descriptions and installation status.
- Viewing package dependencies where available.
- Installing permitted packages.
- Removing packages where supported.
- Displaying operation progress.
- Reporting errors and dependency conflicts.
- Displaying the active compilation environment.

### 12.3 Environment strategy

Choose an explicit package strategy before implementing installation workflows.

Evaluate:

1. A shared prebuilt environment.
2. Immutable versioned environments or images.
3. A project-specific package manifest resolved during environment creation.

Prefer reproducible environments over uncontrolled mutation of a shared production TeX Live installation.

Package operations must not allow a user to modify the host system or another user's environment.

### 12.4 Package operation security

- Run package operations outside the API process.
- Validate package identifiers.
- Restrict package sources.
- Limit execution time and resource usage.
- Audit package changes.
- Record the environment version used for each build.
- Do not expose arbitrary shell access through the package interface.

### 12.5 Acceptance criteria

A user must be able to search for a permitted package, request installation through the GUI, observe the operation's status, and compile a project using the resulting environment.

If a chosen environment strategy cannot safely support arbitrary per-project installation, communicate that limitation clearly rather than presenting a nonfunctional package manager.

---

## 13. Data Model

Use PostgreSQL for structured application data.

The following is a conceptual model. Final columns, constraints, indexes, and deletion policies must be documented in `docs/DATABASE.md`.

### 13.1 Core entities

**Users**
- User identity.
- Normalized unique email.
- Password hash or external identity reference.
- Account status.
- Timestamps.

**Sessions**
- Session identifier or token hash.
- User reference.
- Expiration.
- Revocation state.
- Relevant security metadata.

**Workspaces**
- Owner.
- Name.
- Settings.
- Timestamps.

**Workspace memberships**
- Workspace reference.
- User reference.
- Role.
- Membership status.

**Projects**
- Workspace reference.
- Name.
- Main document.
- Compilation settings.
- Repository metadata.
- Environment reference.
- Timestamps.

**Project memberships or access policies**
- Project reference.
- User or group reference as appropriate.
- Explicit permission or role.

Avoid duplicating access models unnecessarily. Define how workspace membership and project-specific permissions interact.

**Build jobs**
- Project reference.
- Requesting user.
- Requested engine and environment.
- Status.
- Start and finish timestamps.
- Exit status.
- Diagnostic metadata.

**Build artifacts**
- Build reference.
- Artifact type.
- Internal storage key.
- Size and checksum where appropriate.
- Retention metadata.

**Collaboration state**
- Document identity.
- Persisted synchronization state or update log.
- Version or checkpoint metadata.
- Timestamps.

**Git metadata**
- Project reference.
- Remote configuration.
- Branch metadata when necessary.
- Credential references, never plaintext secrets.

**Package operations**
- Project or environment reference.
- Requesting user.
- Requested operation.
- Status.
- Result metadata.

**Audit logs**
- Actor.
- Action.
- Resource.
- Timestamp.
- Relevant non-sensitive metadata.

### 13.2 Data integrity

- Use foreign keys where appropriate.
- Add indexes for frequent access patterns.
- Use unique constraints for identities and memberships.
- Use transactions for multi-record state transitions.
- Define deletion and retention policies.
- Avoid storing large PDFs or binary artifacts directly in relational tables unless a clear requirement justifies it.
- Do not store plaintext passwords or access tokens.

### 13.3 Migrations

Every schema change must be represented by a versioned migration.

Production deployment must never depend on manually editing database tables.

---

## 14. Authentication and Authorization

Authentication establishes identity. Authorization determines what an identity may do.

Both must be enforced on the server.

### 14.1 Authentication requirements

- Secure registration and login.
- Password hashing using a suitable modern password-hashing algorithm.
- Session expiration and revocation.
- Secure cookie handling when cookie-based sessions are used.
- CSRF protection where applicable.
- Rate limiting for sensitive endpoints.
- Generic responses where detailed errors could facilitate account enumeration.
- A documented password reset workflow before public production deployment.

Select the session architecture deliberately. Do not mix token storage approaches without a clear security model.

### 14.2 Authorization model

At minimum, support:

- Workspace owner.
- Workspace administrator or manager.
- Project editor.
- Project viewer.

Define which roles may create projects, edit files, compile, use Git, change package environments, invite users, or delete resources.

### 14.3 Authorization acceptance criteria

A user must not be able to read, modify, compile, download, or manage another user's private project by changing an identifier in a request.

Apply this test to HTTP endpoints, WebSocket connections, background jobs, Git operations, and artifact downloads.

---

## 15. API Design

Use a consistent versioned API, such as `/api/v1`.

The following routes are suggestions; adjust them to match the final domain model.

### 15.1 Authentication

- `POST /api/v1/auth/register`
- `POST /api/v1/auth/login`
- `POST /api/v1/auth/logout`
- `GET /api/v1/auth/me`

### 15.2 Workspaces

- `GET /api/v1/workspaces`
- `POST /api/v1/workspaces`
- `GET /api/v1/workspaces/{workspace_id}`
- `PATCH /api/v1/workspaces/{workspace_id}`
- `DELETE /api/v1/workspaces/{workspace_id}`

### 15.3 Projects and files

- `GET /api/v1/workspaces/{workspace_id}/projects`
- `POST /api/v1/workspaces/{workspace_id}/projects`
- `GET /api/v1/workspaces/{workspace_id}/projects`
- `GET /api/v1/projects/{project_id}`
- `PATCH /api/v1/projects/{project_id}`
- `DELETE /api/v1/projects/{project_id}`
- `GET /api/v1/projects/{project_id}/files`
- `POST /api/v1/projects/{project_id}/files`
- `GET /api/v1/projects/{project_id}/files/{file_id}`
- `PATCH /api/v1/projects/{project_id}/files/{file_id}`
- `DELETE /api/v1/projects/{project_id}/files/{file_id}`

Choose file identifiers and path semantics that avoid ambiguous or unsafe path traversal behavior.

### 15.4 Compilation

- `POST /api/v1/projects/{project_id}/builds`
- `GET /api/v1/projects/{project_id}/builds`
- `GET /api/v1/builds/{build_id}`
- `POST /api/v1/builds/{build_id}/cancel`
- `GET /api/v1/builds/{build_id}/logs`
- `GET /api/v1/builds/{build_id}/artifacts/{artifact_id}`

### 15.5 Git

- `GET /api/v1/projects/{project_id}/git/status`
- `GET /api/v1/projects/{project_id}/git/log`
- `GET /api/v1/projects/{project_id}/git/diff`
- `POST /api/v1/projects/{project_id}/git/status`
- `GET /api/v1/projects/{project_id}/git/log`
- `GET /api/v1/projects/{project_id}/git/diff`
- `POST /api/v1/projects/{project_id}/git/stage`
- `POST /api/v1/projects/{project_id}/git/unstage`
- `POST /api/v1/projects/{project_id}/git/commit`
- `GET /api/v1/projects/{project_id}/git/branches`
- `POST /api/v1/projects/{project_id}/git/branches`
- `POST /api/v1/projects/{project_id}/git/checkout`
- `POST /api/v1/projects/{project_id}/git/pull`
- `POST /api/v1/projects/{project_id}/git/push`

### 15.6 Package management

- `GET /api/v1/packages/search`
- `GET /api/v1/projects/{project_id}/packages`
- `POST /api/v1/projects/{project_id}/packages/operations`
- `GET /api/v1/packages/operations/{operation_id}`

### 15.7 API conventions

- Use consistent request and response schemas.
- Validate all inputs.
- Use appropriate HTTP status codes.
- Return structured error responses.
- Include a correlation or request ID.
- Apply pagination to potentially large collections.
- Avoid returning secrets or internal filesystem paths.
- Document permission requirements for every resource endpoint.
- Make retryable operations idempotent where practical.

Generate API documentation from code where feasible, but keep examples and authorization requirements understandable.

---

## 16. Background Jobs

Compilation and potentially expensive Git or package operations must not block the API request for their full duration.

### 16.1 Job requirements

- Persistent job records.
- Defined state transitions.
- Retry policies for appropriate transient failures.
- Timeouts.
- Cancellation where safely supported.
- Per-user and per-project concurrency limits.
- Structured error reporting.
- Worker health checks.
- Recovery behavior after worker restart.
- Monitoring of queue depth and job duration.

### 16.2 Reliability

A worker crash must not leave jobs permanently stuck in a running state without detection.

Define how jobs are leased, reclaimed, marked failed, or retried after a worker failure.

Retries must not duplicate unsafe side effects. Git pushes, package changes, and other non-idempotent operations require particular care.

---

## 17. File Import, Export, and Path Safety

Projects should remain portable.

### 17.1 Required functionality

- Create files and directories.
- Rename and delete files.
- Upload project archives.
- Export projects.
- Preserve normal LaTeX source files.
- Support common project structures.

### 17.2 Archive validation

Treat uploaded archives as untrusted.

Validate:

- Archive entry paths.
- Path traversal attempts.
- Absolute paths.
- Symlinks and other special entries.
- Duplicate or conflicting filenames.
- Excessive file counts.
- Compressed and uncompressed sizes.
- Unexpected file types where policy requires restrictions.

Never extract an archive directly into an unrestricted filesystem location.

### 17.3 File access

All project operations must be confined to the authorized project root.

Prevent path traversal, symlink escapes, race conditions, and accidental access to neighboring projects.

Use stable file identity or carefully validated path semantics when collaboration and Git operations may change project structure concurrently.

---

## 18. Security Requirements

Security is a release requirement, not a later optimization.

### 18.1 Threat model

Consider at least:

- Unauthorized project access.
- Malicious LaTeX source.
- Malicious uploaded archives.
- Path traversal.
- Shell and command injection.
- Git remote abuse and SSRF.
- Malicious or excessive package operations.
- Resource exhaustion.
- WebSocket abuse.
- Session theft.
- CSRF and XSS.
- SQL injection.
- Insecure artifact access.
- Cross-user filesystem access.
- Secret leakage.
- Dependency compromise.
- Backup exposure.

### 18.2 Required controls

- Server-side authorization for all sensitive operations.
- Strict input validation.
- Safe database queries through parameterized interfaces.
- Secure session handling.
- Rate limiting.
- Security headers.
- Restricted CORS policy.
- TLS in production.
- Least-privilege service accounts.
- Internal-only infrastructure ports by default.
- Secure secret injection.
- Structured logs without sensitive content.
- Dependency scanning where practical.
- Backup protection and documented restoration.
- Resource limits for untrusted work.
- Audit records for important security-sensitive actions.

### 18.3 Secrets

Provide an `.env.example` containing placeholder values only.

Never commit real credentials.

Document which environment variables are required, their purpose, and how to rotate them.

Avoid putting secrets into frontend environment variables because values bundled into client code are not secret.

### 18.4 Production security gate

Do not declare the platform production-ready until critical cross-user authorization, compiler isolation, file-access boundaries, session security, backup restoration, and dependency configuration have been tested.

---

## 19. Observability and Operations

Provide enough operational visibility to diagnose problems without exposing private document content.

### 19.1 Logging

Use structured logs with relevant fields, such as:

- Timestamp.
- Severity.
- Service.
- Request or correlation ID.
- User or resource identifiers when appropriate.
- Job ID.
- Operation result.
- Duration.

Avoid logging passwords, session tokens, private keys, or entire source documents by default.

### 19.2 Metrics

Track where practical:

- API request rate and latency.
- API error rate.
- Active collaboration connections.
- Collaboration synchronization failures.
- Queue depth.
- Build duration and success rate.
- Compiler resource consumption.
- Artifact storage usage.
- Database connection health.
- Worker availability.

### 19.3 Health checks

Provide appropriate health and readiness checks.

A process being alive does not necessarily mean it can access PostgreSQL or process jobs. Distinguish liveness from readiness.

### 19.4 Retention

Define retention policies for:

- Build logs.
- Failed build artifacts.
- Successful PDF artifacts.
- Collaboration updates and checkpoints.
- Audit logs.
- Temporary compiler workspaces.

Do not retain unbounded temporary data.

---

## 20. Docker Compose and Deployment

Docker Compose is the initial deployment target.

### 20.1 Expected services

The initial deployment may include:

- `web`
- `api`
- `collaboration`
- `compiler-worker`
- `postgres`
- `redis` when required
- `proxy` when required

Adapt the service list to the selected collaboration and job architecture.

### 20.2 Networking

- Publish only necessary external ports.
- Keep PostgreSQL and Redis on private internal networks.
- Restrict compiler-worker network access.
- Allow only required service-to-service communication.
- Configure WebSocket proxying correctly.
- Use persistent volumes for required durable data.
- Do not mount the Docker socket into application or compiler containers.

### 20.3 Container hardening

Where supported and compatible:

- Run processes as non-root.
- Use read-only root filesystems.
- Drop unnecessary Linux capabilities.
- Apply CPU, memory, and process limits.
- Use explicit health checks.
- Use pinned images.
- Keep build tools out of production runtime images when not needed.

### 20.4 Configuration

Document:

- Required environment variables.
- Database initialization and migrations.
- Volume ownership and permissions.
- TLS termination.
- Domain and reverse-proxy configuration.
- Backup and restore.
- Upgrade and rollback.
- Log inspection.
- Recovery after service restart.

### 20.5 Backup and restore

Back up both structured database data and any durable project, collaboration, or artifact data that cannot be regenerated safely.

Document the recovery order and consistency requirements.

Test restoration into a separate environment. A backup procedure is not verified until restoration has succeeded.

---

## 21. Testing Strategy

Use a layered testing strategy.

### 21.1 Rust tests

- Unit tests for domain logic.
- Input-validation tests.
- Authorization tests.
- Database integration tests.
- Job-state transition tests.
- Git service tests.
- Compiler orchestration tests.
- Path-safety tests.

### 21.2 Frontend tests

- Component tests for critical interactions.
- API-client tests.
- Editor state tests.
- Collaboration connection and recovery tests.
- Build status and error-display tests.
- Accessible interaction tests.

### 21.3 End-to-end tests

At minimum, verify:

1. A user can register or log in.
2. A user can create a workspace and project.
3. A project can contain a valid LaTeX document.
4. Two browser sessions can collaborate on the same document.
5. Changes survive a refresh and supported service restart.
6. A valid project compiles using XeLaTeX.
7. The generated PDF can be viewed.
8. A failed build displays useful diagnostics.
9. Git status and commit workflows work.
10. Package operations respect the selected environment model.
11. Unauthorized users cannot access project files, builds, logs, or artifacts.
12. Archive extraction cannot escape the project root.
13. Compilation timeouts terminate the workload.
14. Backup restoration recovers the documented data set.

### 21.4 Security tests

Include adversarial test cases for:

- Cross-user access.
- Invalid identifiers.
- Path traversal.
- Malicious archive entries.
- Malformed collaboration messages.
- Unauthorized WebSocket subscriptions.
- Mixed git histories.
- Malicious Git remote configurations.
- Compiler resource exhaustion.
- Artifact URL guessing.
- Session expiration and revocation.

### 21.5 Quality gates

A phase is not complete merely because the application starts.

Define phase-specific acceptance criteria and preserve evidence of relevant test results.

---

## 22. Implementation Roadmap

Implement in the following order. Reorder only when a documented dependency or verified technical constraint requires it.

### Phase 0 — Repository audit and technical proof of concept

Tasks:

- Inspect the repository.
- Establish Rust and SvelteKit foundations.
- Validate the PostgreSQL connection.
- Verify XeLaTeX in the intended compiler image.
- Verify PDF.js rendering.
- Evaluate Yjs-compatible collaboration with two browser sessions.
- Test persistence and recovery after a collaboration-service restart.
- Record architecture decisions and unresolved risks.

**Exit criteria:** The main technology choices have been tested together, not merely evaluated independently.

### Phase 1 — Project foundation

Tasks:

- Establish workspace and project data models.
- Implement migrations.
- Implement authentication.
- Implement authorization.
- Create the dashboard.
- Implement project creation and file operations.
- Establish the initial Docker Compose environment.

**Exit criteria:** Authenticated users can create and access only the resources they are authorized to use.

### Phase 2 — Editor and collaboration

Tasks:

- Integrate CodeMirror 6.
- Implement project file navigation.
- Integrate the chosen collaboration protocol.
- Implement presence indicators.
- Persist and recover collaborative state.
- Handle reconnects and concurrent edits.

**Exit criteria:** Two users can edit a document concurrently without silent loss of committed collaborative changes.

### Phase 3 — Compilation and PDF

Tasks:

- Implement the build-job model.
- Implement the worker dispatch mechanism.
- Add isolated XeLaTeX compilation.
- Capture logs and diagnostics.
- Store build artifacts.
- Integrate PDF.js.
- Implement timeouts and cancellation where supported.

**Exit criteria:** Valid projects compile, invalid projects produce actionable diagnostics, and untrusted builds remain isolated.

### Phase 4 — Graphical Git

Tasks:

- Implement repository initialization.
- Add status and diff views.
- Add staging and commit operations.
- Add branch management.
- Add remote operations with explicit security controls.
- Define safe behavior for active collaborative sessions during Git changes.

**Exit criteria:** Users can complete the supported Git workflow through the interface without requiring ordinary Git commands.

### Phase 5 — Package manager

Tasks:

- Select the package-environment strategy.
- Implement package search.
- Implement package metadata and status.
- Add isolated package operations.
- Track environment versions.
- Connect project builds to the selected environment.

**Exit criteria:** Package operations work through the GUI and their results can be reproduced or identified by environment version.

### Phase 6 — Multi-user hardening

Tasks:

- Test every authorization boundary.
- Add quotas and rate limits.
- Harden collaboration access.
- Harden archive handling.
- Harden Git remote handling.
- Add audit records.
- Verify artifact isolation.

**Exit criteria:** Critical security tests pass and unresolved high-risk findings are documented and addressed.

### Phase 7 — Deployment and operations

Tasks:

- Finalize production Docker Compose configuration.
- Add health checks and structured logging.
- Configure secure reverse-proxy behavior.
- Document environment variables.
- Implement backups.
- Test restoration.
- Document upgrade and rollback procedures.

**Exit criteria:** Another engineer can deploy the platform from the documentation and recover it from a verified backup.

### Phase 8 — Release readiness

Tasks:

- Run end-to-end tests.
- Review accessibility.
- Review performance.
- Verify license compliance.
- Review dependency and container security.
- Document known limitations.
- Prepare a reproducible release.

**Exit criteria:** All P0 acceptance criteria are satisfied or explicitly documented as release blockers.

---

## 23. Definition of Done

A feature is complete only when:

- Its intended behavior is implemented.
- Its authorization rules are enforced.
- Inputs and failure cases are handled.
- Relevant automated tests pass.
- The affected application or service builds successfully.
- User-facing loading, error, and success states exist.
- Relevant documentation is updated.
- Logs do not expose sensitive data.
- No important known limitation is hidden.
- The feature has been verified at its actual integration boundary.

For security-sensitive features, include negative tests proving that unauthorized or malicious inputs are rejected.

---

## 24. Performance and Scalability

The initial deployment is expected to operate on a single host. Avoid premature distributed-system complexity.

Nevertheless:

- Keep compilation outside the API request lifecycle.
- Use database connection pooling.
- Paginate large collections.
- Avoid repeatedly loading entire project contents unnecessarily.
- Limit WebSocket message sizes and concurrent connections.
- Bound queue growth.
- Bound compiler concurrency.
- Define artifact retention and storage quotas.
- Avoid blocking synchronous work on asynchronous runtime threads.
- Keep expensive Git and package operations out of latency-sensitive request handlers.

Measure performance before introducing caching or distributed infrastructure.

Document the operational limits of the single-host deployment.

---

## 25. Accessibility and Usability

ThoTeX must remain usable for people who rely on keyboard navigation or assistive technologies.

At minimum:

- Interactive controls must have accessible names.
- Focus indicators must be visible.
- Dialogs must manage focus correctly.
- Status messages should be announced appropriately.
- Errors must not be communicated by color alone.
- Forms must provide understandable validation feedback.
- Common workflows should not require a mouse.
- Editor shortcuts must not unnecessarily conflict with browser or assistive-technology shortcuts.

Test the main application workflows with keyboard navigation.

---

## 26. Documentation Deliverables

Maintain the following documents as implementation progresses:

### `MASTER_SPECIFICATION.md`

Product vision, core requirements, architecture constraints, security requirements, priorities, and acceptance criteria.

### `AGENTS.md`

Concise instructions for coding agents, including repository conventions, safety rules, required checks, and documentation expectations.

### `README.md`

Project overview, prerequisites, local setup, development commands, environment configuration, and links to detailed documentation.

### `docs/ARCHITECTURE.md`

Actual service boundaries, diagrams, communication protocols, data flow, and architectural decisions.

### `docs/IMPLEMENTATION_PLAN.md`

Task breakdown, current phase, completed work, blockers, and next actions.

### `docs/API.md`

Endpoints, schemas, authentication requirements, authorization rules, error formats, and examples.

### `docs/DATABASE.md`

Schema, relationships, indexes, migrations, retention, and integrity rules.

### `docs/SECURITY.md`

Threat model, trust boundaries, security controls, incident considerations, and known risks.

### `docs/TESTING.md`

Test commands, test environments, coverage goals, and acceptance-test procedures.

### `docs/DEPLOYMENT.md`

Docker Compose deployment, configuration, TLS, backups, restoration, upgrades, rollback, and troubleshooting.

Do not fabricate documentation for features that have not been implemented. Clearly distinguish intended design from verified behavior.

---

## 27. Final Instructions to the AI Agent

Begin with Phase 0.

Do not immediately generate the entire application in one large implementation pass.

First inspect the repository and report:

1. Existing files and implementation status.
2. Current build and test status.
3. Missing foundational components.
4. Technical decisions that need validation.
5. Security risks discovered.
6. The smallest practical Phase 0 implementation plan.

Then execute Phase 0 in small, verifiable steps.

The proof of concept must validate the critical integration points:

- SvelteKit frontend communicating with the Rust API.
- Rust API communicating with PostgreSQL.
- Isolated XeLaTeX compilation.
- PDF.js rendering the resulting PDF.
- Two-browser real-time collaboration.
- Persistence and recovery after collaboration-service restart.

Do not claim these integrations are verified until the relevant tests have actually succeeded.

After Phase 0, update `docs/ARCHITECTURE.md` and `docs/IMPLEMENTATION_PLAN.md` with the verified decisions, limitations, and next steps.

Proceed phase by phase. Preserve a working application at each meaningful milestone.

**The objective is a production-minded, secure, maintainable collaborative LaTeX platform—not merely a visually convincing prototype.**
