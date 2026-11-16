# ThoTeX — API Specification

**Document:** `docs/API.md`  
**Project:** ThoTeX  
**Status:** Partially implemented — auth, projects, files, builds, artifacts implemented and verified (Phases 0–1, see `docs/PHASE0_REPORT.md`, `docs/PHASE1_REPORT.md`); workspaces, Git, packages, password-reset, sessions endpoints NOT_STARTED  
**API Version:** v1  
**Base Path:** `/api/v1`  
**Primary Backend:** Rust, Axum, Tokio, SQLx  
**Frontend:** SvelteKit, TypeScript

> **Implementation deviations from the proposed contract (recorded 2026-10-16):**
> success responses use a `{"data": …}` envelope (not the bare resource of
> §4.1); errors use `{"code","message"}` (not the `{"error":{…}}` shape of
> §4.2); identifiers are UUIDs (not `usr_…` prefixes); auth is a Bearer session
> token, not cookies (§2.5/§6 notes). **Known inconsistency:**
> `POST /api/v1/projects` returns the DTO directly without the `{"data"}`
> envelope — flagged for normalization in Phase 2.

---

## 1. Purpose

This document defines the HTTP API and real-time communication contracts for ThoTeX.

It establishes a consistent interface between the frontend and backend for:

- Authentication and session management.
- Workspace and membership management.
- Project and file management.
- Real-time collaborative editing.
- LaTeX compilation and build artifacts.
- Git operations.
- Package management.
- User and workspace settings.
- Error handling, pagination, validation, and authorization.

This is a proposed contract. Endpoints marked as proposed MUST be validated against the implementation before being treated as stable.

The AI coding agent MUST NOT implement the same operation with different request or response formats in different parts of the application.

## 2. API Design Principles

### 2.1 Versioning

All application HTTP endpoints MUST use the `/api/v1` prefix.

Breaking API changes SHOULD introduce a new API version rather than silently changing existing contracts.

Non-breaking additions, such as optional response fields, MAY be introduced within the current version.

### 2.2 JSON conventions

JSON request and response bodies SHOULD use `snake_case` field names.

Example:

```json
{
  "project_id": "prj_01",
  "main_file": "main.tex",
  "engine": "xelatex"
}
```

The Svelte frontend MAY use camelCase internally but MUST convert data consistently at the API boundary.

### 2.3 Resource identifiers

Resource identifiers MUST be treated as opaque strings.

The frontend MUST NOT assume that identifiers are sequential integers or derive ownership from their structure.

Examples:

- `usr_...`
- `wsp_...`
- `prj_...`
- `bld_...`
- `art_...`

These prefixes are illustrative, not mandatory. The implementation MUST select one consistent identifier scheme.

### 2.4 Content types

Successful JSON requests and responses SHOULD use:

`Content-Type: application/json`

File uploads MAY use `multipart/form-data` or a documented streaming upload protocol.

File downloads MUST return an appropriate content type and content-disposition policy.

### 2.5 Authentication

Protected endpoints MUST require a valid authenticated session or another explicitly supported authentication mechanism.

The initial browser application SHOULD use secure, server-managed sessions where practical.

If cookie-based authentication is used, state-changing requests MUST implement the CSRF protections defined in `docs/SECURITY.md`.

### 2.6 Authorization

Authentication does not automatically authorize access to a resource.

Every protected operation MUST validate the user's permissions for the requested workspace, project, file, job, artifact, Git repository, or package environment.

### 2.7 No fake success responses

The API MUST report the actual outcome of an operation.

An endpoint MUST NOT return success merely because a job was queued, a file operation was requested, or a Git command was started.

Asynchronous operations SHOULD return a job or operation identifier and a status that accurately describes the current state.

---

## 3. Base URL and Routing

In development, the frontend MAY use a development proxy to forward `/api` requests to the Rust API.

In production, the reverse proxy SHOULD expose the frontend and API through the intended public origin.

Example:

```text
https://thotex.example/
https://thotex.example/api/v1/...
wss://thotex.example/collaboration/...
```

The domain is illustrative.

The frontend MUST NOT depend on hardcoded `localhost` URLs in production.

### 3.1 Route groups

| Route group | Purpose |
|---|---|
| `/auth` | Authentication and sessions |
| `/users` | User profile and account settings |
| `/workspaces` | Workspaces and memberships |
| `/projects` | Projects and project configuration |
| `/projects/{project_id}/files` | Project file operations |
| `/builds` | Compilation jobs |
| `/artifacts` | Build output metadata and downloads |
| `/git` | Git operations |
| `/package-environments` | TeX environment management |
| `/packages` | Package discovery and operation requests |
| `/health` | Operational health checks |

All routes except explicitly public authentication or health endpoints MUST require the appropriate authentication and authorization.

---

## 4. Common Response Conventions

### 4.1 Successful responses

> **Phase 1 implementation (VERIFIED).** Success responses use a
> `{"data": …}` envelope (deviation from the proposed bare-resource shape
> below — the envelope is the de-facto contract the frontend client implements).
> **Known inconsistency:** `POST /api/v1/projects` returns the DTO directly
> without the envelope — recorded in `docs/PHASE1_REPORT.md` §3, normalization
> is a Phase 2 item.

A successful resource response SHOULD return the resource directly in JSON.

Example:

```json
{
  "id": "prj_example",
  "name": "My Thesis",
  "created_at": "2026-10-16T05:00:00Z",
  "updated_at": "2026-10-16T05:30:00Z"
}
```

Collections SHOULD use a consistent pagination format.

### 4.2 Error response schema

> **Phase 1 implementation (VERIFIED).** Errors use the flat envelope
> `{"code","message"}` (deviation from the proposed `{"error":{…}}` shape
> below — the flat shape is the de-facto contract). `message` never contains
> secrets, SQL, stack traces, or internal paths.

All application-generated API errors SHOULD use a common structure.

```json
{
  "error": {
    "code": "PROJECT_ACCESS_DENIED",
    "message": "You do not have permission to access this project.",
    "request_id": "req_example",
    "details": null
  }
}
```

Fields:

| Field | Meaning |
|---|---|
| `code` | Stable machine-readable error code |
| `message` | Safe, user-facing explanation |
| `request_id` | Identifier for diagnostics and support |
| `details` | Optional field-level or structured validation details |

The `message` MUST NOT contain secrets, SQL statements, stack traces, or internal filesystem paths.

The frontend SHOULD make decisions using `error.code`, not by parsing human-readable messages.

### 4.3 Standard HTTP status codes

| Status | Meaning |
|---|---|
| `200 OK` | Request succeeded |
| `201 Created` | Resource created |
| `202 Accepted` | Asynchronous operation accepted |
| `204 No Content` | Request succeeded without a response body |
| `400 Bad Request` | Invalid request or malformed payload |
| `401 Unauthorized` | Missing or invalid authentication |
| `403 Forbidden` | Authenticated user lacks permission |
| `404 Not Found` | Resource unavailable or not found |
| `409 Conflict` | Resource state conflicts with requested operation |
| `413 Content Too Large` | Request exceeds size limits |
| `415 Unsupported Media Type` | Unsupported content type |
| `422 Unprocessable Content` | Request is syntactically valid but violates domain rules |
| `429 Too Many Requests` | Rate limit exceeded |
| `500 Internal Server Error` | Unexpected server failure |
| `502 Bad Gateway` | Upstream service failed |
| `503 Service Unavailable` | Required service temporarily unavailable |
| `504 Gateway Timeout` | An upstream operation timed out |

The backend MUST use these statuses consistently and document any necessary exceptions.

### 4.4 Error code naming

Use uppercase `SCREAMING_SNAKE_CASE` codes.

Examples:

- `VALIDATION_ERROR`
- `UNAUTHENTICATED`
- `PROJECT_ACCESS_DENIED`
- `RESOURCE_NOT_FOUND`
- `RESOURCE_CONFLICT`
- `BUILD_QUEUE_UNAVAILABLE`
- `COMPILATION_TIMEOUT`
- `GIT_REMOTE_REJECTED`
- `PACKAGE_OPERATION_FAILED`
- `RATE_LIMIT_EXCEEDED`

