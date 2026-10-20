# ThoTeX — Security Architecture and Threat Model

**Document:** `docs/SECURITY.md`  
**Project:** ThoTeX  
**Status:** Security requirements — implementation and verification pending  
**Audience:** AI coding agents, backend engineers, frontend engineers, infrastructure engineers

Related documents:

- `MASTER_SPECIFICATION.md`
- `AGENTS.md`
- `docs/IMPLEMENTATION_PLAN.md`
- `docs/API.md`
- `docs/DATABASE.md`
- `README.md`

---

## 1. Purpose

This document defines the security requirements, threat model, security boundaries, and verification procedures for ThoTeX.

ThoTeX is a multi-user, browser-based LaTeX platform. Users can edit source files, collaborate in real time, compile documents, manage Git repositories, and install or select LaTeX packages.

These capabilities create security risks beyond those of a conventional CRUD web application. In particular, project contents are untrusted input, compilation executes complex software over user-controlled documents, and Git and package operations may access external resources.

The implementation agent must treat security as a core architectural requirement, not as a final hardening task.

The system must protect:

1. User accounts, sessions, and credentials.
2. Private workspaces, source files, and compiled documents.
3. Real-time collaboration channels and document state.
4. The host operating system and other containers from untrusted compilation workloads.
5. Git repositories, remote credentials, and network access.
6. Package installation and compiler environments.
7. Build artifacts, logs, and operational metadata.
8. Database integrity and service availability.

Security-sensitive features must not be marked complete merely because their happy-path behavior works.

The AI coding agent MUST implement security controls at the appropriate system boundary and provide evidence that the controls work.

---

## 2. Security Principles

### 2.1 Deny by default

Every protected resource and operation MUST be inaccessible unless explicitly authorized.

Missing, invalid, expired, or unverifiable authorization information MUST result in denial.

### 2.2 Treat project content as untrusted

The following MUST be considered untrusted:

- `.tex`, `.bib`, `.sty`, `.cls`, and other uploaded files.
- Images, fonts, and other document assets.
- Project ZIP archives.
- Git repositories and commit contents.
- Git remote URLs.
- Package names and package metadata.
- Compiler logs and generated output.
- Filenames, file paths, and document identifiers.
- Client-supplied build settings.

A file extension MUST NOT be treated as proof that a file is safe.

### 2.3 Enforce security on the server

Frontend checks are for user experience, not authorization.

The backend MUST independently enforce project permissions, quotas, path restrictions, operation policies, and access to generated artifacts.

### 2.4 Isolate dangerous operations

LaTeX compilation, package installation, and Git network operations MUST NOT inherit unrestricted access to the API's credentials, host filesystem, internal services, or other users' data.

### 2.5 Minimize privileges

Every process, service account, container, and database role SHOULD receive only the permissions needed for its responsibilities.

### 2.6 Fail safely

If a security check, permission lookup, sandbox setup, or artifact validation fails, the operation MUST fail safely.

The system MUST NOT silently bypass a failed security check to keep a feature working.

### 2.7 Preserve confidentiality and integrity

ThoTeX MUST prevent unauthorized disclosure, modification, deletion, or execution involving project content, credentials, collaboration state, and build artifacts.

Availability MUST also be protected against abusive builds, excessive uploads, expensive Git operations, and resource exhaustion.

---

## 3. Threat Model

### 3.1 Assets to protect

| Asset | Primary risk |
|---|---|
| User accounts | Account takeover and session theft |
| Sessions and tokens | Unauthorized access |
| Workspace membership | Unauthorized project access |
| LaTeX source files | Data theft or destructive modification |
| Collaboration state | Unauthorized edits, leakage, or corruption |
| Git credentials | Repository compromise |
| Git repositories | Data loss or cross-project access |
| Git remotes | Server-side request forgery and credential leakage |
| Compiler workers | Remote code execution and resource exhaustion |
| Package environments | Malicious or unexpected executable content |
| PDFs and build logs | Private document disclosure |
| Database | Data exposure, tampering, or deletion |
| Secrets | Exposure through files, logs, APIs, or builds |
| Host and Docker daemon | Container escape and host compromise |
| Service availability | Denial of service and resource exhaustion |

### 3.2 Adversaries

Assume ThoTeX may be attacked by:

1. An unauthenticated Internet user.
2. An authenticated user attempting to access another user's project.
3. A malicious workspace member with limited permissions.
4. A user uploading a crafted `.tex`, `.bib`, image, archive, or other project file.
5. A user attempting to exploit LaTeX compilation.
6. A user supplying a malicious Git remote URL.
7. A malicious or compromised package source.
8. A user attempting to exhaust CPU, memory, storage, or build capacity.
9. A compromised dependency or container image.
10. An attacker exploiting an application vulnerability to reach internal infrastructure.
11. A compromised application component attempting to access resources beyond its role.

An authenticated user must not automatically be considered trustworthy.

### 3.3 Security objectives

The system must provide:

- Confidentiality: users can access only authorized resources.
- Integrity: project data and operation state cannot be modified without authorization.
- Availability: expensive operations have enforceable limits.
- Isolation: untrusted builds cannot access unrelated workloads or the host.
- Accountability: security-relevant actions are traceable.
- Recoverability: failures and destructive operations can be recovered from verified backups.

### 3.4 Security assumptions

The architecture assumes that:

- The operating system and host kernel are patched and managed responsibly.
- Container images and dependencies are obtained from trusted sources and updated.
- Deployment secrets are not deliberately disclosed to users.
- The deployment operator protects administrative access to the host.
- Security controls are tested against the actual deployment configuration.

These assumptions do not remove the requirement to isolate user workloads or minimize the impact of a compromised service.

---

## 4. Security Architecture

Use separate trust boundaries for the browser-facing API, collaboration service, and compilation environment.

