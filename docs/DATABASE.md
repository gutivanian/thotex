# ThoTeX — Database Design & Data Consistency Specification

**File:** `docs/DATABASE.md`  
**Status:** Partially implemented — `users`, `sessions`, `projects`, `files` (`001_init.sql`), `builds` (`002_builds.sql`) applied and verified; workspaces, settings, artifacts, Git, packages, environments, audit, outbox remain proposed  
**Database:** PostgreSQL  
**Database access:** Rust + SQLx, without an ORM  
**API contract:** `docs/API.md`  
**Master specification:** `MASTER_SPECIFICATION.md`

> **Phase 1 implementation delta (2026-10-16, VERIFIED).** The applied schema
> is a simplified subset of the tables below: `users`, `sessions` (no
> `revoked_at`/`ip_hash`), `projects` (**owner-direct, no `workspace_id`** —
> workspaces deferred per ADR-016), `files` (uuid PK, `project_id` FK cascade,
> `path`/`content`/`updated_at`, unique `(project_id, path)`), `builds`
> (`002_builds.sql` — see §6.8 note). File **contents live in the `files`
> table**, not a filesystem volume (deviation from §3's "project filesystem"
> row — recorded). No `build_artifacts`, `collaboration_documents`, or
> `collaboration_checkpoints` tables: single-PDF artifacts are referenced by
> `builds.artifact_path`, and collab persistence upserts `files` directly.

---

## 1. Purpose

This document defines the proposed database architecture for ThoTeX, including:

- Domain entities and their relationships.
- PostgreSQL tables, columns, constraints, and indexes.
- Authentication and multi-tenant authorization data.
- Project metadata and source-file storage boundaries.
- Real-time collaboration persistence.
- Compilation jobs and artifacts.
- Git operations and package environments.
- SQLx migration conventions.
- Transaction boundaries, concurrency, backups, and recovery.
- Data retention and deletion behavior.

This document is a design contract, not evidence that the schema has already been implemented.

The implementation agent must validate the design against the existing repository and the results of Phase 0 before creating migrations.

## 2. Core database principles

1. PostgreSQL is the authoritative store for application metadata and relational records.
2. Source files are stored in project storage and managed as real files within a Git repository.
3. Collaboration state must be persisted through the selected collaboration system.
4. Compilation artifacts must be associated with the exact source snapshot used to generate them.
5. Every resource-access operation must enforce authorization at the server.
6. Database transactions must be short and must not remain open during compilation, Git network operations, or other long-running tasks.
7. External side effects must be coordinated through durable operation records and recoverable state transitions.
8. Secrets must never be stored as plaintext in ordinary database columns.
9. Database migrations are version-controlled and applied in a controlled deployment process.
10. All identifiers exposed through the API must be treated as untrusted input.

## 3. Storage architecture

ThoTeX uses several storage systems with distinct responsibilities.

| Data | Primary storage |
|---|---|
| Users, sessions, workspaces, memberships | PostgreSQL |
| Project metadata and settings | PostgreSQL |
| LaTeX source files and assets | **Phase 1: `files` table (PostgreSQL)** — deviation from the "project filesystem" position below; filesystem/object storage deferred (see §6.15 note). Worker snapshots read `files` rows |
| Git history, branches, commits, and working trees | Git repositories (NOT_STARTED — Phase 4) |
| Live collaboration updates and presence | Hocuspocus service (in-memory; presence ephemeral) |
| Collaboration snapshots and recovery checkpoints | Hocuspocus → upserted into `files` via `onStoreDocument` (no separate checkpoint tables) |
| Build logs and job state | PostgreSQL (`builds.log`) |
| PDF output and other build artifacts | `artifacts/<build_id>/output.pdf` on disk, referenced by `builds.artifact_path` |
| Password hashes | PostgreSQL (Argon2id) |
| External Git credentials and encryption keys | Secret manager or encrypted credential storage (NOT_STARTED) |
| Short-lived queues and cache entries | Optional Redis (NOT_STARTED — queue is PostgreSQL-backed) |

### 3.1 Source of truth

The database is not a replacement for the Git repository or the actual project files.

- PostgreSQL records who owns a project, who can access it, its configuration, and the status of operations.
- Project storage holds the materialized source files.
- Git records version history and repository state.
- The collaboration service holds live editing state and its durable updates.
- Artifact storage holds compiled output.

These systems must be coordinated explicitly. A successful database transaction does not automatically guarantee that a filesystem write, Git operation, or artifact upload also succeeded.

### 3.2 Project storage abstraction

Create a storage abstraction rather than coupling business logic directly to local paths.

Proposed interface responsibilities:

- Resolve a project storage location.
- Read and write files.
- Create and restore source snapshots.
- Import and export project archives.
- Calculate content hashes.
- Delete project data according to retention policy.
- Verify storage integrity.

The initial deployment may use persistent local volumes. Object storage can be introduced later without changing the application domain model.

Project paths must be generated by the application. User-provided filenames must never be treated as trusted absolute filesystem paths.

## 4. Entity relationship overview

The following diagram describes the proposed relational model. Collaboration-service internals and filesystem contents are intentionally represented as external systems.