Error codes MUST remain stable within an API version unless a documented breaking change is necessary.

---

## 5. Pagination, Filtering, and Sorting

Collection endpoints SHOULD support pagination where results may grow significantly.

Proposed query parameters:

- `limit`: maximum number of items returned.
- `cursor`: opaque continuation token.
- `sort`: an allowlisted sorting option.
- `order`: `asc` or `desc` when supported.

Example:

```text
GET /api/v1/workspaces?limit=20&cursor=opaque_cursor
```

Example response:

```json
{
  "items": [],
  "page": {
    "next_cursor": null,
    "has_more": false
  }
}
```

Rules:

1. Enforce a maximum page size.
2. Validate all sorting and filtering parameters.
3. Do not interpolate user-controlled sort expressions into SQL.
4. Keep cursor behavior consistent for a given endpoint.
5. Return only resources the requesting user is authorized to see.

Endpoints that operate on small, bounded datasets MAY omit pagination.

---

## 6. Authentication API

> **Phase 1 implementation (2026-10-16, VERIFIED).** Bearer session tokens,
> not cookies: `POST /api/v1/auth/register` → `201 {user_id}` (Argon2id,
> `409 EMAIL_TAKEN` on duplicate); `POST /api/v1/auth/login` → `200 {token,
> user_id}` (token = 32 random bytes hex; only SHA-256 stored; expires +7d;
> wrong password → generic `401 INVALID_CREDENTIALS`, no account enumeration).
> Auth extractor: `Authorization: Bearer` → SHA-256 → join `sessions`/`users`,
> expiry checked; `401` when missing/invalid/expired. Logout, password reset,
> `GET /auth/session`, and `GET /users/me` are NOT_STARTED. The frontend stores
> the token in `localStorage` (accepted for this dev phase; HttpOnly-cookie
> migration is a Phase 2 hardening item).

### 6.1 Get current session

`GET /api/v1/auth/session`

Returns the current authenticated user and session status.

Example response:

```json
{
  "authenticated": true,
  "user": {
    "id": "usr_example",
    "display_name": "Example User",
    "email": "user@example.com"
  }
}
```

An unauthenticated request SHOULD return `401 Unauthorized` or a documented anonymous-session response. The frontend MUST handle the chosen behavior consistently.

### 6.2 Register

`POST /api/v1/auth/register`

Request:

```json
{
  "display_name": "Example User",
  "email": "user@example.com",
  "password": "example-password"
}
```

Response: `201 Created`

The actual implementation MUST enforce password policy, input limits, email validation, and anti-abuse controls.

The example password is illustrative and MUST NOT be used as a real credential.

### 6.3 Login

`POST /api/v1/auth/login`

Request:

```json
{
  "email": "user@example.com",
  "password": "example-password"
}
```

Response: `200 OK`

The server establishes or rotates the authenticated session according to the session design.

The response MUST NOT expose password hashes or session-signing secrets.

### 6.4 Logout

`POST /api/v1/auth/logout`

Response: `204 No Content`

The server MUST invalidate the current session.

### 6.5 Password reset

Proposed endpoints:

- `POST /api/v1/auth/password-reset/request`
- `POST /api/v1/auth/password-reset/confirm`

Reset tokens MUST be short-lived, single-use, and protected from logging.

The response to a reset request SHOULD NOT reveal whether an account exists.

### 6.6 Account settings

Additional authentication features, including email verification, MFA, and session listing, MAY be introduced as separate endpoints.

Their omission from the initial API MUST NOT weaken the security of the authentication mechanism that is implemented.

---

## 7. User API

### 7.1 Get current user

`GET /api/v1/users/me`

Example response:

```json
{
  "id": "usr_example",
  "display_name": "Example User",
  "email": "user@example.com",
  "created_at": "2026-10-16T05:00:00Z"
}
```

### 7.2 Update profile

`PATCH /api/v1/users/me`

Request:

```json
{
  "display_name": "Updated Display Name"
}
```

Only explicitly editable fields MAY be updated.

The endpoint MUST NOT accept privilege-sensitive fields such as account role or internal permission flags from ordinary users.

---

## 8. Workspace API

> **NOT_STARTED (deferred, ADR-016).** Phase 1 uses an owner-only model with
> no workspaces: projects belong directly to users (`projects.owner_id`).
> The endpoints below are proposed only.

### 8.1 List workspaces

`GET /api/v1/workspaces`

Returns workspaces the current user is authorized to view.

### 8.2 Create workspace

`POST /api/v1/workspaces`

Request:

```json
{
  "name": "Research Group"
}
```

Response: `201 Created`

The authenticated user SHOULD become the initial owner.

### 8.3 Get workspace

`GET /api/v1/workspaces/{workspace_id}`

### 8.4 Update workspace

`PATCH /api/v1/workspaces/{workspace_id}`

Request:

```json
{
  "name": "Updated Research Group"
}
```

Only authorized roles may change workspace settings.

### 8.5 Delete workspace

`DELETE /api/v1/workspaces/{workspace_id}`

Response: `204 No Content` when deletion is complete under the documented deletion policy.

If deletion requires asynchronous cleanup, return `202 Accepted` with an operation identifier instead.

Deletion MUST follow the retention, recovery, and dependent-resource rules defined in `docs/SECURITY.md`.

### 8.6 Workspace membership

Proposed endpoints:

- `GET /api/v1/workspaces/{workspace_id}/members`
- `POST /api/v1/workspaces/{workspace_id}/invitations`
- `PATCH /api/v1/workspaces/{workspace_id}/members/{user_id}`
- `DELETE /api/v1/workspaces/{workspace_id}/members/{user_id}`

Example invitation request:

```json
{
  "email": "collaborator@example.com",
  "role": "editor"
}
```

Allowed roles MUST be validated against the server-defined permission model.

Membership changes MUST invalidate affected authorization paths, including active collaboration sessions where required.

---

## 9. Project API

### 9.1 List projects

`GET /api/v1/workspaces/{workspace_id}/projects`

Returns authorized projects in the specified workspace.

### 9.2 Create project

`POST /api/v1/workspaces/{workspace_id}/projects`

Request:

```json
{
  "name": "My Thesis",
  "template_id": null
}
```

Response: `201 Created`

A new project SHOULD be initialized with a safe, valid default configuration.

### 9.3 Get project

`GET /api/v1/projects/{project_id}`

Example response:

```json
{
  "id": "prj_example",
  "workspace_id": "wsp_example",
  "name": "My Thesis",
  "main_file": "main.tex",
  "engine": "xelatex",
  "package_environment_id": null,
  "created_at": "2026-10-16T05:00:00Z",
  "updated_at": "2026-10-16T05:30:00Z"
}
```

### 9.4 Update project settings

`PATCH /api/v1/projects/{project_id}`

Request:

```json
{
  "name": "My Updated Thesis",
  "main_file": "main.tex",
  "engine": "xelatex"
}
```

The server MUST validate that the main file exists when required and that the selected engine is supported.

### 9.5 Delete project

`DELETE /api/v1/projects/{project_id}`

The response MUST reflect the actual deletion lifecycle.

If source files, Git data, and artifacts are removed asynchronously, return an operation identifier and document the retention policy.

### 9.6 Project metadata

The project response MAY include:

- File count.
- Last successful build.
- Current package environment.
- Git repository status.
- User's effective role.

Expensive or volatile values SHOULD be exposed through dedicated endpoints rather than forcing every project metadata request to perform a build or Git operation.

---

## 10. Project File API