```mermaid
flowchart TB
    U[Browser] -->|HTTPS / WSS| P[Reverse Proxy]
    P --> API[Rust API]
    P --> COL[Collaboration Service]

    API --> DB[(PostgreSQL)]
    API --> STORE[Project Storage]
    API --> QUEUE[Durable Job Queue]

    QUEUE --> WORKER[Trusted Build Orchestrator]
    WORKER --> SANDBOX[Isolated Compiler Sandbox]
    SANDBOX --> ART[Artifact Storage]

    API --> GIT[Restricted Git Operations]
    GIT --> REMOTE[Approved External Git Hosts]

    SANDBOX -. No host access .-> HOST[Host OS / Docker Daemon]
```

The diagram is logical, not a deployment guarantee. Network policies, container permissions, and storage mounts must enforce the stated boundaries.

### 4.1 Trust zones

**Zone A — Browser**

- User-controlled environment.
- All client input is untrusted.
- Frontend validation improves usability but is never an authorization or security boundary.

**Zone B — Public edge**

- Reverse proxy, HTTPS termination, request-size limits, connection limits, and routing.
- Only intended public endpoints are exposed.

**Zone C — Application services**

- Rust API and collaboration service.
- Authenticate users, enforce authorization, validate requests, and coordinate operations.

**Zone D — Trusted infrastructure**

- PostgreSQL, durable queue, project storage, secret storage, and internal service configuration.
- Must not be directly exposed to the public Internet.

**Zone E — Untrusted execution**

- Compiler and package-related workloads.
- Treat all source files and compilation inputs as potentially hostile.
- Must not inherit the trust or privileges of the API process.
- The compiler environment MUST be treated as potentially compromised during and after processing untrusted input.

---

## 5. Authentication and Sessions

### 5.1 Password handling

If password authentication is supported:

- Hash passwords with a reputable implementation of Argon2id or another approved password-hashing algorithm.
- Never log or store plaintext passwords.
- Apply reasonable password-length limits and request-size limits.
- Use generic authentication error messages to reduce account enumeration.
- Rate-limit login and password-reset attempts.
- Use secure, expiring, single-use password-reset tokens; store only hashes of reset tokens and never log them.
- Invalidate relevant sessions after password reset or account compromise.

Do not implement custom cryptographic algorithms.

### 5.2 Session security

Prefer secure server-managed sessions for the initial deployment.

For browser sessions:

- Set `Secure` cookies when served over HTTPS.
- Set `HttpOnly`.
- Use an appropriate `SameSite` policy.
- Scope cookie `Domain` and `Path` as narrowly as practical.
- Rotate session identifiers after authentication and privilege changes.
- Enforce idle and absolute expiration.
- Revoke sessions on logout and account suspension.
- Invalidate the server-side session on logout rather than merely hiding the user interface.

The frontend MUST handle expired sessions gracefully without exposing private project content.

Avoid placing long-lived bearer tokens in `localStorage`.

Session tokens must be generated using a cryptographically secure random source. Store only a cryptographic hash of the token where the authentication design permits it.

### 5.3 Cross-site request forgery

If browser authentication relies on automatically attached cookies, state-changing requests MUST have appropriate CSRF protections.

Depending on the architecture, controls SHOULD include:

- CSRF tokens or an equivalent verified mechanism.
- Origin validation.
- Appropriate `SameSite` cookie settings.
- Restricting accepted content types and request methods.

`SameSite` alone MUST NOT be assumed to protect every application flow.

### 5.4 Multi-factor authentication

MFA MAY be deferred from the initial MVP, but the authentication design SHOULD allow it to be added without redesigning every authorization boundary.

Administrative accounts SHOULD receive stronger protection where practical.

### 5.5 Account and privilege changes

Recheck account status and authorization before sensitive operations.

Examples:

- Inviting or removing workspace members.
- Changing workspace ownership.
- Creating or deleting projects.
- Downloading private artifacts.
- Configuring Git remotes.
- Installing packages.
- Triggering expensive builds.

Long-lived WebSocket connections must not remain authorized indefinitely after membership is revoked. Define a mechanism for revalidation and forced disconnection.

---

## 6. Authorization and Multi-Tenant Isolation

### 6.1 Mandatory rule

**Knowing a project UUID, build ID, artifact ID, or operation ID never grants access to it.**

Every request involving a protected resource must validate:

1. The caller's authenticated identity.
2. The resource's ownership or workspace relationship.
3. The caller's effective role.
4. The requested action's required permission.
5. Any additional restrictions for the operation.

The backend MUST NOT rely solely on a frontend route guard or a previously authorized page load.

A resource identifier is not an authorization credential.

### 6.2 Centralized authorization

Create reusable Rust authorization services or policy functions.

For example:

- `can_view_project`
- `can_edit_project`
- `can_manage_members`
- `can_trigger_build`
- `can_manage_git`
- `can_manage_packages`
- `can_delete_project`

Use domain-appropriate names and explicit return values. Do not scatter slightly different role checks across unrelated handlers.

### 6.3 Permission matrix

The following is a starting proposal. Final permissions must match the product contract.

| Action | Owner | Admin | Editor | Viewer |
|---|---:|---:|---:|---:|
| View project | Yes | Yes | Yes | Yes |
| Edit source | Yes | Yes | Yes | No |
| Compile project | Yes | Yes | Yes | Optional |
| Manage members | Yes | Yes | No | No |
| Configure Git remotes | Yes | Yes | Restricted | No |
| Push to remote | Yes | Yes | Restricted | No |
| Manage package environment | Yes | Yes | Restricted | No |
| Delete project | Yes | Policy-dependent | No | No |
| Transfer ownership | Yes | No | No | No |

Define `Restricted` explicitly before implementing it. Do not interpret it differently across endpoints.

Every new endpoint MUST explicitly state which permissions it requires.

### 6.4 Error behavior

Return consistent errors for forbidden and nonexistent resources where revealing resource existence would leak private information.

Never include another user's email, project name, source code, storage path, or Git URL in an unauthorized response.

### 6.5 Membership revocation

When access is revoked, the application MUST invalidate or revalidate affected access paths, including:

- Subsequent API requests.
- Active collaboration connections.
- New build requests.
- Artifact downloads.
- Git operations.
- Package environment operations.