```mermaid
erDiagram
    USERS ||--o{ SESSIONS : has
    USERS ||--o{ WORKSPACES : owns
    WORKSPACES ||--o{ WORKSPACE_MEMBERS : contains
    USERS ||--o{ WORKSPACE_MEMBERS : joins
    WORKSPACES ||--o{ WORKSPACE_INVITATIONS : issues
    WORKSPACES ||--o{ PROJECTS : contains
    USERS ||--o{ PROJECTS : creates
    PROJECTS ||--o| PROJECT_SETTINGS : configures
    PROJECTS ||--o{ BUILDS : produces
    USERS ||--o{ BUILDS : requests
    BUILDS ||--o{ BUILD_ARTIFACTS : produces
    PROJECTS ||--o{ GIT_REMOTES : configures
    PROJECTS ||--o{ GIT_OPERATIONS : records
    USERS ||--o{ GIT_OPERATIONS : requests
    PROJECTS ||--o| PROJECT_ENVIRONMENTS : uses
    PROJECT_ENVIRONMENTS ||--o{ PACKAGE_OPERATIONS : tracks
    USERS ||--o{ PACKAGE_OPERATIONS : requests
    USERS ||--o{ AUDIT_EVENTS : triggers
    WORKSPACES ||--o{ AUDIT_EVENTS : scopes
    PROJECTS ||--o{ AUDIT_EVENTS : scopes
```

Not every relationship is mandatory. For example, a build may have no requesting user if it is initiated by an authorized system process.

Collaboration documents and updates may live in a dedicated collaboration persistence system rather than PostgreSQL. Their relationship to a ThoTeX project must remain explicit even if their physical storage is separate.

## 5. Identifier and naming conventions

- Use `UUID` primary keys for application entities unless an existing repository convention provides a strong reason otherwise.
- Use `snake_case` for table and column names.
- Use `TIMESTAMPTZ` for timestamps.
- Store timestamps in UTC and convert them for presentation.
- Use `TEXT` for unbounded text and `VARCHAR(n)` only where a meaningful limit exists.
- Use foreign keys to enforce relational integrity.
- Use explicit unique constraints for identifiers that must not collide.
- Avoid PostgreSQL enums for frequently changing workflow states unless there is a clear benefit. `TEXT` with `CHECK` constraints is often easier to evolve.
- Use `JSONB` for genuinely variable structured metadata, not as a substitute for relational modeling.
- Do not expose database-specific error messages to API clients.

All creation and update timestamps should use database-generated defaults where appropriate. The application must define clearly whether `updated_at` is maintained by application code or a database trigger; do not mix both approaches inconsistently.

## 6. Proposed tables

The tables below define the initial logical schema. Exact column types and optional fields may be adjusted during implementation, but security, ownership, referential integrity, and consistency requirements must be preserved.

### 6.1 `users`

Stores account identities.

| Column | Type | Rules |
|---|---|---|
| `id` | UUID | Primary key |
| `email` | TEXT | Unique after normalization |
| `email_verified_at` | TIMESTAMPTZ | Nullable |
| `status` | TEXT | `active`, `suspended`, `pending_deletion` |
| `created_at` | TIMESTAMPTZ | Required |
| `updated_at` | TIMESTAMPTZ | Required |
| `deleted_at` | TIMESTAMPTZ | Nullable; policy-dependent |

Requirements:

- Normalize email addresses consistently before enforcing uniqueness.
- Never store plaintext passwords.
- Use a well-maintained password-hashing algorithm such as Argon2id.
- Account suspension must prevent new authenticated operations.
- Define how existing sessions are revoked after suspension or password changes.

Suggested index:

- Unique index on normalized email.
- Index on `(status, created_at)` only if required by account administration queries.

If normalized email is stored separately, name the column explicitly and make the normalization strategy consistent.

### 6.2 `sessions`

Stores server-managed authentication sessions.

| Column | Type | Rules |
|---|---|---|
| `id` | UUID | Primary key |
| `user_id` | UUID | Foreign key to `users` |
| `token_hash` | TEXT | Unique; never store the raw session token |
| `created_at` | TIMESTAMPTZ | Required |
| `expires_at` | TIMESTAMPTZ | Required |
| `last_seen_at` | TIMESTAMPTZ | Nullable |
| `revoked_at` | TIMESTAMPTZ | Nullable |
| `ip_hash` | TEXT | Optional, privacy-policy dependent |
| `user_agent` | TEXT | Optional, subject to retention policy |

Suggested indexes:

- Unique index on `token_hash`.
- Index on `(user_id, expires_at)`.
- Index on `expires_at` for cleanup.

Session tokens must be generated using a cryptographically secure random source. Store only a cryptographic hash of the token where the authentication design permits it.

### 6.3 `workspaces`

A workspace is the primary ownership and collaboration boundary for projects.

| Column | Type | Rules |
|---|---|---|
| `id` | UUID | Primary key |
| `name` | TEXT | Required |
| `slug` | TEXT | Optional unique human-readable identifier |
| `owner_user_id` | UUID | Foreign key to `users` |
| `created_at` | TIMESTAMPTZ | Required |
| `updated_at` | TIMESTAMPTZ | Required |
| `deleted_at` | TIMESTAMPTZ | Nullable |

A user may own multiple workspaces. A workspace may contain multiple projects.

Define whether the workspace owner must also have an explicit membership row. If so, create the owner membership in the same transaction as workspace creation and prevent inconsistent ownership states.

### 6.4 `workspace_members`

Stores workspace access and roles.

| Column | Type | Rules |
|---|---|---|
| `workspace_id` | UUID | Foreign key to `workspaces` |
| `user_id` | UUID | Foreign key to `users` |
| `role` | TEXT | `owner`, `admin`, `editor`, `viewer` |
| `joined_at` | TIMESTAMPTZ | Required |
| `created_at` | TIMESTAMPTZ | Required |

Constraints and indexes:

- Composite primary key: `(workspace_id, user_id)`.
- Index on `(user_id, workspace_id)` for listing a user's workspaces.
- Check constraint on supported roles.

Authorization must be centralized. Do not duplicate role checks inconsistently across individual API handlers.

Role semantics must be documented:

- `owner`: full workspace control, including ownership transfer and deletion.
- `admin`: manages membership and workspace projects, subject to owner-only restrictions.
- `editor`: edits project content and may perform explicitly permitted operations.
- `viewer`: read-only access.

The exact permission matrix must match `docs/API.md`.

### 6.5 `workspace_invitations`

Stores invitations to join a workspace.

| Column | Type | Rules |
|---|---|---|
| `id` | UUID | Primary key |
| `workspace_id` | UUID | Foreign key to `workspaces` |
| `email` | TEXT | Normalized invitee email |
| `role` | TEXT | Role granted upon acceptance |
| `token_hash` | TEXT | Unique |
| `invited_by_user_id` | UUID | Foreign key to `users` |
| `expires_at` | TIMESTAMPTZ | Required |
| `accepted_at` | TIMESTAMPTZ | Nullable |
| `revoked_at` | TIMESTAMPTZ | Nullable |
| `created_at` | TIMESTAMPTZ | Required |

Invitation acceptance must occur in a transaction that validates the token, expiration, current invitation state, and user identity before creating or updating membership.

Do not store raw invitation tokens.

### 6.6 `projects`

Stores project identity and ownership.

| Column | Type | Rules |
|---|---|---|
| `id` | UUID | Primary key |
| `workspace_id` | UUID | Foreign key to `workspaces` |
| `created_by_user_id` | UUID | Foreign key to `users` |
| `name` | TEXT | Required |
| `description` | TEXT | Nullable |
| `storage_key` | TEXT | Unique opaque storage identifier |
| `default_root_file` | TEXT | Relative path, default such as `main.tex` |
| `status` | TEXT | `active`, `archiving`, `archived`, `deleting` |
| `created_at` | TIMESTAMPTZ | Required |
| `updated_at` | TIMESTAMPTZ | Required |
| `deleted_at` | TIMESTAMPTZ | Nullable |

Suggested indexes:

- `(workspace_id, updated_at DESC)`.
- `(created_by_user_id, created_at DESC)`.
- `(status, updated_at)` where operational queries require it.
- Unique index on `storage_key`.

`storage_key` must be generated by the server and must not contain arbitrary user-controlled path segments.

A project cannot be accessed merely because a caller knows its UUID. Every project request must verify workspace membership and the required role.

### 6.7 `project_settings`

Stores configuration that does not need to be a separate relational entity.

| Column | Type | Rules |
|---|---|---|
| `project_id` | UUID | Primary key and foreign key to `projects` |
| `compiler_engine` | TEXT | Supported engine, initially `xelatex` |
| `root_file` | TEXT | Relative path to main document |
| `build_recipe` | JSONB | Validated structured configuration |
| `collaboration_enabled` | BOOLEAN | Required |
| `created_at` | TIMESTAMPTZ | Required |
| `updated_at` | TIMESTAMPTZ | Required |

Do not allow arbitrary shell commands or unrestricted compiler flags through `build_recipe`. Validate configuration against a versioned schema and an explicit allowlist.

The selected engine and package environment must be resolved into an immutable build configuration when a build starts.

### 6.8 `builds`

> **Phase 1 implementation (2026-10-16, VERIFIED — `migrations/002_builds.sql`).**
> The live table implements the lifecycle subset of this section:
> `id uuid PK`, `project_id uuid FK→projects ON DELETE CASCADE`, `status text`
> (`QUEUED|PREPARING|RUNNING|SUCCEEDED|FAILED|TIMED_OUT|CANCEL_REQUESTED|CANCELLED`,
> CHECK-enforced), `engine text default 'xelatex'`, `root_file text default
> 'main.tex'`, `log text default ''` (capped 200 KiB tail), `error_code text`,
> `artifact_path text` (absolute path under `artifacts/<build_id>/output.pdf`),
> `artifact_url text` (Cloudinary CDN `secure_url`; NULL when the upload was
> skipped/failed — the API then serves the local file),
> `source_hash text` (sha256 over sorted path+content snapshot),
> `attempts integer default 0` (crash-recovery counter: stuck
> `PREPARING`/`RUNNING` jobs are requeued once, then `FAILED`/`WORKER_CRASH`),
> `created_at/started_at/completed_at timestamptz`.
> Indexes: `(project_id, created_at DESC)` for history, `(status, created_at)`
> for worker polling. Not implemented yet: `requested_by_user_id`,
> `source_snapshot_id`, `environment_id`, `duration_ms`, separate
> `build_artifacts` table (single PDF artifact per build for now).

Stores compilation requests and their lifecycle.

| Column | Type | Rules |
|---|---|---|
| `id` | UUID | Primary key |
| `project_id` | UUID | Foreign key to `projects` |
| `requested_by_user_id` | UUID | Nullable foreign key to `users` |
| `status` | TEXT | Defined build lifecycle states |
| `engine` | TEXT | Engine used for the build |
| `root_file` | TEXT | Source entry point |
| `source_snapshot_id` | UUID or TEXT | Reference to immutable source snapshot |
| `source_hash` | TEXT | Content hash |
| `environment_id` | UUID | Nullable reference to resolved environment |
| `queued_at` | TIMESTAMPTZ | Required |
| `started_at` | TIMESTAMPTZ | Nullable |
| `finished_at` | TIMESTAMPTZ | Nullable |
| `duration_ms` | BIGINT | Nullable |
| `error_code` | TEXT | Nullable stable error code |
| `created_at` | TIMESTAMPTZ | Required |

Allowed status values must align with `docs/API.md`:

- `QUEUED`
- `PREPARING`
- `RUNNING`
- `SUCCEEDED`
- `FAILED`
- `CANCEL_REQUESTED`
- `CANCELLED`
- `TIMED_OUT`