> **Phase 1 implementation (2026-10-16, VERIFIED).** The live contract is a
> subset of this section. All endpoints are auth + owner-only; non-owners get
> `404` (project existence is not leaked). Response envelope is
> `{"data": ...}`; errors use the shared `{"code","message"}` envelope.
>
> - `GET /api/v1/projects/{id}/files` → `200 {"data":{"files":[{"path","updated_at"}]}}`, ordered by path.
> - `GET /api/v1/projects/{id}/files/content?path=...` → `200 {"data":{"path","content"}}`; `404` when the file does not exist.
> - `PUT /api/v1/projects/{id}/files` with `{"path","content"}` → upsert, `200 {"data":{"path","updated_at"}}`.
> - `DELETE /api/v1/projects/{id}/files?path=...` → `200 {"data":{"path","deleted":true}}`.
>
> Limits (all `400` with a stable code): content ≤ 1 MiB (`FILE_TOO_LARGE`),
> at most 50 files per project (`TOO_MANY_FILES`; updating an existing file at
> the limit still succeeds). Path rules (`INVALID_PATH`): relative only, no
> leading `/`, no `.`/`..` segments (rejected, not resolved), no backslashes,
> no NUL/control characters, redundant slashes collapsed, max 512 bytes.

### 10.1 List files

`GET /api/v1/projects/{project_id}/files`

Returns the project's file tree or a documented paginated representation.

Example response:

```json
{
  "items": [
    {
      "path": "main.tex",
      "kind": "file",
      "size_bytes": 1024,
      "updated_at": "2026-10-16T05:00:00Z"
    },
    {
      "path": "figures",
      "kind": "directory",
      "size_bytes": null,
      "updated_at": null
    }
  ]
}
```

Paths MUST be project-relative and MUST NOT disclose host filesystem locations.

### 10.2 Read file

`GET /api/v1/projects/{project_id}/files/content?path=main.tex`

Returns file content using a documented text or binary transfer format.

The implementation MUST define content encoding and size limits. Large binary files SHOULD use a suitable download or streaming mechanism rather than an unbounded JSON response.

### 10.3 Create file

`POST /api/v1/projects/{project_id}/files`

Request:

```json
{
  "path": "chapters/introduction.tex",
  "kind": "file",
  "content": "\\section{Introduction}"
}
```

The server MUST validate the path, resource permissions, content limits, and collision policy.

### 10.4 Update file

`PUT /api/v1/projects/{project_id}/files/content`

Request:

```json
{
  "path": "main.tex",
  "content": "\\documentclass{article}",
  "expected_revision": "opaque_revision"
}
```

`expected_revision` represents an optional concurrency-control mechanism for non-collaborative file operations.

When a revision mismatch occurs, the server SHOULD return `409 Conflict` rather than silently overwriting newer content.

Collaborative text edits MUST use the selected collaboration protocol instead of repeatedly overwriting the whole document through this endpoint.

### 10.5 Rename or move file

`POST /api/v1/projects/{project_id}/files/rename`

Request:

```json
{
  "path": "chapters/old.tex",
  "destination_path": "chapters/new.tex"
}
```

The implementation MUST define behavior for an existing destination, open collaborative documents, and related references.

### 10.6 Delete file

`DELETE /api/v1/projects/{project_id}/files/content?path=chapters/old.tex`

The server MUST verify authorization and project containment.

The response MUST indicate whether the file has actually been removed or whether a deletion operation remains pending.

### 10.7 Import and export

Proposed endpoints:

- `POST /api/v1/projects/{project_id}/imports`
- `GET /api/v1/projects/{project_id}/exports`

Large transfers MAY use asynchronous operations.

Archive extraction MUST follow the limits and path-safety requirements in `docs/SECURITY.md`.

---

## 11. Real-Time Collaboration Protocol

> **Phase 1 implementation (2026-10-16, VERIFIED — `docs/COLLABORATION_ARCHITECTURE.md` §21).**
> Hocuspocus 4.7.1 on `ws://127.0.0.1:1234`. Document name:
> `<projectId>:<path>`, parsed and validated server-side (UUID + safe relative
> path; traversal rejected). The client sends the ThoTeX **session token** in
> the Hocuspocus auth message via `@hocuspocus/provider` (plain
> `y-websocket`'s `WebsocketProvider` never sends the auth message, so v4's
> `onAuthenticate` never fires for it — the frontend must use
> `@hocuspocus/provider`). `onAuthenticate`: SHA-256(token) → `sessions`
> (unexpired) → `projects.owner_id` check — **owner-only** (ADR-016). Canonical
> shared type: one `Y.Text` named `"content"`. Persistence: `onLoadDocument`
> seeds from `files.content` once; `onStoreDocument` (debounced 2 s/10 s)
> upserts `files`. Presence UI, role-based auth, and revocation-kills-socket
> are NOT_STARTED.

The exact collaboration protocol depends on the Phase 0 choice between a Yjs-compatible service such as Hocuspocus and a Rust `yrs` implementation.

The following requirements apply regardless of the selected implementation.

### 11.1 Connection endpoint

A proposed endpoint is:

```text
/collaboration/projects/{project_id}/documents/{document_id}
```

The transport SHOULD use WebSocket over TLS in production.

The final path and message protocol MUST match the chosen collaboration implementation.

### 11.2 Authentication

The connection MUST be authenticated before the user can access document content.

The service MUST authorize the requested project and document.

Do not place long-lived bearer tokens in the WebSocket URL.

### 11.3 Document identity

Each document MUST be associated with a stable, authorized project resource.

The implementation MUST define how document identifiers behave across file rename, deletion, restore, and branch switching.

### 11.4 Collaborative document messages

Use the chosen collaboration library's established update and synchronization protocol wherever practical.

Do not invent a second CRDT wire protocol unless there is a documented reason and a tested interoperability plan.

Application-specific messages MAY support:

- Presence.
- Cursor and selection metadata.
- Connection status.
- Persistence status.
- Document lifecycle notifications.
- Authorization revocation.
- Recoverable synchronization errors.

### 11.5 Presence

Presence messages SHOULD be ephemeral.

They MUST NOT be used as the authoritative source for saved document content.

Presence metadata MUST be size-limited and validated.

### 11.6 Connection errors

The frontend MUST distinguish:

- Authentication failure.
- Permission denied.
- Network disconnection.
- Server unavailable.
- Persistence failure.
- Document no longer available.
- Protocol or compatibility error.

The UI SHOULD preserve recoverable local changes if the connection fails.

### 11.7 WebSocket acceptance criteria

The collaboration implementation MUST demonstrate concurrent editing, reconnect behavior, persistence recovery, access revocation, and consistent source snapshots.

See `docs/ARCHITECTURE.md` for the detailed validation requirements.

---

## 12. Compilation API

> **Phase 1 implementation (2026-10-16, VERIFIED).** Compilation runs in the
> separate `thotex-worker` process (serial, polls `builds` for `QUEUED` rows);
> the API only records jobs and serves results. Live contract (envelope
> `{"data": ...}`, auth + owner-only, `404` for non-owners):
>
> - `POST /api/v1/projects/{id}/builds` with `{"root_file","engine"}`
>   (both optional; defaults `main.tex` / `xelatex`) →
>   `201 {"data":{"build_id","status":"QUEUED"}}`.
>   `engine` must be exactly `xelatex` (`400 INVALID_ENGINE`); `root_file`
>   follows the §10 path rules (`400 INVALID_PATH`); at most 2 non-terminal
>   builds per project (`429 TOO_MANY_BUILDS`, enforced atomically).
> - `GET /api/v1/projects/{id}/builds` → `200 {"data":{"builds":[...]}}`,
>   newest first (build history).
> - `GET /api/v1/builds/{id}` →
>   `200 {"data":{"id","project_id","status","engine","root_file","error_code","log","created_at","started_at","completed_at"}}`.
>   The log tail (≤200 KiB) is embedded; there is no separate `/logs` route yet.
> - `GET /api/v1/builds/{id}/artifact` → `200 application/pdf`
>   (`Content-Disposition: inline; filename="output.pdf"`); `404` unless the
>   build `SUCCEEDED` with a validated artifact.
> - `POST /api/v1/builds/{id}/cancel` → `200 {"data":{"build_id","status"}}`,
>   idempotent. `QUEUED`→`CANCELLED` immediately; `PREPARING`/`RUNNING`→
>   `CANCEL_REQUESTED` (the worker kills the compiler process group and
>   records `CANCELLED`); terminal states are returned unchanged.
>   *Deviation from §12.4:* the implementation returns `200` (not `202`) with
>   the resulting status; the frontend polls `GET /builds/{id}` for
>   confirmation.
>
> Build statuses: `QUEUED PREPARING RUNNING SUCCEEDED FAILED TIMED_OUT
> CANCEL_REQUESTED CANCELLED`. Stable `error_code` values: `MISSING_PACKAGE`
> (log matched `File 'x.sty' not found`), `COMPILATION_FAILED`,
> `INVALID_ARTIFACT`, `NO_SOURCE_FILES`, `UNSUPPORTED_ENGINE`,
> `WORKER_CRASH` (worker died mid-build twice), `WORKER_ERROR`.