Pending operations MUST follow a documented policy. A revoked user MUST NOT be able to start new unauthorized operations or retrieve protected results.

### 6.6 Administrative access

Administrative endpoints MUST use explicit authorization rules and SHOULD be separated from ordinary user workflows.

Internal service credentials MUST NOT be reused as browser-facing authorization credentials.

---

## 7. LaTeX Compilation Sandbox

This is the highest-priority execution security boundary in ThoTeX.

LaTeX compilation is not a safe operation merely because the source file ends in `.tex`. TeX engines, auxiliary tools, package code, external converters, and related processes can introduce file access, process execution, network access, and resource-exhaustion risks.

### 7.1 Process isolation

Run each build in an isolated execution environment.

Minimum requirements:

- Run as a dedicated non-root user.
- Do not mount the Docker socket.
- Do not run the compiler with privileged container settings.
- Do not share writable host directories with untrusted builds.
- Use a dedicated temporary workspace per build.
- Use a read-only base compiler image where practical.
- Expose only the input snapshot and designated output directory.
- Restrict Linux capabilities.
- Apply appropriate seccomp and AppArmor or SELinux controls where available.
- Apply CPU, memory, process-count, disk, and execution-time limits.
- Terminate the full process tree on cancellation or timeout.
- Destroy or reset the sandbox after execution.
- Do not run the Rust API process inside the same untrusted execution context as the compiler.

A container is useful isolation, but it is not an absolute security boundary. Evaluate stronger sandboxing, such as gVisor, a microVM, or another hardened runtime, based on the deployment threat model and operational constraints.

### 7.2 Network access

The compiler should have no network access by default.

Package downloads must occur in a controlled environment or through a dedicated package-management process. Do not let arbitrary TeX source files download resources directly from the Internet during compilation.

If network access is ever enabled for a specific feature:

- Document the business requirement.
- Restrict destinations and protocols.
- Prevent access to cloud metadata endpoints and internal services.
- Apply network-level egress controls.
- Test bypass techniques.
- Ensure the feature cannot be enabled through arbitrary source-file commands.

Do not assume that an application-level URL check is sufficient to prevent network abuse.

### 7.3 Filesystem isolation

The compiler must only see the files it needs.

- Mount source snapshots read-only whenever possible.
- Use a separate writable output directory.
- Do not expose `/etc`, home directories, application secrets, SSH directories, or host paths unnecessarily.
- Do not place database credentials or Git credentials in the compiler environment.
- Do not allow the compiler to select arbitrary host filesystem paths.
- Validate output files before moving them to artifact storage.

Use immutable source snapshots rather than compiling directly against an active project directory.

### 7.4 Resource limits

Apply per-build limits for:

- Wall-clock execution time.
- CPU time and CPU share.
- Memory.
- Process count.
- Source archive size.
- Number of files.
- Individual file size.
- Total extracted size.
- Output size.
- Log size.
- Concurrent builds per user and workspace.

Enforce limits at both the application scheduler and operating-system or container-runtime level.

A timeout in Rust alone is insufficient if child processes survive after the parent is cancelled.

### 7.5 Compiler command execution

Never concatenate user input into a shell command.

Use a fixed executable path and structured process arguments, such as Rust's `std::process::Command`.

- Validate the selected engine against an allowlist.
- Validate the root file as a safe relative path.
- Allow only explicitly supported compiler options.
- Do not accept arbitrary shell fragments.
- Use a controlled working directory.
- Sanitize environment variables.
- Use fixed locale and predictable execution settings where appropriate.
- Capture stdout and stderr with bounded output.
- Terminate all descendants when the operation ends.

Avoid shell wrappers where direct process execution is sufficient.

### 7.6 Compiler output

Compiler logs and diagnostics may contain source excerpts, paths, or other private information.

- Restrict log access to authorized project members.
- Apply log-size limits.
- Redact secrets.
- Do not return raw internal infrastructure paths.
- Validate artifact paths and file types.
- Generate artifact storage keys on the server.
- Avoid serving arbitrary compiler-produced files as active HTML or executable content.

Serve PDFs with an appropriate content type and safe download or preview behavior. Apply restrictive content-security policies to any content rendered from untrusted project files.

### 7.7 Compiler image management

Compiler images and TeX Live installations MUST be version-controlled and updated deliberately.

Use pinned image versions or digests where appropriate, maintain a patching process, and rebuild images when security fixes are required.

Avoid silently downloading and executing arbitrary tools during every build.

### 7.8 Escape-response assumption

The architecture MUST assume that a compiler escape is possible in principle.

The resulting impact SHOULD be limited by process isolation, filesystem restrictions, network policy, resource quotas, and the absence of valuable credentials inside the build environment.

### 7.9 Mandatory compiler security tests

Test:

1. An infinite or excessively expensive compilation.
2. A project that attempts to exhaust memory.
3. A project that creates excessive output.
4. A project attempting to read a file outside its build directory.
5. A project attempting outbound network access.
6. A project attempting to invoke an external command.
7. Cancellation while child processes are running.
8. A worker crash during compilation.
9. A malicious generated symlink.
10. A build attempting to access another project's files.
11. Artifact retrieval by an unauthorized user.
12. Temporary-file cleanup after failures.
13. Timeouts, memory/CPU limits, and filesystem isolation from inside the actual deployed sandbox.
14. That the sandbox has no Docker socket or application secrets.

Passing ordinary successful compilation tests is NOT sufficient evidence of sandbox security.

---

## 8. Git Integration Security

Git commands can interact with local files, configuration, credentials, and external network destinations. Treat Git operations as privileged application features.

### 8.1 Repository isolation

- Resolve repositories from server-generated project storage identifiers.
- Never accept arbitrary repository filesystem paths from users.
- Do not let a project operation escape its designated repository directory.
- Avoid following untrusted symlinks outside the repository boundary.
- Serialize conflicting repository mutations.
- Restrict concurrent operations on the same repository.
- Ensure one project's working tree cannot be used to access another project's files.