Suggested indexes:

- `(project_id, created_at DESC)`.
- `(status, queued_at)` for worker polling.
- `(requested_by_user_id, created_at DESC)`.
- `(source_hash, environment_id)` if build deduplication is introduced.

The source snapshot reference and hash must identify the exact inputs used for compilation. A build must never silently compile whatever files happen to be in the mutable working directory later.

### 6.9 `build_artifacts`

Stores metadata about build outputs.

| Column | Type | Rules |
|---|---|---|
| `id` | UUID | Primary key |
| `build_id` | UUID | Foreign key to `builds` |
| `artifact_type` | TEXT | For example, `pdf`, `synctex`, `log` |
| `storage_key` | TEXT | Opaque storage reference |
| `content_type` | TEXT | Required |
| `size_bytes` | BIGINT | Non-negative |
| `content_hash` | TEXT | Integrity hash |
| `created_at` | TIMESTAMPTZ | Required |
| `expires_at` | TIMESTAMPTZ | Nullable |

Suggested indexes:

- `(build_id, artifact_type)`.
- `(expires_at)` for artifact cleanup.

Artifacts must be served only after authorization against the associated project. Use generated storage keys rather than user-controlled filenames as storage paths.

Do not expose internal storage paths in API responses.

### 6.10 `git_remotes`

Stores remote repository configuration without storing credentials in plaintext.

| Column | Type | Rules |
|---|---|---|
| `id` | UUID | Primary key |
| `project_id` | UUID | Foreign key to `projects` |
| `name` | TEXT | Required |
| `remote_url` | TEXT | Validated remote URL |
| `credential_ref` | TEXT | Nullable secret-manager reference |
| `created_by_user_id` | UUID | Foreign key to `users` |
| `created_at` | TIMESTAMPTZ | Required |
| `updated_at` | TIMESTAMPTZ | Required |

Constraint:

- Unique `(project_id, name)`.

Remote URL validation must reject unsupported protocols and unsafe destinations according to the Git security policy. Validate network destinations at operation time as well, including protections against server-side request forgery.

Never put access tokens or passwords directly inside a stored remote URL.

### 6.11 `git_operations`

Tracks asynchronous Git operations.

| Column | Type | Rules |
|---|---|---|
| `id` | UUID | Primary key |
| `project_id` | UUID | Foreign key to `projects` |
| `requested_by_user_id` | UUID | Foreign key to `users` |
| `operation_type` | TEXT | `init`, `commit`, `fetch`, `pull`, `push`, etc. |
| `status` | TEXT | `QUEUED`, `RUNNING`, `SUCCEEDED`, `FAILED`, `CANCELLED` |
| `request_metadata` | JSONB | Validated, non-secret metadata |
| `result_metadata` | JSONB | Nullable, sanitized result |
| `error_code` | TEXT | Nullable |
| `started_at` | TIMESTAMPTZ | Nullable |
| `finished_at` | TIMESTAMPTZ | Nullable |
| `created_at` | TIMESTAMPTZ | Required |

Suggested indexes:

- `(project_id, created_at DESC)`.
- `(status, created_at)`.
- `(requested_by_user_id, created_at DESC)`.

Do not store secrets or full sensitive command output in metadata.

Git operations that mutate the same repository must be serialized or protected by a project-scoped operation lock. The lock must account for crashes and stale operations.

### 6.12 `project_environments`

Tracks the package and compiler environment associated with a project.

| Column | Type | Rules |
|---|---|---|
| `id` | UUID | Primary key |
| `project_id` | UUID | Foreign key to `projects` |
| `environment_version` | BIGINT | Monotonically increasing per project |
| `engine` | TEXT | Required |
| `texlive_release` | TEXT | Required when applicable |
| `manifest` | JSONB | Validated package manifest |
| `manifest_hash` | TEXT | Required |
| `status` | TEXT | `active`, `building`, `failed`, `retired` |
| `created_by_user_id` | UUID | Nullable foreign key to `users` |
| `created_at` | TIMESTAMPTZ | Required |

Suggested constraints:

- Unique `(project_id, environment_version)`.
- Index `(project_id, status)`.

The manifest must represent the resolved package environment, not simply the list of packages a user requested.

Published environment versions should be immutable. Installing or removing a package creates a new candidate version; activation occurs only after successful validation.

Whether the implementation uses project-specific immutable environments or shared versioned environments must be confirmed during Phase 0.

### 6.13 `package_operations`

Tracks package searches, installation requests, removals, and environment builds when these actions are asynchronous.

| Column | Type | Rules |
|---|---|---|
| `id` | UUID | Primary key |
| `project_id` | UUID | Foreign key to `projects` |
| `environment_id` | UUID | Nullable foreign key to `project_environments` |
| `requested_by_user_id` | UUID | Foreign key to `users` |
| `operation_type` | TEXT | `install`, `remove`, `resolve`, `rebuild` |
| `package_name` | TEXT | Nullable |
| `status` | TEXT | `QUEUED`, `RUNNING`, `SUCCEEDED`, `FAILED`, `CANCELLED` |
| `error_code` | TEXT | Nullable |
| `created_at` | TIMESTAMPTZ | Required |
| `finished_at` | TIMESTAMPTZ | Nullable |

Suggested indexes:

- `(project_id, created_at DESC)`.
- `(status, created_at)`.

Package installation must not execute arbitrary package-provided scripts in the API process. It must run inside a restricted environment with resource limits.

### 6.14 `audit_events`

Stores security-relevant application events.