### 12.1 Create build

`POST /api/v1/projects/{project_id}/builds`

Request:

```json
{
  "engine": "xelatex",
  "main_file": "main.tex",
  "package_environment_id": null,
  "options": {
    "synctex": true
  }
}
```

The server MUST validate all options against its supported configuration.

The request MUST NOT permit arbitrary shell commands, unrestricted compiler arguments, or direct worker filesystem paths.

Response: `202 Accepted`

```json
{
  "id": "bld_example",
  "status": "QUEUED",
  "created_at": "2026-10-16T05:00:00Z",
  "status_url": "/api/v1/builds/bld_example"
}
```

The server SHOULD capture a consistent source snapshot when accepting or preparing the build.

The chosen timing MUST be documented and tested.

### 12.2 Get build status

`GET /api/v1/builds/{build_id}`

Example response:

```json
{
  "id": "bld_example",
  "project_id": "prj_example",
  "status": "RUNNING",
  "engine": "xelatex",
  "created_at": "2026-10-16T05:00:00Z",
  "started_at": "2026-10-16T05:00:03Z",
  "completed_at": null,
  "source_revision": "opaque_revision",
  "error_code": null
}
```

The API MUST authorize access to the build through its project or another explicitly documented ownership rule.

### 12.3 Build status values

The API MUST use one canonical set of states:

- `QUEUED`
- `PREPARING`
- `RUNNING`
- `SUCCEEDED`
- `FAILED`
- `CANCEL_REQUESTED`
- `CANCELLED`
- `TIMED_OUT`

The backend MUST validate state transitions.

### 12.4 Cancel build

`POST /api/v1/builds/{build_id}/cancel`

Response: `202 Accepted` if cancellation has been requested but is not yet confirmed.

Response: `200 OK` or `204 No Content` only if the operation has already reached a state that justifies the response.

Cancellation MUST NOT be reported as complete until the worker has stopped the relevant execution or the system has otherwise verified the terminal state.

### 12.5 Build logs

`GET /api/v1/builds/{build_id}/logs`

The endpoint SHOULD support bounded retrieval, pagination, or streaming for large logs.

Logs MUST be safely rendered by the frontend.

The API MUST NOT expose host paths, credentials, or internal secrets through diagnostic output.

### 12.6 Build history

`GET /api/v1/projects/{project_id}/builds`

Returns builds the user is authorized to view.

Pagination SHOULD be supported.

### 12.7 Build progress

The initial implementation MAY poll the build status endpoint.

Server-Sent Events or WebSocket notifications MAY be introduced later if needed.

The frontend MUST continue to work correctly when progress notifications are delayed or disconnected.

---

## 13. Artifact API

> **Phase 1 implementation (VERIFIED).** Single PDF artifact per build —
> served via `GET /api/v1/builds/{build_id}/artifact` (not the
> `/artifacts/{id}/content` shape below): auth + owner check, `404` unless the
> build `SUCCEEDED` with a validated artifact; `Content-Type: application/pdf`,
> `Content-Disposition: inline; filename="output.pdf"`; served path
> re-validated against the artifacts root. No artifact collection, no
> retention/expiry policy yet (Phase 2).

### 13.1 List build artifacts

`GET /api/v1/builds/{build_id}/artifacts`

Example response:

```json
{
  "items": [
    {
      "id": "art_example",
      "kind": "pdf",
      "filename": "main.pdf",
      "size_bytes": 24576,
      "download_url": "/api/v1/artifacts/art_example/content"
    }
  ]
}
```

Only validated and published artifacts SHOULD appear in this response.

### 13.2 Download artifact

`GET /api/v1/artifacts/{artifact_id}/content`

The server MUST verify current authorization before returning content.

Private artifacts MUST NOT be accessible merely because a user knows the artifact identifier or URL.

If signed download URLs are introduced, they MUST be short-lived and narrowly scoped.

### 13.3 PDF preview

The frontend MAY use PDF.js to render the authorized PDF.

The preview MUST support safe loading of the artifact without bypassing authorization.

### 13.4 SyncTeX

Source-to-PDF navigation MAY use additional metadata or endpoints if required by the selected implementation.

The system MUST validate paths returned from SyncTeX data before opening project files.

---

## 14. Git API

> **Implemented (2026-11):** the project's repository is served at
> `/git/{project_id}.git` (smart HTTP, git tokens) and the JSON API has
> `GET /projects/{id}/git`, `GET|POST|DELETE /projects/{id}/branches`,
> `GET /projects/{id}/branches/compare?name=`, `POST /projects/{id}/branches/merge`,
> and for History → Git `GET /projects/{id}/git/commits?branch=` →
> `{branch, commits: [{sha, author, date, merge, message}]}` (100 newest;
> automatic snapshots are titled "Changes from ThoTeX") and
> `GET /projects/{id}/git/commits/{sha}` → `{sha, files: [{status A|M|D|R, path}]}`.
> The project's files are the working copy of its **current branch**
> (`git_state.branch`, `main` by default; migration 015): automatic commits,
> merges and restores go there, a push to it is merged into the project, and
> compare / ahead-behind are against it. `GET /branches` → `{current,
> branches: [{name, commit, date, subject, ahead, behind, current}]}`.
> `POST /projects/{id}/branches/switch` (editor) `{name}` → `{switched,
> branch, from, commit, updated, deleted, skipped}`: the current files are
> committed to the current branch, then replaced by the branch's files.
> `POST /projects/{id}/git/restore` (editor) `{sha}` → `{restored, commit,
> updated, deleted, skipped}`: the project's files become the commit's,
> recorded as "Restore to <sha7>" on the current branch. The current branch
> cannot be deleted (`PROTECTED_BRANCH`) or merged into itself.
> The sections below are the original design.

Git operations SHOULD use asynchronous jobs for operations that can take significant time.

### 14.1 Repository status

`GET /api/v1/projects/{project_id}/git/status`

Example response:

```json
{
  "initialized": true,
  "branch": "main",
  "has_changes": true,
  "staged_count": 0,
  "unstaged_count": 2,
  "untracked_count": 1
}
```

The response MUST represent the actual repository state at the time of inspection.

### 14.2 Initialize repository

`POST /api/v1/projects/{project_id}/git/init`

This operation MUST be idempotent or return a documented conflict when a repository already exists.

### 14.3 Diff

`GET /api/v1/projects/{project_id}/git/diff`

Optional filters MAY include path and change category.

All paths MUST be validated against the project.

Large diffs SHOULD be bounded or paginated.

### 14.4 Stage and unstage

Proposed endpoints:

- `POST /api/v1/projects/{project_id}/git/stage`
- `POST /api/v1/projects/{project_id}/git/unstage`

Request:

```json
{
  "paths": [
    "main.tex",
    "chapters/introduction.tex"
  ]
}
```

The server MUST validate each path and prevent unintended staging outside the project.

### 14.5 Commit

`POST /api/v1/projects/{project_id}/git/commit`

Request:

```json
{
  "message": "Add introduction",
  "author_name": "Example User",
  "author_email": "user@example.com"
}
```

Author metadata MUST be validated and MUST NOT be used as proof of authenticated identity.

The application SHOULD use the authenticated user's verified or configured Git identity according to the product's policy.

Before committing, the system SHOULD ensure that the intended collaborative changes are durably materialized.

### 14.6 Branches

Proposed endpoints:

- `GET /api/v1/projects/{project_id}/git/branches`
- `POST /api/v1/projects/{project_id}/git/branches`
- `POST /api/v1/projects/{project_id}/git/checkout`