Use safe Git invocation with explicit arguments and a controlled environment.

### 8.2 Remote URL validation and SSRF

A malicious remote URL may target internal services or infrastructure.

Define an explicit supported-protocol policy. For example, HTTPS remotes may be supported first, while SSH remotes can be added with dedicated key isolation.

Reject or restrict:

- Unsupported URL schemes.
- Embedded credentials in URLs.
- Loopback and private network destinations unless explicitly authorized for a self-hosted configuration.
- Cloud metadata endpoints.
- Unexpected ports.
- Local filesystem paths.
- URL formats that bypass validation through alternate parsing.

DNS resolution and redirects can complicate network-destination validation. Enforce egress restrictions at the network layer as well. The policy MUST be robust against DNS rebinding and equivalent address-resolution edge cases, including IPv4/IPv6 representations.

For self-hosted deployments, administrators may need private Git servers. Provide an explicit administrative allowlist or configuration mechanism instead of weakening the global protection for every user.

### 8.3 Credentials

- Never expose credentials in the frontend.
- Never log credentials.
- Never persist plaintext access tokens in Git configuration that is visible to unrelated processes.
- Avoid embedding tokens in remote URLs.
- Use short-lived or narrowly scoped credentials where supported.
- Separate credentials by user, workspace, or integration according to the product's authorization model.
- Support revocation and rotation.
- Ensure credentials are not mounted into compiler sandboxes.

Git credential access must be authorized separately from ordinary source editing.

### 8.4 Hooks and filters

Untrusted repositories may contain Git hooks, filters, configuration, and other features that can execute programs or alter behavior.

The Git execution policy MUST prevent untrusted repository content from causing arbitrary command execution during routine operations.

Do not execute hooks or custom filters from untrusted repositories unless the operation has been explicitly reviewed and safely isolated.

### 8.5 Resource limits

Git network operations MUST have timeouts and resource limits.

Large repositories, oversized packs, malicious repository contents, and excessive history MUST not be allowed to consume unlimited CPU, memory, or disk.

### 8.6 Destructive operations

Require explicit user intent and clear feedback for:

- Force push.
- Branch deletion.
- Discarding local changes.
- Resetting a branch.
- Replacing project contents during a pull.
- Removing a configured remote.

Before destructive operations, detect relevant uncommitted or unsynchronized collaboration state. Reject operations that could silently destroy newer edits.

### 8.7 Git security tests

Test:

- Access to another user's repository.
- Malicious repository paths.
- Remote URLs targeting internal infrastructure.
- DNS resolution changes between validation and connection.
- Credential leakage in logs.
- A repository containing malicious hooks or filters.
- Oversized or malformed repository data.
- Timeouts during push and fetch.
- Branch switching with uncommitted collaborative changes.
- Conflicting concurrent Git operations.

---

## 9. Package Manager Security

ThoTeX will expose package-management functionality, but package installation can alter compiler behavior and introduce executable code into the build environment.

### 9.1 Package sources

- Use trusted, configured package repositories.
- Prefer pinned or otherwise reproducible package metadata.
- Validate package names against the package manager's supported format.
- Do not interpret arbitrary user strings as shell commands.
- Apply request and installation limits.
- Record package operations and outcomes.
- Define how unavailable, incompatible, or vulnerable package versions are handled.
- Package downloads MUST use secure transport and verify integrity where supported.
- Repository configuration MUST NOT be freely replaceable by an ordinary user unless that capability is explicitly supported and isolated.

### 9.2 Immutable environments

Prefer immutable, versioned environments over modifying a shared compiler installation while other users are compiling.

An environment change should:

1. Create a candidate environment.
2. Resolve package dependencies.
3. Perform installation in a restricted process.
4. Validate the resulting environment.
5. Record its manifest and content identity.
6. Activate it only after successful completion.

A failed installation must not corrupt the active environment used by unrelated projects.

If packages are installed into a shared environment, installation or update MUST be restricted to authorized administrative operations. A user MUST NOT be able to modify the compiler environment used by unrelated projects without explicit authorization.

### 9.3 Package execution

Do not assume packages are harmless because they are distributed through a legitimate repository. Packages may contain TeX macros or related executable content that performs unsafe actions when compiled.

The compiler sandbox remains mandatory after package installation.

Package installation must not execute arbitrary package-provided scripts in the API process. It must run inside a restricted environment with resource limits.

### 9.4 Build reproducibility

Builds SHOULD record the package environment identifier or version used.

Package environment updates MUST NOT silently change the documented environment of an existing project without the expected confirmation and metadata update.

### 9.5 Package operation tests

Test:

- Invalid package names.
- Unauthorized package installation.
- Concurrent updates.
- Failed downloads.
- Partial installation failure.
- Environment corruption and recovery.
- Attempts to access arbitrary filesystem paths.
- Attempts to run arbitrary commands through package configuration.

---

## 10. File Upload and Archive Extraction

Project uploads may contain crafted files or archive entries intended to escape the project directory or exhaust resources.

### 10.1 Input validation

Apply limits to:

- Request body size.
- Individual file size.
- Total project size.
- File count.
- Filename length.
- Directory depth.
- Archive extraction size.
- Compression ratio.
- Import duration.

Do not rely exclusively on file extensions or client-provided MIME types.

### 10.2 Path traversal protection

Reject unsafe paths, including:

- Absolute paths.
- Parent-directory traversal.
- Platform-specific path separators that bypass normalization.
- NUL characters and invalid path components.
- Archive entries that resolve outside the extraction root.
- Symlinks or hard links that escape the allowed directory.

Canonicalize or safely resolve destination paths before writing. Ensure that path validation cannot be bypassed through symlinks or time-of-check/time-of-use races.

String-prefix checks MUST NOT be the sole path-containment control. Where practical, use safe filesystem APIs and operations relative to an already-open project directory handle.

Prefer extracting archives into a fresh isolated directory with no pre-existing attacker-controlled symlinks.

### 10.3 Symlink policy

Project import and extraction MUST have a documented symlink policy.