| Column | Type | Rules |
|---|---|---|
| `id` | UUID | Primary key |
| `actor_user_id` | UUID | Nullable foreign key to `users` |
| `workspace_id` | UUID | Nullable foreign key to `workspaces` |
| `project_id` | UUID | Nullable foreign key to `projects` |
| `event_type` | TEXT | Required |
| `target_type` | TEXT | Nullable |
| `target_id` | TEXT | Nullable |
| `metadata` | JSONB | Sanitized, non-secret metadata |
| `request_id` | TEXT | Nullable correlation identifier |
| `created_at` | TIMESTAMPTZ | Required |

Suggested indexes:

- `(workspace_id, created_at DESC)`.
- `(project_id, created_at DESC)`.
- `(actor_user_id, created_at DESC)`.
- `(event_type, created_at DESC)`.

Audit events should be append-only for normal application operations. Access to audit data must itself be controlled.

Do not log session tokens, passwords, API credentials, full authorization headers, or private source content by default.

### 6.15 `outbox_events` (recommended)

Use a transactional outbox when a committed database change must reliably trigger an asynchronous action.

| Column | Type | Rules |
|---|---|---|
| `id` | UUID | Primary key |
| `event_type` | TEXT | Required |
| `aggregate_type` | TEXT | Required |
| `aggregate_id` | UUID | Required |
| `payload` | JSONB | Validated, non-secret payload |
| `status` | TEXT | `PENDING`, `PROCESSING`, `PUBLISHED`, `FAILED` |
| `attempt_count` | INTEGER | Non-negative |
| `available_at` | TIMESTAMPTZ | Required |
| `created_at` | TIMESTAMPTZ | Required |
| `published_at` | TIMESTAMPTZ | Nullable |

Suggested index:

- `(status, available_at)`.

Examples include scheduling a build, requesting project deletion, and initiating artifact cleanup.

The outbox provides durable delivery intent; it does not guarantee exactly-once execution. Consumers must be idempotent.

## 7. Collaboration persistence

### 7.1 Keep collaboration implementation behind an adapter

ThoTeX may use Hocuspocus/Yjs or a Rust `yrs` implementation, depending on Phase 0 results.

The application must not assume that the internal storage schema of either implementation is identical.

The collaboration adapter must define:

- Project and document identity.
- Authentication and authorization.
- Durable update persistence.
- Snapshot and recovery behavior.
- Reconnection and synchronization.
- Materialization of the latest source state.
- A consistent snapshot interface for compilation and Git operations.

### 7.2 Collaboration documents and updates

> **Phase 1 implementation (VERIFIED).** These tables were NOT created.
> Hocuspocus persists via `onStoreDocument` directly into `files`
> (`docs/COLLABORATION_ARCHITECTURE.md` §21.5) — no separate CRDT update log
> or checkpoint tables in PostgreSQL, per the guidance below not to maintain
> a competing update log.

If the selected collaboration service requires explicit metadata in PostgreSQL, introduce tables such as:

`collaboration_documents`

- `id`: UUID primary key.
- `project_id`: UUID foreign key.
- `document_key`: stable relative document identity.
- `storage_ref`: optional reference to the collaboration store.
- `created_at`, `updated_at`: timestamps.

Constraint: unique `(project_id, document_key)`.

`collaboration_checkpoints`

- `id`: UUID primary key.
- `document_id`: UUID foreign key.
- `checkpoint_version`: monotonically increasing version.
- `snapshot_ref`: durable snapshot reference.
- `content_hash`: integrity hash.
- `created_at`: timestamp.

Constraint: unique `(document_id, checkpoint_version)`.

These tables are optional metadata structures. They must not be created until the selected collaboration implementation and its persistence requirements are understood.

Do not create a second, competing CRDT update log in PostgreSQL if the selected collaboration service already provides a durable authoritative log and snapshot system.

### 7.3 CRDT state is not automatically a Git commit

The current collaborative document may contain changes that have not yet been materialized into project files or committed to Git.

These are distinct states:

1. Live collaboration state.
2. Durable collaboration state.
3. Materialized project-file state.
4. Git commit state.

The implementation must define when changes become durable, how they are materialized, and how a consistent snapshot is created.

Never assume that a successful WebSocket message means the corresponding project file has already been safely written to disk.

### 7.4 Snapshot contract

A snapshot operation must produce an immutable view of the complete project source tree.

The snapshot should record:

- A unique snapshot identifier.
- A stable content hash.
- The project identifier.
- The resolved root file.
- The source-file manifest.
- The relevant collaboration version or synchronization checkpoint.
- The creation time.

The exact representation may be a storage manifest, an immutable directory, or a content-addressed archive.

Compilation and Git operations must explicitly reference the snapshot or version they use.

If a snapshot cannot be created reliably, the operation must fail visibly instead of using a partial source tree.

## 8. Source snapshot and build consistency

### 8.1 Build input contract

Every build must use an immutable source snapshot.

At build creation:

1. Authorize the requesting user.
2. Ask the collaboration and project-storage layers for a consistent source snapshot.
3. Validate the root file and source manifest.
4. Resolve the compiler engine and immutable package environment.
5. Store the snapshot reference and source hash in the build record.
6. Queue the job only after its required inputs are durable.

The build worker must read the referenced snapshot rather than the current mutable project directory.

### 8.2 Artifact provenance

Every artifact must be traceable to:

- Its build ID.
- The source snapshot and source hash.
- The compiler engine and version.
- The package environment version or manifest hash.
- The build configuration.
- The artifact's own content hash.

This is important for reproducibility, debugging, and avoiding confusion when several collaborators make edits during compilation.

### 8.3 Git consistency

Before a Git commit:

1. Obtain an authorized, consistent source snapshot.
2. Materialize the intended snapshot into the repository working tree.
3. Verify the resulting file manifest.
4. Stage only the requested paths or the explicitly confirmed full snapshot.
5. Commit using validated metadata.