The implementation MUST protect unsaved edits and active collaborative sessions during checkout.

### 14.7 Remotes

Proposed endpoints:

- `GET /api/v1/projects/{project_id}/git/remotes`
- `POST /api/v1/projects/{project_id}/git/remotes`
- `DELETE /api/v1/projects/{project_id}/git/remotes/{remote_id}`

Remote URLs MUST pass the validation policy defined in `docs/SECURITY.md`.

Credentials MUST NOT be returned in API responses.

### 14.8 Fetch, pull, and push

Proposed endpoints:

- `POST /api/v1/projects/{project_id}/git/fetch`
- `POST /api/v1/projects/{project_id}/git/pull`
- `POST /api/v1/projects/{project_id}/git/push`

These operations MAY return `202 Accepted` and a managed operation identifier.

The UI MUST distinguish:

- Operation queued.
- Operation running.
- Operation completed.
- Operation failed.
- Merge conflict requiring user action.

The backend MUST NOT silently discard local changes to complete a pull or checkout.

### 14.9 Git operation status

`GET /api/v1/git/operations/{operation_id}`

Example response:

```json
{
  "id": "gitop_example",
  "project_id": "prj_example",
  "operation": "PUSH",
  "status": "RUNNING",
  "error_code": null
}
```

The operation resource MUST be authorized through the associated project.

---

## 15. Package Manager API

The package manager's implementation depends on the selected environment strategy.

The API MUST distinguish package catalog information from operations against a particular environment.

### 15.1 Search packages

`GET /api/v1/packages?q=fontspec&environment_id=env_example`

Returns package metadata available to the selected environment.

Example response:

```json
{
  "items": [
    {
      "name": "fontspec",
      "description": "Advanced font selection for XeLaTeX and LuaLaTeX",
      "installed": true,
      "installed_version": null,
      "available_version": null
    }
  ]
}
```

Version fields MAY be null when the selected package source cannot reliably provide them.

The example does not guarantee that a particular repository will return these exact values.

### 15.2 Get package details

`GET /api/v1/packages/{package_name}`

The server MUST validate package identifiers and encode them safely when resolving package metadata.

### 15.3 List package environments

`GET /api/v1/package-environments`

Returns only environments the user is authorized to view.

### 15.4 Get project environment

`GET /api/v1/projects/{project_id}/package-environment`

### 15.5 Select project environment

`PUT /api/v1/projects/{project_id}/package-environment`

Request:

```json
{
  "package_environment_id": "env_example"
}
```

The server MUST verify that the environment exists and is permitted for the project.

### 15.6 Install package

`POST /api/v1/package-environments/{environment_id}/operations`

Request:

```json
{
  "operation": "INSTALL",
  "package_names": [
    "fontspec"
  ]
}
```

Supported operation types MUST be explicitly allowlisted.

Response: `202 Accepted`

```json
{
  "id": "pkgop_example",
  "environment_id": "env_example",
  "status": "QUEUED"
}
```

The endpoint MUST NOT accept arbitrary commands or arbitrary repository configuration from an ordinary user.

### 15.7 Package operation status

`GET /api/v1/package-operations/{operation_id}`

The response SHOULD include status, safe diagnostic information, and the resulting environment version when available.

### 15.8 Package operation concurrency

The system MUST define how simultaneous operations on one environment are serialized or rejected.

An environment MUST NOT be modified concurrently in a way that can corrupt its package state.

---

## 16. Health and Readiness API

> **Phase 1 implementation (VERIFIED).** `GET /health` → `{"status":"ok"}`
> (no DB); `GET /ready` → pool acquire → `{"status":"ok"}` (200) or
> `{"status":"degraded"}` (503 when DB unreachable). Worker health endpoint
> NOT_STARTED.

Operational endpoints MAY include:

- `GET /health/live`
- `GET /health/ready`

Liveness indicates that the process is functioning.

Readiness indicates that the service can perform its intended role.

Readiness checks SHOULD validate necessary dependencies without exposing credentials or detailed internal configuration.

The public health response MUST NOT reveal sensitive infrastructure details.

Detailed diagnostics SHOULD be restricted to trusted internal monitoring.

---

## 17. Idempotency and Concurrency

### 17.1 Idempotency

Operations that may be retried SHOULD support idempotency where duplicate execution would be harmful or expensive.

Potential examples include:

- Build submission.
- Project import.
- Package environment creation.
- Git push and pull orchestration.
- External operation result processing.

If an `Idempotency-Key` header is supported, its scope, lifetime, and conflict behavior MUST be documented.

### 17.2 Optimistic concurrency

Operations that update a resource based on a previously observed state SHOULD support revision checks, ETags, or another concurrency mechanism.

A stale update MUST NOT silently overwrite newer state when the operation requires conflict detection.

### 17.3 Asynchronous operations

Every asynchronous operation MUST have:

- A unique identifier.
- A canonical status set.
- Creation metadata.
- A terminal success or failure state.
- An error code when applicable.
- A timeout or recovery policy.
- An authorization rule for status and result access.

Do not return an operation identifier that the user cannot later query.

---

## 18. TypeScript API Client

The frontend SHOULD use a centralized API client rather than scattering raw `fetch` calls throughout components.

A suggested structure:

```text
apps/web/src/lib/api/
├── client.ts
├── errors.ts
├── auth.ts
├── workspaces.ts
├── projects.ts
├── files.ts
├── builds.ts
├── artifacts.ts
├── git.ts
└── packages.ts
```

The actual structure MAY differ, but request handling, authentication behavior, and error normalization MUST remain consistent.

### 18.1 API client requirements

The client SHOULD provide:

- A centralized base URL.
- Consistent credentials handling.
- CSRF token handling where required.
- JSON serialization and parsing.
- Normalized error objects.
- Typed request and response definitions.
- Abort support for cancellable requests.
- Predictable handling of session expiration.

### 18.2 Type safety

Shared types SHOULD be generated from a stable API schema or maintained through a carefully validated shared contract.

The frontend MUST NOT assume that a response is valid solely because a TypeScript interface describes it.

Where data crosses a trust boundary, use runtime validation as appropriate.

### 18.3 Example error type

```typescript
export type ApiError = {
  code: string;
  message: string;
  request_id?: string;
  details?: unknown;
};
```

This is an illustrative client type. The final implementation SHOULD align it with the actual response schema.

---

## 19. Rust Backend Implementation Guidelines

### 19.1 Handler responsibilities

Axum handlers SHOULD:

1. Parse and validate the request.
2. Extract authenticated identity.
3. Invoke the relevant application service.
4. Map the result to a stable API response.
5. Return an appropriate HTTP status.

Handlers SHOULD NOT contain all business logic or directly implement complex Git, compiler, and package workflows.

### 19.2 Domain errors

Use explicit domain error types and map them consistently to API error codes.

Avoid returning raw internal error strings to clients.

### 19.3 Database access

Use SQLx with parameterized queries and explicit transactions where appropriate.

Database failures MUST be translated into safe application errors and logged with a request identifier.

### 19.4 Timeouts

Apply timeouts to upstream service calls and expensive operations.

Long-running compilation, Git, and package operations SHOULD be managed through the job or operation system rather than awaited indefinitely in an HTTP handler.

### 19.5 OpenAPI

The project SHOULD maintain an OpenAPI specification for the HTTP API once the initial contract is stable.

The specification SHOULD document:

- Paths and methods.
- Authentication requirements.
- Request schemas.
- Response schemas.
- Status codes.
- Error codes.
- Pagination.
- Relevant security requirements.

If OpenAPI is generated from Rust code, CI SHOULD verify that the resulting specification remains consistent with the intended contract.

WebSocket messages SHOULD be documented separately or through an appropriate protocol schema.

---

## 20. Testing the API Contract

### 20.1 Contract tests

Test that each endpoint returns the expected status, schema, and error format.

The frontend and backend SHOULD share a reliable contract-validation process.

### 20.2 Authorization tests

For every resource-scoped endpoint, test:

- Authorized access.
- Unauthorized access.
- Access using another user's identifier.
- Viewer restrictions.
- Revoked membership.
- Deleted or unavailable resources.