A safe initial policy is to reject symlinks and special filesystem entries in uploaded archives unless a thoroughly tested requirement justifies supporting them.

If symlinks are supported later, they MUST NOT resolve outside the authorized project root or provide access to host resources.

### 10.4 File handling

- Use generated internal storage identifiers.
- Keep uploaded content out of executable application directories.
- Do not trust a file simply because its extension is `.tex`, `.pdf`, or `.bib`.
- Validate archive structure before importing.
- Avoid automatically rendering uploaded HTML or SVG in a privileged application origin.
- Keep user-controlled files separate from server configuration and secrets.
- Files MUST be stored outside executable public directories and served only through authorized access paths.

### 10.5 File deletion and overwrite

Operations that delete or overwrite user content SHOULD support appropriate confirmation and recovery behavior.

Filesystem failures MUST be surfaced. A failed operation MUST NOT be reported as successful simply because the frontend initiated it.

### 10.6 File downloads

Download endpoints MUST check current authorization.

Response headers SHOULD prevent unintended inline execution or content interpretation when serving untrusted files.

Private source files MUST NOT be placed in publicly readable object-storage buckets or static web directories.

---

## 11. Real-Time Collaboration Security

Collaboration is a privileged access channel, not merely a transport for text.

### 11.1 Connection authorization

Before establishing a document session:

1. Authenticate the user.
2. Validate the requested project and document.
3. Check workspace membership and required permissions.
4. Authorize access to the specific document.
5. Apply connection and message-size limits.

Do not rely on an opaque document identifier as an access-control mechanism.

It MUST NOT accept a client-supplied document name as proof of permission.

### 11.2 Message validation

- Validate protocol messages.
- Limit message size and update frequency.
- Apply per-user and per-connection quotas.
- Handle malformed or unexpected messages safely.
- Bound presence metadata.
- Avoid storing sensitive personal information in presence records.
- Rate-limit reconnect loops and connection creation.

Limits SHOULD be configurable for different deployment sizes.

### 11.3 Revocation and isolation

- Disconnect users after access is revoked.
- Prevent cross-project document subscriptions.
- Scope collaboration persistence keys by trusted server-side project identity.
- Do not allow clients to select arbitrary storage keys.
- Ensure a malformed update cannot corrupt unrelated documents.
- Test reconnection and recovery against persisted state.
- Collaborative document persistence MUST preserve project isolation: the persistence layer MUST NOT allow a document identifier from one project to resolve to another project's content.
- When project membership changes, active connections MUST be revalidated or terminated according to the access-revocation policy.

### 11.4 Collaborative integrity

The implementation MUST define how edits are reconciled with file rename, deletion, Git branch switching, imports, and restores.

It MUST NOT allow stale collaborative state to silently overwrite a newer restored or checked-out project revision.

### 11.5 Origin and transport protection

- Use HTTPS and WSS in production.
- Validate WebSocket origins when browser cookies are used.
- Configure reverse-proxy upgrade handling correctly.
- Authenticate WebSocket sessions explicitly.
- Apply idle timeouts and connection limits.
- Do not trust the `Origin` header as the sole authentication mechanism.

Origin validation is not a substitute for authentication.

### 11.6 Required tests

Test at least:

- An unauthorized user attempting to join a document.
- A user attempting to join another project's document by changing an identifier.
- A viewer attempting to edit.
- A revoked member remaining connected.
- An oversized or malformed update.
- Excessive connection attempts.
- A restart followed by document recovery.
- A collaboration persistence failure.

---

## 12. API and Frontend Security

### 12.1 Request validation

Validate all inputs at the Rust API boundary:

- UUIDs and identifiers.
- String lengths.
- Enum values.
- Pagination limits.
- Filenames and relative paths.
- Build options.
- Package names.
- Git URLs.
- Invitation roles.
- JSON request schemas.

Use SQLx parameterized queries. Never interpolate user input directly into SQL strings. Dynamic table names, ordering expressions, and other SQL fragments MUST be selected from explicit allowlists when dynamic behavior is necessary.

Never rely on TypeScript types alone to validate incoming HTTP requests.

### 12.2 CSRF, XSS, and content security

If cookie-based authentication is used:

- Apply CSRF protections to state-changing endpoints.
- Validate request origins where appropriate.
- Use safe cookie settings.

For frontend rendering:

- Prefer text rendering over injecting arbitrary HTML.
- Avoid unsafe HTML APIs.
- Sanitize any feature that intentionally renders untrusted HTML.
- Treat project-generated previews as untrusted content.
- Configure a restrictive Content Security Policy appropriate to the application.

A proposed starting policy may include `default-src 'self'`, `object-src 'none'`, and `frame-ancestors 'self'`, but the final policy must be validated against the actual SvelteKit build and required integrations. Avoid enabling broad script sources simply to make a feature work.

The frontend MUST safely render user-controlled filenames, project metadata, compiler logs, bibliography values, and other untrusted text.

### 12.3 CORS and security headers

- Use an explicit allowlist of trusted frontend origins.
- Do not combine credentialed requests with a wildcard allowed origin.
- Configure `X-Content-Type-Options: nosniff`.
- Set a suitable `Referrer-Policy`.
- Set HSTS only when the production HTTPS deployment is correctly configured.
- Define `Permissions-Policy` based on actual application requirements.
- Use clickjacking protection through CSP `frame-ancestors` and/or an appropriate `X-Frame-Options` policy.

Do not treat security headers as a replacement for access control, sandboxing, or secure application logic.

CORS is not a replacement for authorization or CSRF protection.

### 12.4 Error responses

Return stable public error codes without exposing:

- Stack traces.
- Internal service hostnames.
- Filesystem paths.
- Database connection details.
- Secret values.
- Internal network addresses.
- Raw process environments.
- SQL statements.
- Environment variables.
- Other users' resource existence where that information is sensitive.

Store diagnostic details in access-controlled server logs with appropriate redaction.

### 12.5 Rate limiting

Apply rate limits to sensitive or resource-intensive endpoints, including:

- Login and password reset.
- Workspace invitations.
- Project creation.
- File imports and exports.
- Build submission.
- Git network operations.
- Package operations.
- WebSocket connection attempts.

Rate limiting SHOULD account for user, session, IP address, and resource where appropriate. Avoid treating IP address as the only identity signal.

### 12.6 PDF preview

PDF.js MUST process only authorized artifacts or explicitly supported document sources.

PDF previews MUST NOT bypass project authorization.

Any external links or interactive features in documents SHOULD follow a documented safety policy.

### 12.7 Browser storage

Do not store session secrets in `localStorage` unless a specific, reviewed authentication design requires it.

Prefer secure cookie-based session handling where appropriate.

Client-side persistence of unsynchronized document edits MUST have a clear lifecycle and MUST avoid leaking one user's content into another user's session on shared devices.

---

## 13. Database Security

- Keep PostgreSQL on a private network.
- Do not expose database ports publicly by default.
- Use separate database roles for migrations and normal application access where practical.
- Grant the application only the permissions it needs.
- Require secure credentials and rotate them according to policy.
- Use TLS for database connections when crossing untrusted networks.
- Protect backups and migration artifacts.
- Use SQLx parameterized queries.
- Apply authorization checks before retrieving private records.
- Review foreign-key and deletion behavior to prevent unintended data loss.
- Define deletion behavior for projects, workspaces, accounts, build artifacts, and related Git repositories, accounting for dependent resources and backups. The UI MUST NOT report deletion as complete if critical dependent data remains accessible contrary to the documented policy.

Do not use the PostgreSQL superuser account for routine application requests.

Database credentials MUST be supplied through a secure deployment mechanism. They MUST NOT be committed to Git, included in frontend build variables, or copied into compiler environments.

Backups containing private user data SHOULD be encrypted at rest and protected by access controls. Backups MUST be treated as sensitive production data: limit access, encrypt where appropriate, define retention and deletion policies, and preserve ownership and permission boundaries on restore. A restore procedure MUST preserve ownership and permission boundaries.

If row-level security is introduced, test it under the actual connection-pooling model and verify that request-specific identity cannot leak between pooled connections.

---

## 14. Docker and Deployment Security

### 14.1 Container configuration

Where supported, containers SHOULD:

- Run as non-root.
- Drop unnecessary Linux capabilities.
- Use read-only root filesystems when practical.
- Use explicit writable volumes.
- Apply CPU and memory limits.
- Avoid privileged mode.
- Avoid host networking unless explicitly justified.
- Avoid mounting sensitive host paths.
- Avoid mounting the Docker socket.
- Pin container images to approved versions or immutable digests.
- Avoid unnecessary packages in production images.
- Keep secrets out of image layers and source control.

Never mount the Docker socket into the API, collaboration, or compiler container.

### 14.2 Network exposure

Publicly expose only the reverse proxy or explicitly intended public services.

PostgreSQL, Redis, internal job queues, compiler workers, and internal administration endpoints should not have public port bindings by default.

Use separate Docker networks where practical to reduce unnecessary service-to-service reachability.

Keep PostgreSQL and Redis on private internal networks. Restrict compiler-worker network access. Allow only required service-to-service communication. Configure WebSocket proxying correctly. Use persistent volumes for required durable data.

### 14.3 Cloudflare Tunnel and reverse proxies

If Cloudflare Tunnel is used:

- Avoid exposing a parallel direct public path to internal services.
- Restrict tunnel credentials.
- Keep origin services bound to the intended internal interfaces.
- Configure forwarded headers only from trusted proxies.
- Do not trust arbitrary client-supplied `X-Forwarded-For` or related headers.
- Verify WebSocket support and timeout behavior.
- Ensure origin authentication and access-control assumptions are explicit.
- Configure the origin and HTTPS mode correctly.
- Trust forwarded headers only from known proxies.

Cloudflare Tunnel does not replace application authorization or compiler sandboxing. A proxy or tunnel MUST NOT be treated as a substitute for application security.

### 14.4 Secrets management

Potential secrets include database credentials, session-signing keys, password-reset secrets, OAuth client secrets, Git provider tokens, encryption keys, internal service credentials, and cloud storage credentials. The deployment documentation MUST identify where each secret is configured and which components can access it.

Secrets MUST NOT be:

- Committed to the repository.
- Embedded in frontend source or public build variables.
- Included in Docker images.
- Printed in logs.
- Passed to compiler processes unnecessarily.
- Exposed through health endpoints.
- Included in error responses.
- Stored in Git remotes as plaintext credentials.

Document how critical secrets can be rotated. Rotation procedures SHOULD account for active sessions, service restarts, background jobs, and credential revocation.

Provide an `.env.example` containing placeholder values only. Never commit `.env` files containing real credentials. Restrict file permissions on deployment secrets. The application SHOULD fail clearly when required production secrets are missing or insecurely configured.

Frontend environment variables must be treated as public if the build system embeds them in browser assets.

---

## 15. Denial-of-Service Protection

Implement layered limits at the proxy, API, queue, and worker levels.

Required controls include:

- Request-size limits.
- Connection limits.
- Authentication rate limits.
- Per-user and per-workspace build quotas.
- Bounded build queues.
- Per-build CPU, memory, runtime, and output limits.
- Limits on simultaneous Git and package operations.
- WebSocket connection and message limits.
- Artifact download limits where appropriate.
- Disk-usage monitoring and cleanup.
- Queue backpressure and clear overload responses.

Do not allow unbounded work to accumulate in memory or in a database table without operational limits.

Quota enforcement must be atomic enough to prevent concurrent requests from bypassing limits.

---

## 16. Dependency and Supply-Chain Security

- Use a committed Rust lockfile for deployable applications.
- Pin JavaScript dependencies through the package manager's lockfile.
- Review dependency updates and security advisories.
- Scan container images and dependencies in CI where practical.
- Minimize production dependencies.
- Use trusted package registries.
- Document supported upgrade procedures.
- Track the source and version of compiler images and TeX Live packages.
- Do not automatically execute unreviewed installation scripts in trusted services.
- Review significant frontend dependency changes and avoid importing untrusted executable scripts at runtime.