The UI must not claim that every live collaborative edit is committed unless the commit actually includes that state.

A push or pull must not silently overwrite newer collaborative edits. Pulling changes requires a defined reconciliation strategy between Git state and live CRDT state.

If that strategy is not safely implemented, reject the conflicting operation with an actionable error instead of performing a destructive overwrite.

## 9. Constraints and indexes

### 9.1 Referential integrity

Use foreign keys for relationships between application-owned records.

Choose deletion behavior deliberately:

- `ON DELETE CASCADE` is appropriate for strictly dependent metadata only when cascading deletion cannot bypass retention or cleanup requirements.
- `RESTRICT` is appropriate when deleting a parent while dependent records exist would be unsafe.
- `SET NULL` may be appropriate for optional attribution fields, such as an actor who has been permanently deleted.

Do not rely on database cascades to delete files, Git repositories, or object-storage artifacts. Those require a separate cleanup workflow.

### 9.2 Avoid unnecessary indexes

Add indexes for real query patterns, especially:

- Listing a user's workspaces.
- Listing projects within a workspace.
- Listing recent builds for a project.
- Polling queued jobs.
- Finding active operations.
- Retrieving artifact metadata.
- Expiring sessions and artifacts.

Every index increases write and storage costs. Confirm actual query plans before adding redundant indexes.

### 9.3 Pagination

Use cursor-based pagination for large or frequently changing collections.

A stable cursor should include an ordered value and a unique tie-breaker, such as `(created_at, id)`.

Avoid unbounded list responses. Apply server-side limits even if the client sends an unusually large page size.

## 10. SQLx migration strategy

### 10.1 Migration files

Use SQLx migrations stored in a version-controlled directory.

Example:

```text
migrations/
├── 0001_create_users.sql
├── 0002_create_sessions.sql
├── 0003_create_workspaces.sql
├── 0004_create_workspace_members.sql
├── 0005_create_projects.sql
├── 0006_create_builds_and_artifacts.sql
└── ...
```

These names illustrate an ordering, not a requirement to combine every entity into one migration.

Each migration must have a single clear purpose and a stable version.

### 10.2 Migration rules

- Never edit a migration that has already been applied in a shared or production environment.
- Add a new migration to correct an existing schema.
- Prefer forward corrective migrations over risky destructive rollback operations in production.
- Test migrations against a clean database.
- Test upgrades from the previous supported schema version.
- Review lock behavior and table-rewrite implications for large tables.
- Back up production data before high-risk schema changes.
- Do not use application startup to run unrestricted production migrations from every replica.
- Use a controlled deployment step with a single migration runner.
- Use development-only seed data; do not seed production with default accounts or passwords.

### 10.3 SQLx query validation

Prefer compile-time checked SQLx queries where the development workflow supports them.

If offline query metadata is used, keep it synchronized with schema migrations and ensure CI validates it.

Do not introduce an ORM. Use explicit SQL, typed row mappings, transactions, and domain-level repository interfaces.

### 10.4 Example migration

The following illustrates the required level of explicitness. It is not a complete production schema.

```sql
CREATE TABLE users (
    id UUID PRIMARY KEY,
    email TEXT NOT NULL,
    display_name TEXT NOT NULL,
    password_hash TEXT,
    email_verified_at TIMESTAMPTZ,
    status TEXT NOT NULL DEFAULT 'active',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    deleted_at TIMESTAMPTZ,

    CONSTRAINT users_status_check
        CHECK (status IN ('active', 'suspended', 'pending_deletion'))
);

CREATE UNIQUE INDEX users_email_unique
    ON users (lower(email));

CREATE TABLE workspaces (
    id UUID PRIMARY KEY,
    name TEXT NOT NULL,
    slug TEXT,
    owner_user_id UUID NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    deleted_at TIMESTAMPTZ
);

CREATE TABLE workspace_members (
    workspace_id UUID NOT NULL
        REFERENCES workspaces(id) ON DELETE CASCADE,
    user_id UUID NOT NULL
        REFERENCES users(id) ON DELETE RESTRICT,
    role TEXT NOT NULL,
    joined_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),

    PRIMARY KEY (workspace_id, user_id),

    CONSTRAINT workspace_members_role_check
        CHECK (role IN ('owner', 'admin', 'editor', 'viewer'))
);

CREATE INDEX workspace_members_user_idx
    ON workspace_members (user_id, workspace_id);
```

Review the `ON DELETE` policies before applying this example to a production schema. In particular, user deletion, membership retention, and workspace deletion require an explicit product policy.

## 11. Transaction boundaries

Use transactions for operations that modify multiple related database records.

Examples:

### Create a workspace

Within one transaction:

1. Insert the workspace.
2. Insert the owner's membership, if the model requires it.
3. Insert the audit event.
4. Insert an outbox event if a downstream operation is required.
5. Commit.

### Accept an invitation

Within one transaction:

1. Lock or atomically claim the invitation.
2. Verify expiration, revocation, and current status.
3. Verify the authenticated user matches the invitee policy.
4. Insert or update membership.
5. Mark the invitation as accepted.
6. Insert the audit event.
7. Commit.

### Queue a build

Within one transaction:

1. Insert the build record.
2. Insert the outbox event or durable queue record.
3. Commit.

Do not start the compiler process before the durable job record is committed.

### Delete a project

Within a transaction:

1. Mark the project as `deleting`.
2. Prevent conflicting new operations.
3. Record the audit event.
4. Schedule storage, repository, and artifact cleanup.
5. Commit.

Perform physical deletion asynchronously. If cleanup fails, retain enough metadata to retry it safely.

### External operations

Do not hold database transactions open while performing:

- LaTeX compilation.
- Git fetch, pull, or push.
- Package installation.
- Large file transfers.
- Object-storage operations.
- Long-running collaboration synchronization.

Record the operation, execute the work outside the transaction, and update its status using guarded state transitions.

## 12. Concurrency and idempotency

### 12.1 Operation state transitions

Each asynchronous operation must have explicit legal transitions.

For example:

```text
QUEUED -> RUNNING -> SUCCEEDED
                  -> FAILED
                  -> CANCELLED
                  -> TIMED_OUT
```

Cancellation may require intermediate states. The implementation must not allow arbitrary transitions that make a completed operation appear active again.

Use conditional updates or row locking when multiple workers could update the same record.

### 12.2 Duplicate requests

Where retrying an API request could create duplicate side effects, support idempotency keys.

An idempotency record should identify:

- The authenticated principal.
- The operation type.
- The idempotency key.
- A request fingerprint.
- The resulting resource or operation ID.
- The response or result state required by the API contract.

Define key expiration and reuse behavior. A reused key with a different request body must not silently trigger a second operation.

### 12.3 Project-level locks

Use a project-scoped coordination mechanism for conflicting operations such as:

- Git pull and Git commit.
- Package-environment replacement.
- Source materialization.
- Project archival and deletion.

The mechanism may use database advisory locks, dedicated lock records, or a reliable distributed coordination service.

Do not assume an in-memory mutex is sufficient when multiple API or worker processes are running.

Locks must be released or recoverable after crashes. Define lease expiration or stale-operation recovery where applicable.

## 13. Authorization and multi-tenancy

Every API operation must establish the caller's access to the target resource before reading or modifying protected data.

Required controls:

- Validate workspace membership and role.
- Validate project membership through the workspace boundary.
- Apply the same rules to build logs, PDF artifacts, Git operations, and package environments.
- Restrict WebSocket authentication and document subscriptions.
- Revalidate authorization for long-lived connections where appropriate.
- Avoid returning whether a private resource exists when the API contract requires a generic not-found response.
- Never trust client-provided `user_id`, `workspace_id`, or role claims without server-side verification.

Use shared authorization services rather than duplicating SQL checks throughout handlers.

Where possible, query resources through the authorized workspace or project scope rather than loading a record globally and assuming its UUID proves access.

PostgreSQL row-level security is an optional additional defense, not a replacement for application authorization. Adopt it only with a clearly designed connection-pooling and session-context strategy.

## 14. Secrets and credential handling

Never store the following as plaintext in regular database fields:

- Git access tokens.
- OAuth refresh tokens.
- Private keys.
- Session tokens.
- Invitation tokens.
- Encryption keys.
- Database passwords.

Preferred approach:

1. Store credentials in a supported secret manager.
2. Keep a secret reference in PostgreSQL.
3. Restrict which service identities can resolve the secret.
4. Redact credentials from logs, errors, remote URLs, and operation metadata.

If an external secret manager is unavailable in the initial self-hosted deployment, a separately designed encrypted credential store may be used. Encryption keys must be supplied outside the database, such as through protected deployment secrets.

Do not invent a homemade encryption scheme. Define key rotation, backup, recovery, and credential revocation behavior before implementing credential storage.

## 15. Retention and deletion

Define retention policy for:

- Expired sessions.
- Unaccepted or expired invitations.
- Build logs.
- Old build artifacts.
- Collaboration checkpoints.
- Failed operation metadata.
- Audit events.
- Archived projects.
- Accounts scheduled for deletion.

Prefer explicit lifecycle states before physical deletion when asynchronous cleanup is required.

A project deletion workflow must coordinate:

1. Authorization and confirmation.
2. Prevention of new operations.
3. Collaboration access revocation.
4. Repository and source-storage cleanup.
5. Artifact cleanup.
6. Metadata retention or deletion.
7. Audit recording.

The system must be able to identify incomplete cleanup and retry it without deleting unrelated data.

Set retention periods only after product, privacy, and operational requirements have been agreed. Do not invent indefinite retention as the default.

## 16. Backup and recovery

Backups must cover all state needed to restore a usable project, not just PostgreSQL.

A complete recovery plan considers:

- PostgreSQL database and migration version.
- Project source storage.
- Git repositories and repository metadata.
- Collaboration update logs and checkpoints.
- Build artifacts that are promised to be retained.
- Secret-manager recovery and encryption keys.
- Deployment configuration and versioned images.

Document:

- Backup frequency.
- Retention periods.
- Encryption and access controls.
- Restore procedure.
- Recovery point objective (RPO).
- Recovery time objective (RTO).
- Verification and restore-test schedule.

A database restore without corresponding project storage or collaboration state may produce records that reference missing content. Recovery procedures must detect and handle such inconsistencies.

Do not store encryption keys only inside the backup that requires those keys to decrypt.

## 17. Observability and database operations

Record useful operational metrics:

- Connection-pool utilization.
- Query latency.
- Transaction duration.
- Database errors and timeouts.
- Queue depth and oldest queued job.
- Failed cleanup operations.
- Orphaned artifact references.
- Collaboration persistence failures.
- Migration version and migration failures.

Use bounded connection pools. Set query and transaction timeouts appropriate to each workload.

Avoid logging private document contents or secrets for debugging.

Provide a readiness check that verifies essential database connectivity without exposing connection strings, SQL details, or credentials.

## 18. Testing requirements

### Schema and migration tests

- Apply all migrations to a clean database.
- Upgrade from the previous supported schema.
- Verify foreign keys and unique constraints.
- Verify valid and invalid status values.
- Verify indexes exist for critical access patterns.
- Test deletion and retention policies.

### Authorization tests