### 20.3 Validation tests

Test malformed JSON, invalid enum values, oversized payloads, invalid paths, invalid package names, and unsupported operations.

### 20.4 Async operation tests

Test queued, running, successful, failed, cancelled, and timed-out operations where relevant.

Test recovery after worker restart or interrupted execution.

### 20.5 WebSocket tests

Test authentication, authorization, reconnect, persistence failure, message limits, and revocation.

### 20.6 Regression requirements

A bug fix that changes an API contract SHOULD include a regression test.

Breaking changes MUST update the API documentation and the relevant frontend client.

---

## 21. Implementation Order

> **Progress 2026-10-16:** items 1 (error schema + validation), 2 (auth —
> register/login), 4 (project CRUD, owner-only), 5 (file operations), 6
> (collaboration connection + persistence), 7 (build submission, status,
> cancellation, artifacts) are implemented and verified. Item 3 (workspaces),
> 8 (Git), 9–10 (packages), 11 (contract tests, rate limits, OpenAPI) are
> NOT_STARTED.

The API SHOULD be implemented in the following order, consistent with `docs/IMPLEMENTATION_PLAN.md`:

1. Shared error schema and request validation.
2. Authentication and session endpoints.
3. Workspace and membership endpoints.
4. Project CRUD and authorization.
5. Project file metadata and safe file operations.
6. Collaboration connection and persistence protocol.
7. Build submission, status, cancellation, and artifacts.
8. Git status, diff, and basic commit workflow.
9. Package catalog and environment selection.
10. Package operations and advanced Git workflows.
11. Contract tests, rate limits, and operational endpoints.

Do not implement every endpoint as a placeholder returning fake data merely to make the frontend appear complete.

If an endpoint is not implemented, the frontend MUST handle that state explicitly.

---

## 22. Definition of Done

The API contract is ready for implementation when:

- Routes and request/response schemas are documented.
- Authentication and authorization requirements are explicit.
- Error responses are consistent.
- Long-running operations have status resources.
- File and artifact access rules are defined.
- Collaboration protocol requirements are documented.
- Git and package operations have safe input policies.
- Concurrency and idempotency behavior is defined where necessary.
- The frontend can implement a typed API client from the contract.
- Tests can verify conformance to the contract.

The API implementation is complete only when its implemented behavior matches the documented contract, its authorization checks pass, and its failure modes are tested.

**Final rule:** Treat the API as a stable contract between independently evolving frontend and backend components. Every endpoint must have a defined owner, request schema, response schema, permission policy, and failure behavior.

---

## Appendix A — Implemented endpoints (as of 2026-10-19)

The sections above describe the target API. This appendix lists what the Rust
API in `crates/api` actually serves today. All routes are under `/api/v1` and
take `Authorization: Bearer <token>` unless noted. Project-scoped routes check
the caller's role: **viewer** (read, compile, chat), **editor** (also write
files, comment, restore history), **owner** (also share, rename, delete).
Callers without a role get `404`; writes without permission get `403`
(`READ_ONLY` / `OWNER_ONLY`).

| Method & path | Role | Notes |
|---|---|---|
| `POST /auth/register` | — | `{email, password, display_name?}` |
| `POST /auth/login` | — | returns `{token, user_id}` |
| `GET/PATCH /auth/me` | any | `{display_name}` |
| `GET /projects` | any | owned **and** shared projects, with `role`, `owner_email`, `updated_at` |
| `POST /projects` | any | `{name}` |
| `GET /projects/{id}` | viewer | includes `role` |
| `PATCH/DELETE /projects/{id}` | owner | rename `{name}` / delete (cascades) |
| `GET /projects/{id}/files` | viewer | `binary`, `size`, `mime` per file |
| `GET /projects/{id}/files/content?path=` | viewer | text files; includes `updated_at` |
| `PUT /projects/{id}/files` | editor | `{path, content, base_updated_at?}` — with `base_updated_at`, a file changed since then returns `409 STALE_WRITE` |
| `DELETE /projects/{id}/files?path=` | editor | |
| `POST /projects/{id}/files/rename` | editor | `{from, to}`; history and comments follow the file |
| `GET /projects/{id}/files/raw?path=` | viewer | bytes, sandboxed by CSP |
| `PUT /projects/{id}/files/raw?path=` | editor | binary upload (≤ 10 MiB), e.g. images for `\includegraphics` |
| `GET /projects/{id}/members` | viewer | members + link-sharing state (token only for the owner) |
| `POST /projects/{id}/members` | owner | `{email, role}`; the user must already have an account |
| `PATCH/DELETE /projects/{id}/members/{user_id}` | owner (delete: also self) | change role / remove or leave |
| `POST /projects/{id}/share-link` | owner | `{role: "viewer"\|"editor"\|null, regenerate?}` |
| `POST /share/join` | any | `{token}` → joins with the link's role |
| `GET /projects/{id}/history?path=&limit=` | viewer | versions recorded by the `files` trigger (5-minute editing sessions per user) |
| `GET/PATCH /projects/{id}/history/{vid}` | viewer / editor | content / `{label}` |
| `POST /projects/{id}/history/{vid}/restore` | editor | writes the version back as a new change |
| `GET/POST /projects/{id}/comments` | viewer / editor | threads anchored by quoted text; `thread_id` for replies |
| `PATCH/DELETE /projects/{id}/comments/{cid}` | editor / author or owner | `{resolved?, body?}` |
| `GET/POST /projects/{id}/chat` | viewer | `?after=<timestamp>` for polling |
| `POST /projects/{id}/builds`, `GET .../builds` | viewer | XeLaTeX only; up to 3 passes for cross-references |
| `GET /builds/{id}`, `GET /builds/{id}/artifact`, `POST /builds/{id}/cancel` | viewer | |

Schema for these features: `migrations/004_collaboration.sql`.

## Changes from the 2026-10-20 end-to-end test round

- `POST /api/v1/auth/logout` — revokes the presented bearer token (200 `{data:{logged_out:true}}`, 401 if the token is unknown).
- Login: 10 failed attempts per email within 15 minutes → `429 TOO_MANY_ATTEMPTS`. Passwords are 8–1024 characters (`WEAK_PASSWORD`, `PASSWORD_TOO_LONG`); emails need `local@domain.tld`.
- Every 4xx is the `{code, message}` envelope, including framework rejections (`INVALID_BODY` 422, `BAD_REQUEST` 400, `UNSUPPORTED_MEDIA_TYPE` 415, `PAYLOAD_TOO_LARGE` 413, `METHOD_NOT_ALLOWED` 405) and unknown `/api/v1/*` routes (`404 NOT_FOUND`). The Phase-0 `/api/v1/ws` stub is removed.
- Files: a file and a folder can no longer share a path (`400 PATH_CONFLICT`); PUT with `base_updated_at` for a file deleted meanwhile → `409 STALE_WRITE`; PUT text over a binary file → `409 BINARY_FILE`; DELETE of a missing file → `404`.
- Comments: new threads must anchor to an existing file (`404`); a PATCH that fails validation changes nothing.
- Members: removing a non-member → `404`; the owner cannot remove themselves (`400 OWNER_CANNOT_LEAVE`).
- Project names are limited to 200 characters (not bytes).
- Responses carry `X-Content-Type-Options`, `X-Frame-Options`, `Referrer-Policy`, `Strict-Transport-Security` and a `frame-ancestors 'none'` CSP.
- `GET /builds/{id}/artifact` serves the worker's local PDF after the access check. Cloudinary copies are uploaded as private (`authenticated`) assets; `builds.artifact_url` now stores `cdn:<resource_type>:<public_id>`, and the API only redirects to a signed private-download link (valid 5 minutes) when the local file is missing. Builds uploaded before this change still have public Cloudinary URLs.
- Build DTOs include `artifact_available` (false once retention removed the PDF). The worker keeps the 20 newest PDFs per project, deletes the public CDN copies of builds made before CDN copies became private (their local file stays), and removes artifacts of deleted projects; it runs while idle, at most every 10 minutes.
- Per-project compile settings (owner, `PATCH /projects/{id}`, all optional): `engine` (`xelatex` | `pdflatex` | `lualatex`, default `xelatex`), `compile_timeout_secs` (10–600, default 120), `max_active_builds` (1–5, default 2), `pdf_retention` (0 = keep all, up to 1000, default 20). Invalid values: `400 INVALID_ENGINE` / `INVALID_TIMEOUT` / `INVALID_LIMIT` / `INVALID_RETENTION`; nothing is written unless every field is valid. `POST /projects/{id}/builds` uses the project engine unless the body names another allowed engine. Needs migrations `005` and `006` (applied automatically at API start).