Security scanning is a detection mechanism, not proof that a dependency is safe.

Avoid unmaintained dependencies for security-critical authentication, cryptography, collaboration, or sandboxing without a documented justification.

### 16.1 Build provenance

Production artifacts SHOULD be traceable to a source revision and build configuration.

CI/CD MUST NOT expose production credentials to untrusted pull requests or untrusted build steps.

### 16.2 Vulnerability response

The project SHOULD define a process for:

1. Identifying a vulnerable dependency or image.
2. Assessing exposure.
3. Updating or mitigating the issue.
4. Testing the change.
5. Deploying the fix.
6. Recording the resolution.

---

## 17. Logging and Audit

Record security-relevant events such as:

- Login success and failure.
- Session revocation.
- Membership and role changes.
- Project access denials.
- Project deletion requests.
- Git remote changes.
- Git push and destructive operations.
- Package installation and environment activation.
- Build cancellation or resource-limit termination.
- Repeated quota violations.
- Administrative configuration changes.
- Permission-denied operations.
- Repeated rate-limit violations.

Use request IDs and operation IDs to correlate events. Logs SHOULD be structured and access-controlled.

Never log passwords, session tokens, private keys, access tokens, OAuth tokens, Git credentials, or full authorization headers. Do not log private source content by default.

Avoid including raw user-controlled strings without safe encoding.

Audit logs should be protected against modification by ordinary application users. Define retention and access policies rather than keeping all events indefinitely.

### 17.1 Alerting

The deployment SHOULD monitor for:

- Repeated failed logins.
- Unusual build volume.
- Frequent compiler timeouts.
- Unexpected network activity from build environments.
- Repeated authorization failures.
- Abnormal storage growth.
- Repeated worker crashes.
- Database resource exhaustion.

Alert thresholds SHOULD be adjusted to actual usage rather than assumed universal values.

---

## 18. Security Testing Strategy

Security tests MUST be part of the development process, not an optional pre-release activity.

### 18.1 Authentication and authorization

- Test expired, revoked, and invalid sessions.
- Test account suspension.
- Test cross-workspace access.
- Test cross-project isolation.
- Test role restrictions.
- Test unauthorized artifact downloads.
- Test WebSocket access after membership revocation.
- Test privilege escalation and IDOR scenarios.
- Test revoked member losing access to API and collaboration operations.

### 18.2 Input and filesystem

- Test path traversal rejection.
- Test symlink containment.
- Test unsafe archive rejection.
- Test upload size limits.
- Test invalid identifiers and malformed requests.
- Test concurrent rename and deletion behavior.
- Test decompression bombs and excessive file counts.

### 18.3 Compiler sandbox

- Test compilation timeouts.
- Test excessive memory and output consumption.
- Test large process counts.
- Test attempts to access files outside the build workspace.
- Test attempts to reach internal services.
- Test cancellation of child processes.
- Test that the sandbox has no Docker socket or application secrets.
- Verify filesystem mounts and network policy from inside the actual deployed container.
- Test artifact validation and cross-project isolation.

### 18.4 Git and package manager

- Test malicious remote URLs and internal-network destinations.
- Test credential redaction.
- Test repository path traversal and symlink handling.
- Test conflicting concurrent Git operations.
- Test malicious package names and malformed manifests.
- Test failure and rollback during environment installation.
- Test Git hook restrictions and package authorization.

### 18.5 Web security

- Test CSRF protections.
- Test XSS-safe rendering.
- Test CORS restrictions.
- Test security headers.
- Test rate limits.
- Test WebSocket authentication and authorization.
- Test safe handling of expired sessions.

### 18.6 Deployment

- Verify exposed ports.
- Verify container privileges and mounts.
- Verify non-root execution.
- Verify secrets are absent from frontend bundles and container images.
- Verify backup access controls.
- Verify that internal services cannot be accessed through unintended proxy routes.

### 18.7 Testing boundaries

Unit tests are necessary but not sufficient for isolation controls.

Sandbox, container, network, and permission tests MUST run in an environment representative of the deployment. A unit test that merely checks a configuration value does not prove that the operating system enforces the intended restriction.

Use controlled test cases in an isolated environment. Do not run hostile security tests against production infrastructure.

---

## 19. Security Release Gates

A production release must not proceed while any of the following is true:

- Users can access projects without server-side authorization.
- The compiler executes outside the required isolation boundary.
- Untrusted builds can access application credentials or the Docker socket.
- Resource-intensive jobs have no enforceable limits.
- Git remote handling allows unrestricted dangerous network access.
- Credentials are stored or logged in plaintext.
- Artifact downloads bypass project authorization.
- Project import can escape its storage boundary.
- Database and internal infrastructure ports are unintentionally public.
- Critical security tests are failing.
- Backups exist but have never been restored and verified.

Document accepted residual risks and their mitigations before release.

### Gate checklist

**Gate A — Authentication and authorization**

- [ ] Authentication and session lifecycle are implemented.
- [ ] Protected endpoints enforce authorization.
- [ ] Cross-project access tests pass.
- [ ] Session revocation works.
- [ ] Collaboration connections enforce authorization.

**Gate B — Project and filesystem isolation**

- [ ] Path traversal tests pass.
- [ ] Archive extraction limits are enforced.
- [ ] Private project files are not publicly exposed.
- [ ] File operations respect project permissions.

**Gate C — Compiler security**

- [ ] Compiler execution is separated from the API.
- [ ] Resource limits are enforced.
- [ ] Network access is restricted.
- [ ] Compiler processes do not receive application secrets.
- [ ] Cancellation and cleanup tests pass.
- [ ] Artifact access is authorized.
- [ ] Sandbox limitations are documented.

**Gate D — Git and packages**

- [ ] Git remote policy is enforced.
- [ ] Internal network access is restricted.
- [ ] Credentials are protected and redacted.
- [ ] Untrusted hooks and filters cannot execute unrestricted commands.
- [ ] Package operations are authorized and resource-limited.