- A user cannot read another workspace's project.
- A viewer cannot edit project files.
- An editor cannot perform owner-only actions.
- An unauthorized user cannot download PDFs or logs.
- A revoked member loses access to relevant API and collaboration operations.
- Knowing a UUID never grants access.

### Concurrency tests

- Duplicate build submissions behave according to idempotency policy.
- Concurrent invitation acceptance does not create inconsistent membership.
- Two conflicting Git operations cannot corrupt repository state.
- A project cannot be physically deleted while an incompatible operation is running.
- A failed asynchronous operation can be recovered without duplicating its side effects.

### Consistency tests

- A build uses the source snapshot associated with its build record.
- The resulting artifact hash matches the stored metadata.
- Collaboration updates survive the promised persistence boundary.
- Git commits represent the intended source snapshot.
- Project deletion eventually cleans up dependent external storage.
- Backup restoration can recover the database and project content consistently.

Use isolated test databases and temporary storage directories. Tests must not connect to production resources.

## 19. Implementation sequence

> **Progress 2026-10-16:** Phase A partially done (users + sessions; no
> workspaces). Phase B partially done (projects + `files` table as the
> project-storage implementation; no `project_settings` table). Phase C done
> (Hocuspocus + `files` upsert as durable collab persistence; snapshot
> contract = `files` rows). Phase D done (`builds` table + worker; immutable
> `source_hash`; artifact authorization; no separate `build_artifacts` table).
> Phases E–F NOT_STARTED.

Implement the schema incrementally.

### Phase A — Foundation

- Establish SQLx and the PostgreSQL connection pool.
- Configure migration execution.
- Add users and sessions.
- Add workspaces and memberships.
- Add authorization helpers and integration tests.

### Phase B — Project management

- Add projects and project settings.
- Establish the project-storage abstraction.
- Add safe file metadata only where needed.
- Implement project creation, listing, access control, and deletion states.

### Phase C — Collaboration

- Validate the selected collaboration technology.
- Implement durable collaboration persistence.
- Define snapshot metadata and checkpoint behavior.
- Test reconnection, recovery, and consistent source materialization.

### Phase D — Compilation

- Add builds and build artifacts.
- Implement durable job scheduling.
- Record immutable source and environment references.
- Add artifact authorization and cleanup.

### Phase E — Git and packages

- Add Git remotes and operation records.
- Add project environments and package operations.
- Implement secret references and operation locking.
- Validate repository and environment recovery.

### Phase F — Operations

- Add audit events and outbox processing.
- Add retention workflows.
- Establish backup and restore testing.
- Verify migration and deployment procedures.

Do not create every table before validating the underlying workflows. The schema should evolve through versioned migrations as the architecture is proven.

## 20. Decisions requiring Phase 0 validation

The implementation agent must document the following decisions in the architecture decision records:

1. **Project storage:** local persistent filesystem initially, or object storage from the beginning?
2. **Collaboration:** Hocuspocus/Yjs or Rust `yrs`?
3. **Collaboration durability:** which system owns the authoritative update log and checkpoints?
4. **Snapshot creation:** how is a consistent multi-file project snapshot created?
5. **Build deduplication:** are builds cached or deduplicated by source hash and environment?
6. **Package environments:** shared versioned environments or project-specific immutable environments?
7. **Credential storage:** which secret manager or encrypted storage mechanism is supported?
8. **Deletion policy:** soft deletion, retention periods, and permanent deletion requirements?
9. **Audit retention:** which events are retained, for how long, and who can access them?
10. **Scaling:** which storage and locking assumptions must remain valid when multiple API and worker replicas are deployed?

Record the decision, alternatives, rationale, consequences, and migration implications. Do not silently turn unresolved design choices into permanent implementation assumptions.

## 21. Definition of Done

The database foundation is complete when:

- [ ] The schema is implemented through version-controlled SQLx migrations.
- [ ] No ORM has been introduced.
- [ ] All essential relationships have appropriate foreign keys and constraints.
- [ ] Critical query patterns have appropriate indexes.
- [ ] Authentication secrets and external credentials are handled securely.
- [ ] Multi-tenant access-control tests pass.
- [ ] Project storage and collaboration persistence boundaries are documented.
- [ ] Builds are associated with immutable source snapshots and environments.
- [ ] Git and package operations have durable state and safe concurrency behavior.
- [ ] Migration tests pass on a clean database.
- [ ] Recovery and deletion workflows are documented and tested.
- [ ] Operational logs and metrics do not leak secrets or private source content.
- [ ] `docs/API.md` and the master specification are updated if implementation decisions change the contract.

**Final instruction to the implementation agent:** Start by auditing the existing repository and validating the Phase 0 architecture decisions. Implement only the schema needed for the current phase. Never treat a successful SQL transaction as proof that external project files, collaboration updates, Git state, or compiled artifacts are also consistent.

## Appendix — Migration 007 (2026-10-21)

`migrations/007_sync_review_git.sql`, additive:
- `builds.clean boolean not null default false` — "recompile from scratch";
  `builds.cached boolean` — whether the previous build's outputs were reused.
- `projects.root_file text` — main document shared by all collaborators.
- `suggestions(id, project_id → projects, file_id → files on delete
  cascade, kind insert|delete, pos_from, pos_to, text, author_id → users
  set null, created_at)` — tracked changes, written by the collaboration
  service together with `files.content`; offsets are UTF-16 code units.
  Keyed by `file_id`, so a rename keeps them and a delete removes them.
- `github_links(project_id pk, repo, branch, base_commit, linked_by,
  synced_at, created_at)` and `github_base_files(project_id, path,
  blob_sha)` — the last commit both sides agree on and each file's git blob
  SHA in it. No token is stored.