## Appendix — Implemented 2026-10-21: SyncTeX, ZIP, GitHub sync, tracked changes, incremental builds

All routes are under `/api/v1`, need a session token, and use the usual
`{code, message}` error envelope. "Member" = owner, editor or viewer.

### Builds
- `POST /projects/{id}/builds` accepts `clean: bool` (default `false`):
  drop the project's compile cache first ("Recompile from scratch").
- Build DTOs carry `cached` (previous outputs reused) and `clean`.
- `GET /builds/{id}/synctex/forward?file=&line=` (member) →
  `{page, boxes: [{page, x, y, w, h}]}` in PDF points from the page's
  top-left corner. Lines with no output fall back to the nearest typeset
  line. Errors: `INVALID_PATH`, `INVALID_LINE`, `NO_MATCH` (404),
  `SYNCTEX_UNAVAILABLE` (404: build not SUCCEEDED or data removed).
- `GET /builds/{id}/synctex/inverse?page=&x=&y=` (member) → `{file, line}`.
  Errors: `INVALID_POSITION`, `NO_MATCH`, `SYNCTEX_UNAVAILABLE`.

### Projects
- Project DTO: `root_file` (shared main document, may be null).
- `PATCH /projects/{id}` `{root_file}`: editors may change it (other
  settings stay owner-only); `""` resets it. `INVALID_ROOT_FILE` unless it
  is a `.tex` file of the project. A rename of that file updates it.
- `GET /projects/{id}/export.zip` (member): every file;
  `Content-Disposition` with an ASCII `filename` and a UTF-8 `filename*`.
- `POST /projects/import?name=` (body: the ZIP, ≤ 50 MiB) → 201
  `{project_id, name, root_file, files, skipped: [{path, reason}]}`.
  Skips `__MACOSX/`, `.git/`, `.DS_Store`, `Thumbs.db`, `._*`; unwraps a
  single top-level folder; rejects unsafe paths and symlinks per entry;
  per-file limits as uploads (text 1 MiB, binary 10 MiB), ≤ 200 files,
  ≤ 200 MiB unpacked (`ZIP_TOO_LARGE`), `INVALID_ZIP`, `EMPTY_ZIP`. The main
  document is the `.tex` file with `\documentclass` (main.tex first, then
  the shallowest).

### Tracked changes
- `GET /projects/{id}/suggestions` (member) → `{suggestions: [{id, path,
  kind: insert|delete, text, pos_from, pos_to, author_id, author_name,
  created_at}]}`, as last saved by the collaboration service. Suggestions
  are created, accepted and rejected in the live document (Y.Map
  `suggestions`, see `services/collab/src/suggestions.ts`).

### MCP (AI assistants)
`POST /mcp` is a Model Context Protocol endpoint (JSON-RPC over streamable
HTTP; tools: get_selection, get_editor_state, open_file, list_projects,
list_files, read_file, edit_file, write_file, delete_file, compile,
get_build_log). Answers are plain JSON, except `edit_file`, `write_file` and
`compile` when the client accepts `text/event-stream`: those answer as an
SSE stream (keep-alive every 15 s, then one `message` event) because they
can wait longer than a proxy's response timeout. It accepts two kinds of
Bearer token:
- an OAuth access token — clients that sign in (Claude Code via `claude mcp
  add --transport http thotex <base>/mcp` then `/mcp` → Authenticate;
  Claude.ai custom connectors; MCP Inspector);
- a personal token (`POST /api/v1/git/tokens`) — Claude Desktop and other
  clients without sign-in. Without a token, `/mcp` answers 401 with
  `WWW-Authenticate: Bearer resource_metadata="<base>/.well-known/oauth-protected-resource"`.

OAuth 2.1 (MCP authorization spec): `GET /.well-known/oauth-protected-resource`
(RFC 9728), `GET /.well-known/oauth-authorization-server` (RFC 8414),
`POST /oauth/register` (RFC 7591; public clients, redirect URIs https or
http on localhost), the SPA consent page `/oauth/authorize` (signed-in user →
`POST /api/v1/oauth/approve`, PKCE S256 required, one-time code for 10 min),
`POST /oauth/token` (form; `authorization_code` with `code_verifier`, or
`refresh_token`; access 1 h, refresh 30 days, rotated). Codes and tokens are
stored as SHA-256 hashes. `GET /api/v1/oauth/connections` lists the user's
connected apps; `DELETE /api/v1/oauth/connections/{client_id}` revokes them.

### Claude Code IDE bridge
With the project open in ThoTeX, the MCP client works with that editor the
way an IDE extension does (in memory, per user; `crates/api/src/ide.rs`):
- `GET /api/v1/ide/events?tab=<id>` (SSE, keep-alive 20 s): the editor tab's
  command stream — `hello`, `open_file {path, line}`, `review {id, path,
  old, new, summary}`, `review_closed {id}`, `files_changed {paths}`. The
  tab exists while the stream is open.
- `POST /api/v1/ide/state {tab, focused, state}`: the tab's state —
  `{project_id, project_name, root_file, path, selection: {text, truncated,
  start: {line, col}, end}, open_files, unsaved, build: {status,
  diagnostics: [{severity, file, line, message}]} | null, review_edits}`
  (≤ 256 KiB). 404 when the stream is not open. The most recently focused
  tab is the user's editor.
- MCP: `get_selection` / `get_editor_state` read it; `project_id` defaults to
  its project; `open_file` sends `open_file`; with `review_edits` (default
  on) `edit_file` / `write_file` send `review` and wait up to 5 minutes for
  `POST /api/v1/ide/review/{id} {accept, feedback?}` — a rejection or a
  closed tab is a tool error (with the feedback), and a file changed during
  the review is not overwritten. Writes send `files_changed`.
- `GET /api/v1/ide/status` → `{connected, client, seconds_ago, tabs}`:
  an MCP client called in the last 10 minutes (`clientInfo.name` from
  `initialize`).
- `compile` sends `build_done {build_id}` to the tab when the build ends.

### Claude panel (agent in the editor)
Claude next to the editor, on the user's own Anthropic API key
(`crates/api/src/agent.rs`). A Claude subscription sign-in cannot be used
by a third-party app, hence the key.
- `GET /api/v1/me/anthropic-key` → `{configured, hint, updated_at, models}`;
  `PUT {key}` checks the key against the Anthropic API (`GET /v1/models`)
  and stores it AES-256-GCM encrypted, bound to the user
  (`crates/api/src/secret.rs`; server key from `THOTEX_SECRET_KEY` or the
  file `THOTEX_SECRET_FILE`, default `<THOTEX_GIT_ROOT>/.secret.key`, made on
  first use) → 400 `INVALID_KEY`; `DELETE` removes it.
- `GET /api/v1/projects/{id}/agent` → `{model, messages, running}`: the
  caller's conversation on the project (Messages API history; one per user
  per project). `DELETE` starts over (409 `AGENT_BUSY` while running).
- `POST /api/v1/projects/{id}/agent {text, model?, context}` (read access;
  `context` = `{path, selection}` from the editor) → SSE: `start`,
  `append {messages}` (each message as stored), `text {text}` /
  `thinking {text}` deltas, `tool_call {id, name}`, `tool_start {id}`,
  `tool_result {id, is_error}`, `retry {seconds}`, then `done {stop_reason}`
  or `error {message}`. 400 `NO_API_KEY`, 409 `AGENT_BUSY` (one run per user
  per project). Closing the stream stops the run (a diff on screen is
  withdrawn; unanswered tool calls get a "stopped" result on the next
  message).