**Gate E — Deployment and recovery**

- [ ] Secrets are not committed or embedded in frontend assets.
- [ ] Internal services are not publicly exposed.
- [ ] Backups are protected.
- [ ] Restore has been tested.
- [ ] Logging avoids sensitive information.
- [ ] Security headers and proxy behavior are verified.
- [ ] Critical dependency vulnerabilities have been addressed.

---

## 20. Incident Response

Document procedures for:

- Compromised user accounts.
- Leaked Git credentials.
- Unauthorized project access.
- Compiler sandbox escape or suspicious process behavior.
- Malicious package activity.
- Data corruption.
- Suspected database compromise.
- Host compromise.
- Unexpected resource exhaustion.

At minimum, incident procedures must identify how to:

1. Contain the affected service or workload.
2. Revoke relevant sessions and credentials.
3. Preserve necessary diagnostic evidence.
4. Determine the affected projects and users.
5. Restore from verified backups when needed.
6. Patch and validate the root cause.
7. Communicate the incident according to applicable policy.

Do not automatically delete logs or snapshots that may be needed to investigate an incident.

If a compiler sandbox escape is suspected, treat the worker host and any resources accessible to the worker as potentially compromised until investigated.

If credentials are suspected to have leaked, rotate them and review relevant access logs.

Do not rely solely on restarting a compromised container as proof that the incident is resolved.

---

## 21. Implementation Order

### Phase 1 — Security foundation

- Authentication and session protection.
- Centralized authorization.
- Request validation.
- Safe database access.
- Security headers and reverse-proxy configuration.
- Secret handling.

### Phase 2 — Untrusted file handling

- Safe project storage.
- Archive extraction limits.
- Path traversal protections.
- Authorized file access.

### Phase 3 — Compiler isolation

- Dedicated worker.
- Per-build sandbox.
- Resource and network restrictions.
- Process-tree cancellation.
- Artifact validation.

### Phase 4 — Collaboration and Git

- WebSocket authorization.
- Access revocation.
- Git remote restrictions.
- Credential isolation.
- Repository operation locking.

### Phase 5 — Package manager and production hardening

- Immutable environments.
- Controlled package sources.
- Quotas and rate limits.
- Audit and operational monitoring.
- Backup restoration tests.
- Security release-gate verification.

The ordering does not permit postponing critical security controls until after public launch. Any feature that introduces its associated risk must ship with the relevant protections.

---

## 22. AI Agent Security Rules

The AI coding agent MUST:

1. Read this document before implementing security-sensitive features.
2. Never remove a security control merely to make a test pass.
3. Never store secrets in source code, frontend variables, or committed configuration.
4. Never run untrusted LaTeX inside the main API process.
5. Never give a compiler unrestricted access to host files, credentials, or internal services.
6. Never construct shell commands by concatenating user-controlled input.
7. Never trust frontend permission checks.
8. Never treat resource identifiers as proof of authorization.
9. Never expose private project files through public static paths.
10. Never silently bypass path validation, remote validation, or artifact validation.
11. Add negative tests for authorization and isolation.
12. Clearly report security assumptions and unverified controls.
13. Update `docs/SECURITY.md` when a security-relevant design changes.
14. Record significant architectural trade-offs in the appropriate ADR.
15. Escalate unresolved critical risks instead of claiming the feature is secure.

The agent MUST distinguish between a control being configured, a control being tested, and a control being proven effective against the relevant threat.

---

## 23. Definition of Done

Security implementation is complete only when:

- [ ] The threat model has been reviewed against the implemented architecture.
- [ ] Authentication and authorization tests pass.
- [ ] Multi-tenant isolation has been verified.
- [ ] Compiler workers have enforceable isolation and resource limits.
- [ ] Build jobs cannot access application secrets or the Docker socket.
- [ ] Git remote and credential handling has been tested.
- [ ] Package operations cannot corrupt unrelated environments.
- [ ] Upload and archive extraction protections have been tested.
- [ ] Collaboration access can be revoked safely.
- [ ] Database and internal services are not unintentionally public.
- [ ] Security-relevant operations are auditable.
- [ ] Backups and restoration have been verified.
- [ ] Known critical vulnerabilities are resolved or release is blocked.
- [ ] Residual risks and operational procedures are documented.
- [ ] Its trust boundary is documented.
- [ ] Its authorization rules are explicit.
- [ ] Inputs are validated on the server.
- [ ] Resource and execution limits are applied where needed.
- [ ] Failure behavior is defined.
- [ ] Relevant negative tests pass.
- [ ] Logs do not disclose secrets.
- [ ] Deployment configuration supports the intended protection.
- [ ] Documentation reflects the actual implementation.
- [ ] Remaining risks and assumptions are recorded.

**Final principle:** ThoTeX must assume that users can intentionally submit malicious projects. The platform's security must come from enforced isolation, least privilege, correct authorization, and tested recovery — not from assuming users will behave safely.

**Final instruction to the implementation agent:** Never weaken an isolation, authorization, or resource-limit control merely to make a test pass. If a required security boundary cannot be implemented with the current architecture, document the limitation, block the affected feature from production, and propose a safer design.

## Compiler sandbox on the dev VM (2026-10-20)

TeX Live 2026 ignores `openin_any` for reading, so TeX settings cannot keep documents away from host files. The worker therefore runs xelatex, bibtex and (when its probe passes) biber inside bubblewrap: only `/usr`, `/bin`, `/lib*`, font/TeX config, the TeX Live tree (read-only), a private `/tmp` and the job directory (read-write) are visible, and every namespace is unshared (no network). `/proc` is not mounted. bwrap is looked up at `THOTEX_BWRAP`, `/home/hatch/bin/bwrap`, `/usr/bin/bwrap`; at startup the worker probes it as the unprivileged compiler user and falls back to no sandbox (recorded) if the probe fails. Each build log starts with `[thotex-worker] sandbox: …`. `THOTEX_SANDBOX=off` disables it.