- The loop: Claude Messages API (`anthropic-version: 2026-10-21`, models
  `claude-opus-5-5` (default) / `claude-sonnet-5-5` / `claude-haiku-5-5`),
  streamed, adaptive thinking, automatic prompt caching, at most 60 model
  calls per message. Tools are the MCP tools fixed to the project (no
  `project_id`, no `list_projects`), with eager input streaming; tool input
  that is not a JSON object is not run (`INVALID_JSON` result). Edits go
  through the editor's review like Claude Code's. The history is append-only
  and replayed as is (thinking blocks intact). `THOTEX_ANTHROPIC_BASE_URL`
  overrides the API base (the QA stack uses
  `deploy/docker/qa/anthropic-mock.mjs`).

### GitHub sync
The browser sends the user's GitHub token in `X-GitHub-Token` with each
call; the server never stores it. GitHub failures map to `GITHUB_*` codes
(never 401): `GITHUB_TOKEN_REQUIRED` (400), `GITHUB_AUTH_FAILED` (403),
`GITHUB_FORBIDDEN` (403), `GITHUB_NOT_FOUND` (404), `GITHUB_RATE_LIMITED`
(429), `GITHUB_ERROR` / `GITHUB_UNREACHABLE` (502).
- Sign in with GitHub (optional; GitHub App from the manifest flow or the
  environment, or an OAuth app): `GET /github/oauth/status` →
  `{configured, install_url, can_setup}` (`can_setup`: this user is the operator); `GET /github/oauth/authorize` →
  `{url}` for a popup (10-minute `state`); GitHub redirects to
  `GET /github/oauth/callback`, a page that puts the token, refresh token,
  expiry and account name in the opener's localStorage and posts
  `{type: 'thotex-github', ok}`. `POST /github/oauth/refresh
  {refresh_token}` → `{token, refresh_token, expires_at}`. Setup
  (operator, in Settings): `POST /github/app/manifest` → `{action, manifest}` for a
  form POST to GitHub; GitHub returns to `GET /github/app/created` (stores the
  app, then redirects to its install page) and, after an install or a change
  of repositories, to `GET /github/app/installed` (posts
  `{type: 'thotex-github-installed'}`). Nothing user-specific is stored.
- `GET /github/repos` → `{login, repos: [{full_name, private, default_branch, can_push}]}` (every page, up to 1000).
- History → GitHub (member, token header): `GET /projects/{id}/github/commits`
  → `{linked, repo, branch, commits: [{sha, message, author, date, url,
  synced}]}` (50 newest on the linked branch; `synced` = the last sync);
  `GET /projects/{id}/github/commits/{sha}` → `{sha, files: [{path, status,
  additions, deletions}]}`.
- `GET /projects/{id}/github` (member) → `{linked, repo, branch,
  base_commit, synced_at, local_changes: {changed, deleted}, remote: {head,
  has_new_commits} | null}` (`remote` only with a token).
- `POST /projects/{id}/github` (owner) `{repo, branch?, create?, private?}`
  → 201 `{repo, branch, commit}`: link an empty repository or a new branch
  (optionally creating the repository) and push the project as its first
  commit. `INVALID_REPO`, `INVALID_BRANCH`, `ALREADY_LINKED`,
  `BRANCH_NOT_EMPTY`, `REPO_EXISTS`.
- `DELETE /projects/{id}/github` (owner): unlink.
- `POST /projects/{id}/github/push` (editor) `{message?}` →
  `{pushed, commit, changed, deleted}`; `REMOTE_CHANGED` (409) while GitHub
  has commits not pulled yet.
- `POST /projects/{id}/github/pull` (editor) → `{pulled, commit, updated,
  deleted, conflicts: [{path, resolution}], conflict_count, skipped}`.
  Text changed on both sides is merged line by line; clashing lines get
  `<<<<<<< ThoTeX` / `=======` / `>>>>>>> GitHub` markers.
- `GET /projects/{id}/github/branches` → `{current, branches}` (the linked
  repository's branches, up to 300, current first).
- `POST /projects/{id}/github/switch` (editor) `{branch, create?, discard?}`:
  `create` makes the branch on GitHub at the last synced commit and links
  it (files and unpushed changes stay) → `{switched, created, branch,
  from}`; otherwise the project's files become the branch head's →
  `{switched, branch, from, commit, updated, deleted, skipped}`, refused with
  `LOCAL_CHANGES` (409) while there are unpushed changes unless `discard`
  (they stay in the file history). `NO_BRANCH` (404), `BRANCH_EXISTS` (409),
  `NOTHING_TO_BRANCH` (400).
- `POST /projects/{id}/github/restore` (editor) `{sha}` → `{restored,
  updated, deleted, skipped}`: the project's files become those of a commit
  of the linked repository; the result is a local change to push.
- `POST /projects/import/github` `{repo, branch?, name?}` → 201: the branch
  becomes a new project, linked at its head commit.

## Appendix — TeX tools (2026-10-21)

Builds carry a `kind` (`pdf` | `diff` | `html` | `odt` | `arxiv` | `preview`,
migration 010). `GET /projects/{id}/builds` lists `pdf` builds only;
`?kind=tools` lists diffs and exports. Previews have their own limit (two
active per project; a new preview cancels queued ones) and are removed after
an hour, diffs and exports after two days. All need any project role
(like compiling). Missing TeX Live tools fail the build with `TOOL_MISSING`.

- `GET /tex/tools` → `{lint, diff, html, odt, arxiv, svg, preview}`: which
  tools are installed (see `deploy/dev/install-tex-tools.sh`).
- `GET /tex/packages` → `{packages, classes}` installed (from ls-R).
- `GET /tex/packages/{name}` → `{name, installed, found, caption,
  description, version, doc_url, ctan_url}` (CTAN JSON API, cached a day).
- `GET /tex/fonts` → `{fonts: [{family, source: texlive|system, styles:
  [{style, id}]}]}`; `GET /tex/fonts/{id}` → the font file.
- `POST /projects/{id}/lint` `{text}` → `{items: [{line, column, length,
  code, severity, message}]}` (ChkTeX, stdin only, 8 s, 60/min per user;
  `TEXT_TOO_LARGE`, `RATE_LIMITED`, `LINT_TIMEOUT`).
- `POST /projects/{id}/diff` `{version_id | at | branch, root_file?}` → 201
  `{build_id}`: latexdiff against the project as of a history version or
  time (text files), or a git branch. `INVALID_COMPARISON`,
  `NO_OLD_VERSION`, `NO_BRANCH`, `TOO_LARGE`; worker codes `DIFF_FAILED`.
- `POST /projects/{id}/exports` `{format: html|odt|arxiv, root_file?}` →
  201 `{build_id}`: compile, then make4ht (HTML with MathJax, ODT) or
  latexpand (main file flattened, .bbl inlined, plus every project file the
  compile read). Worker code `EXPORT_FAILED`.
- `POST /projects/{id}/preview` `{preamble, body, format?: pdf|svg,
  root_file?}` → 201 `{build_id}`: the body typeset alone (preview package,
  tight page) after the preamble; SVG via DVI + dvisvgm. `INVALID_PREVIEW`.
- `GET /builds/{id}/export` → the diff or preview PDF, the SVG, the .odt or
  a zip (HTML, arXiv). Served as attachments with `Content-Security-Policy:
  sandbox`. `EXPORT_GONE` after cleanup, `NOT_AN_EXPORT` for `pdf` builds.
- `POST /builds/{id}/synctex/lines` `{lines: [{file, line}]}` (≤ 300) →
  `{lines: [{file, line, boxes}]}` (bad boxes in the PDF).

Worker hardening in the same change: artifacts (PDF, SyncTeX, exports) are
copied only when they are regular files, so a symlink a compiler run
creates (LuaTeX can) never makes the worker copy a host file.

Note (2026-10-21): an outside service that cannot be reached answers `424`
(`FETCH_FAILED` for linked files, `REFS_UNREACHABLE` / `REFS_ERROR` for
references) instead of 502 — Cloudflare replaces an origin 502 with its own
HTML page, which hid the JSON error from the app.
