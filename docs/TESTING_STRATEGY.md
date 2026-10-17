# ThoTeX — Testing Strategy & Quality Assurance

**File:** `docs/TESTING_STRATEGY.md`  
**Status:** Proposed — pending implementation validation  
**Applies to:** SvelteKit, Rust, PostgreSQL, collaboration service, compiler workers, package workers, and Docker Compose.

**Related documents:** `MASTER_SPECIFICATION.md`, `AGENTS.md`, `docs/IMPLEMENTATION_PLAN.md`, `docs/API.md`, `docs/DATABASE.md`, `docs/SECURITY.md`, `docs/COMPILER_ARCHITECTURE.md`, `docs/FRONTEND_ARCHITECTURE.md`, `docs/PACKAGE_MANAGER.md`, `docs/DEPLOYMENT.md`.

---

## 1. Purpose

This document defines how ThoTeX must be tested throughout implementation and before release.

ThoTeX is not merely a text editor. It combines collaborative editing, project storage, a LaTeX compiler, PDF previews, Git operations, package environments, authentication, and multi-user permissions.

A feature is not complete merely because its UI renders or its endpoint returns a successful response. It must behave correctly under normal use, invalid input, concurrency, failure, and unauthorized access.

The testing strategy must establish evidence that:

- Users can edit and save project files.
- Concurrent edits converge correctly.
- Unauthorized users cannot access other users' data.
- XeLaTeX compilation produces valid artifacts.
- Build jobs survive recoverable service failures.
- Git operations preserve repository integrity.
- Package operations do not corrupt active environments.
- Project files and artifacts remain isolated.
- Deployment and restoration procedures work as documented.

## 2. Testing principles

1. Test observable behavior, not implementation assumptions.
2. Write tests alongside each feature.
3. Keep unit tests fast and deterministic.
4. Use real PostgreSQL for database integration tests.
5. Test collaboration using multiple independent clients.
6. Use real XeLaTeX for compiler integration tests.
7. Never use production credentials or production user data in tests.
8. Treat security tests as release requirements.
9. Test failure paths, not only successful paths.
10. Avoid flaky tests based on arbitrary sleeps or external network availability.
11. Ensure tests clean up temporary resources.
12. Record unverified requirements explicitly instead of marking them complete.

## 3. Testing pyramid

```mermaid
flowchart TB
    E2E[End-to-End Tests]
    INT[Integration Tests]
    COMP[Component and Contract Tests]
    UNIT[Unit Tests]
    E2E --> INT
    INT --> COMP
    COMP --> UNIT
```

Use many fast unit tests, a substantial set of integration tests, and a smaller number of representative end-to-end tests.

Security-critical workflows may need coverage at multiple levels.

### 3.1 Unit tests

Test isolated logic:

- Domain rules.
- Permission decisions.
- Project path validation.
- API request validation.
- Build state transitions.
- Git operation policies.
- Package version constraints.
- Retry and timeout decisions.
- Frontend state transformations.

### 3.2 Integration tests

Test boundaries between real components:

- Rust API and PostgreSQL.
- API authorization and project storage.
- Job queue and workers.
- Collaboration persistence and reconnect.
- Compiler worker and TeX Live.
- Package worker and environment publication.
- Git service and temporary repositories.
- Reverse proxy and WebSocket service.

### 3.3 End-to-end tests

Test user-visible workflows through the application:

- Register or authenticate.
- Create a workspace and project.
- Edit a `.tex` file.
- Invite another user or add a collaborator.
- Compile with XeLaTeX.
- View and download the resulting PDF.
- Make a Git commit.
- Install a package through the graphical interface.
- Reopen the project and verify persistence.

### 3.4 Manual exploratory testing

Manual testing complements automation for:

- Editor ergonomics.
- PDF navigation.
- Responsive layout.
- Accessibility.
- Long collaboration sessions.
- Browser-specific behavior.
- Recovery from real network interruptions.

Manual testing must not replace automated checks for deterministic security rules.

---

## 4. Testing environments

Use separate configurations for different purposes.

| Environment | Purpose | Data |
|---|---|---|
| Local development | Fast feedback | Disposable |
| Unit-test environment | Isolated logic tests | In-memory or temporary |
| Integration environment | Real service boundaries | Synthetic |
| CI environment | Repeatable automated checks | Ephemeral |
| Staging | Production-like acceptance | Synthetic test accounts |
| Production | Real users | Never used for destructive tests |

### 4.1 Environment isolation

Tests must not accidentally connect to production.

Require explicit test configuration and use recognizable test database names or isolated database instances.

Destructive test helpers must refuse to run against a non-test environment.

### 4.2 Reproducibility

Document:

- Required tool versions.
- Test commands.
- Required environment variables.
- Container prerequisites.
- Compiler prerequisites.
- How to reset test state.
- How to diagnose failed tests.

Pin versions for test dependencies that materially affect behavior.

---

## 5. Tooling

Use the simplest toolchain that fits the selected implementation.

### 5.1 Rust

Expected baseline:

- `cargo test` for unit and integration tests.
- `cargo fmt --check` for formatting.
- `cargo clippy` for linting.
- SQLx-supported test database setup for database integration.
- A suitable HTTP test client for API tests.
- Temporary directories and repositories for filesystem and Git tests.

Commands should be adapted to the actual workspace layout.

Example:

```bash
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

If a workspace member does not support every feature combination, define and document the appropriate CI matrix instead of weakening checks globally.

### 5.2 SvelteKit and TypeScript

Expected baseline:

- TypeScript checking.
- ESLint or the project's chosen linter.
- Component tests.
- Browser tests using Playwright or an equivalent tool.
- Accessibility checks.
- API client tests.

Example:

```bash
npm ci
npm run check
npm run lint
npm run test
npm run build
```

The actual scripts must be defined in the repository's package configuration.

### 5.3 Collaboration

Use multiple real client instances connected to the chosen collaboration provider.

A single-client test cannot demonstrate concurrent editing correctness.

### 5.4 Compiler

Use the actual pinned TeX Live/XeLaTeX environment for compiler integration tests.

Mocked compiler responses are useful for API unit tests, but they cannot prove that actual LaTeX documents compile correctly.

### 5.5 Git

Use temporary local Git repositories for deterministic tests.

Do not make ordinary CI tests depend on public Git hosting services or real user credentials.

### 5.6 Package manager

Use controlled package fixtures, an approved test repository or mirror, and disposable package environments.

Tests must not modify the host's global TeX Live installation.

---

## 6. Test naming and organization

Use descriptive names that express the behavior under test.

Examples:

- `project_owner_can_read_project`
- `non_member_cannot_download_artifact`
- `expired_session_is_rejected`
- `concurrent_document_edits_converge`
- `cancelled_build_terminates_child_processes`
- `package_install_does_not_modify_active_environment`
- `git_remote_rejects_disallowed_destination`

Suggested layout:

```text
crates/
  domain/
    src/
    tests/
  api/
    src/
    tests/
  compiler/
    src/
    tests/
apps/
  web/
    src/
    tests/
    e2e/
workers/
  compiler-worker/
  package-worker/
tests/
  integration/
  e2e/
  fixtures/
  security/
  deployment/
```

Adapt the structure to the actual repository. Avoid duplicating tests merely to satisfy a prescribed directory layout.

---

## 7. Domain and business-logic tests

Test domain rules independently from HTTP, database drivers, and UI components.

### 7.1 Build state machine

Verify allowed and forbidden transitions.

Proposed states:

- `QUEUED`
- `PREPARING`
- `RUNNING`
- `SUCCEEDED`
- `FAILED`
- `CANCEL_REQUESTED`
- `CANCELLED`
- `TIMED_OUT`

Examples:

- A queued build can enter preparation.
- A successful build cannot return to `RUNNING`.
- A timed-out build cannot later become successful because of a delayed worker message.
- A cancellation request is handled consistently with the actual process state.
- Duplicate completion events do not corrupt terminal state.

### 7.2 Authorization rules

Test the permission matrix independently.

Examples:

- Owners can perform permitted owner actions.
- Editors can modify source files but cannot manage workspace ownership.
- Viewers cannot write source files.
- Non-members cannot access private projects.
- Removed members lose access to subsequent requests.
- Public sharing, if implemented, follows its own explicit policy.

The implementation must follow the actual role definitions in the master specification.

### 7.3 Path validation

Test:

- Empty paths.
- Absolute paths.
- Parent-directory traversal.
- Repeated separators.
- Unicode filenames.
- Valid nested paths.
- Reserved names.
- Symlink escape attempts.
- Unexpected file extensions where restrictions apply.

Path validation must be applied at the filesystem boundary, not just in the UI.

### 7.4 Idempotency and concurrency

Test that:

- Repeated idempotent requests do not duplicate operations.
- Conflicting file updates are detected or resolved according to the defined contract.
- Duplicate worker events are handled safely.
- Concurrent package installation requests do not publish conflicting environments.
- Git operations that modify the same working state are serialized or rejected safely.

---

## 8. API and database integration tests

Use a real PostgreSQL instance for integration tests involving transactions, constraints, indexes, and locking.

### 8.1 Authentication

Test:

- Valid login.
- Invalid password.
- Expired session.
- Revoked session.
- Logout.
- Session rotation where applicable.
- Rate-limited repeated login failures.
- Unauthenticated access to protected routes.

### 8.2 Project and workspace APIs

Test:

- Workspace creation.
- Membership changes.
- Project creation and deletion.
- Project file creation, reading, update, rename, and deletion.
- Invalid file paths.
- File version conflicts.
- Unauthorized project access.
- Pagination and filtering.
- Database constraint failures.

### 8.3 Transactions

Verify that multi-step operations preserve consistency.

For example, if project creation requires inserting project metadata and creating a repository, a partial failure must produce a recoverable state rather than silently leaving an inaccessible project.

External side effects cannot generally be rolled back by a database transaction. Test the chosen compensation, retry, or reconciliation behavior.

### 8.4 Migration tests

For every schema change:

- Apply migrations to an empty database.
- Apply migrations to a database created by the previous supported version.
- Verify expected schema and constraints.
- Test relevant backfills.
- Confirm application compatibility.
- Document destructive or irreversible changes.

---

## 9. Real-time collaboration tests

Collaboration is a core ThoTeX feature and requires dedicated testing.

### 9.1 Two-client editing

Minimum scenario:

1. User A opens a project document.
2. User B opens the same document in another independent client.
3. User A inserts text.
4. User B inserts text at a nearby position.
5. Both clients receive updates.
6. Both documents converge to the same content.
7. The final document survives reconnect and reload.

Do not assert one particular ordering of concurrent inserts unless the collaboration protocol guarantees it.

### 9.2 Concurrent editing

Test:

- Simultaneous insertions.
- Simultaneous deletions.
- Editing at the same cursor position.
- Editing separate regions.
- Rapid sequential updates.
- Unicode and multi-byte characters.
- Large documents.
- Client disconnect during an update.
- Reconnection after missed updates.
- Duplicate message delivery.
- Repeated open and close cycles.

### 9.3 Persistence

Verify that:

- Updates persist according to the selected persistence contract.
- A service restart does not silently discard acknowledged changes.
- A reconnecting client obtains a consistent document state.
- Checkpoints and snapshots remain compatible with the selected protocol.
- A stale client cannot overwrite newer document state through an unsafe whole-file replacement.

### 9.4 Presence and cursors

Test that:

- User presence updates correctly.
- Cursor and selection positions remain valid or are transformed as required.
- Disconnected users eventually disappear.
- Presence data is not treated as authoritative source content.
- A client cannot impersonate another user by choosing an arbitrary identity field.

### 9.5 Collaboration authorization

Test:

- Non-members cannot join a private project.
- Expired sessions are rejected.
- Removed users cannot establish new authorized connections.
- Reauthorization behavior for existing connections is explicit.
- A document identifier cannot be used to access another project.
- Unauthorized users cannot publish updates or subscribe to private document streams.

### 9.6 Provider-specific tests

The exact test harness depends on the Phase 0 decision between Hocuspocus/Yjs and Rust `yrs`, or another validated provider.

Do not assume the providers have identical persistence semantics, message protocols, or authentication hooks.

---

## 10. Compiler integration tests

Use the actual compiler image with a known TeX Live version.

### 10.1 Successful compilation

Maintain a small fixture set:

- Minimal `article` document.
- Unicode text requiring XeLaTeX.
- Non-ASCII filenames where supported.
- Local image inclusion.
- Local bibliography.
- Multi-file project.
- Cross-reference requiring multiple passes.
- Document with a known warning.
- Document with a known compilation error.

Verify:

- Correct engine selection.
- Expected output files.
- Valid PDF signature and readable PDF.
- Correct build status.
- Logs and diagnostics are associated with the correct build.
- Artifacts belong to the correct project and source snapshot.

### 10.2 Error handling

Test:

- Invalid LaTeX syntax.
- Missing input file.
- Missing package.
- Missing font.
- Undefined references.
- Malformed bibliography.
- Compiler process crash.
- Worker termination.
- Timeout.
- Disk quota exhaustion.
- Artifact publication failure.

A compilation error should normally produce a useful failed-build result rather than crash the API.

### 10.3 Cancellation

Verify that cancellation:

- Is authorized.
- Changes job state consistently.
- Stops the compiler process and its child processes.
- Prevents stale completion events from overriding cancellation.
- Cleans up temporary resources.
- Preserves useful diagnostic information.

### 10.4 Snapshot consistency

Create a build while the document is being edited.

Verify that the compiler uses one coherent immutable source snapshot rather than a mixture of file versions.

The build record must identify the source revision or snapshot hash and environment revision.

### 10.5 Compiler security tests

Use isolated fixtures to test:

- Parent-directory traversal.
- Symlink escape.
- Attempts to read unrelated files.
- Attempts to write outside the build workspace.
- Network access restrictions.
- Resource exhaustion.
- Process spawning.
- Malformed archives used as source inputs.
- Sensitive information appearing in logs or artifacts.

These tests must run in disposable, appropriately isolated environments.

Do not use destructive security fixtures against a developer workstation or production host.

---

## 11. PDF preview and SyncTeX tests

### 11.1 PDF preview

Test:

- Successful PDF load.
- Multi-page navigation.
- Zoom controls.
- Reload after a new build.
- Failed PDF load.
- Missing artifact.
- Unauthorized artifact download.
- Large PDF handling.
- Stale artifact handling.

### 11.2 Source-to-PDF navigation

Verify that selecting a supported source location navigates to the corresponding PDF position when SyncTeX data is available.

### 11.3 PDF-to-source navigation

Verify that clicking a PDF location navigates to the corresponding source position where supported.

### 11.4 Version consistency

A preview must identify which build produced it.

When the source changes after compilation, the UI should communicate that the PDF is older than the current source instead of implying the two are synchronized.

SyncTeX navigation must not silently use mapping data from a different source snapshot.

---

## 12. Git integration tests

Use temporary repositories with controlled commits and branches.

### 12.1 Core operations

Test:

- Repository initialization.
- Status.
- Diff.
- Stage and unstage.
- Commit.
- Branch listing.
- Branch creation.
- Checkout.
- Merge behavior if supported.
- Fetch.
- Pull.
- Push against a local test remote.
- Repository recovery after failed operations.

### 12.2 Git security

Test:

- Invalid remote URL.
- Unsupported protocol.
- Credentials accidentally included in logs.
- Unauthorized remote modification.
- Dangerous path input.
- Concurrent Git operations.
- Large repository limits.
- Malicious repository metadata.
- Process timeout and cancellation.
- Attempts to access another project's repository.

### 12.3 Conflict handling

Create branches with deliberate conflicts.

Verify that:

- Conflicts are reported accurately.
- The UI does not falsely report a successful merge.
- Conflict markers are preserved when appropriate.
- Aborting a merge restores the expected state.
- The application does not silently discard uncommitted changes.

### 12.4 Real hosting services

Tests against GitHub, GitLab, or other hosting providers should be optional integration tests with dedicated test credentials.

Core CI must remain deterministic without external accounts or internet access.

---

## 13. Package-manager tests

Package installation changes the compilation environment and must be treated as a high-impact operation.

### 13.1 Catalog

Test:

- Search by package name.
- Partial and case-insensitive search where supported.
- Package detail retrieval.
- Unknown package handling.
- Stale catalog behavior.
- Invalid repository responses.
- Catalog cache invalidation.

### 13.2 Installation

Verify:

1. The requested package is validated.
2. The operation is authorized.
3. A new environment revision is prepared.
4. Installation completes in an isolated environment.
5. The environment is validated.
6. The new revision is published atomically.
7. The project uses the intended revision.
8. Existing builds retain their original environment identity.

### 13.3 Failure handling

Test:

- Download failure.
- Package repository unavailable.
- Invalid metadata.
- Dependency resolution failure.
- Disk exhaustion.
- Worker crash.
- Installation timeout.
- Environment validation failure.
- Publication failure.

A failed operation must not leave a partially published active environment.

### 13.4 Reproducibility

Compile the same fixture using the same source snapshot and environment revision more than once.

Record relevant differences and define the reproducibility contract. Do not promise byte-identical PDFs unless the full build environment and metadata behavior support that guarantee.

### 13.5 Isolation

Verify that one project's package operation cannot mutate another project's immutable environment.

---

## 14. Frontend component tests

Test frontend behavior independently from the complete backend where practical.

Important components include:

- Authentication forms.
- Workspace navigation.
- Project file explorer.
- Editor toolbar.
- Editor document state.
- Collaboration status indicator.
- Build status indicator.
- Compiler log panel.
- PDF viewer.
- Git panel.
- Package manager.
- Dialogs and notifications.

### 14.1 User interaction

Verify:

- Buttons perform the documented action.
- Disabled actions cannot be triggered through normal interaction.
- Loading states are visible.
- Errors are understandable.
- Unsaved changes are not silently discarded.
- Destructive operations require appropriate confirmation.
- Network failures are handled.
- Keyboard navigation remains functional.

### 14.2 Accessibility

Check:

- Accessible labels.
- Keyboard focus management.
- Focus visibility.
- Dialog focus trapping and restoration.
- Appropriate color contrast.
- Screen-reader status announcements.
- Meaningful error messages.
- Reduced-motion behavior where applicable.

### 14.3 Editor-specific testing

Verify:

- Text entry.
- Undo and redo.
- Find and replace.
- Keyboard shortcuts.
- Multiple open files.
- Dirty-state handling.
- Cursor and selection restoration where appropriate.
- Collaboration updates do not reset the cursor unexpectedly.
- Large files do not freeze the whole interface.

---

## 15. End-to-end acceptance tests

Maintain a small set of high-value browser workflows.

### E2E-01: New project

1. Authenticate.
2. Create a workspace.
3. Create a project.
4. Open the editor.
5. Create `main.tex`.
6. Reload the project.
7. Confirm the file persists.

### E2E-02: Collaborative editing

1. Open the same project in two independent browser contexts.
2. Authenticate as two authorized users.
3. Edit the same document concurrently.
4. Confirm convergence.
5. Reload both clients.
6. Confirm persisted content.

### E2E-03: Compile and preview

1. Create a valid XeLaTeX document.
2. Request compilation.
3. Wait for the terminal job state.
4. Open the resulting PDF.
5. Confirm the artifact matches the build.
6. Introduce a syntax error.
7. Compile again.
8. Confirm diagnostics are visible and the application remains responsive.

### E2E-04: Git workflow

1. Initialize a repository.
2. Edit a file.
3. Inspect the diff.
4. Stage the change.
5. Commit it.
6. Verify the commit appears in history.

### E2E-05: Package installation

1. Open the package manager.
2. Search for a known test package.
3. Inspect its details.
4. Install it into a project environment.
5. Confirm the new environment revision is active.
6. Compile a fixture that uses the package.

### E2E-06: Authorization

1. Create two unrelated users.
2. Create a private project for user A.
3. Attempt to access the project as user B.
4. Verify API, WebSocket, source-file, Git, and artifact access are denied.
5. Confirm no sensitive project data is leaked in error responses.

### E2E-07: Service restart

1. Save a project.
2. Restart a non-database application service.
3. Reconnect.
4. Verify project content and collaboration recovery.
5. Restart a worker during a disposable test job.
6. Verify job recovery or a clearly reported failure.

---

## 16. Performance and load testing

Performance tests should establish measured baselines rather than arbitrary claims.

### 16.1 Workloads

Test:

- Multiple users editing independent documents.
- Multiple users editing one shared document.
- Repeated reconnects.
- Several simultaneous compilations.
- A mix of small and large projects.
- Package catalog search.
- Git operations on increasingly large repositories.
- Artifact downloads.
- Large PDF rendering.

### 16.2 Metrics

Measure:

- API latency.
- Collaboration update latency.
- Document convergence time.
- Database query latency.
- Queue wait time.
- Compilation duration.
- Worker resource usage.
- Artifact download time.
- Browser memory usage.

### 16.3 Load-test safety

Use synthetic accounts and disposable projects.

Do not run high-volume tests against production without an approved test plan, explicit limits, and monitoring.

---

## 17. Reliability and recovery tests

Verify behavior under controlled failure injection.

Examples:

- PostgreSQL temporarily unavailable.
- Collaboration service restart.
- Compiler worker crash.
- Package worker crash.
- Proxy restart.
- Network interruption during editing.
- Disk space nearing a configured threshold.
- Artifact storage temporarily unavailable.
- Duplicate job delivery.
- Stale worker lease.

For each test, define:

1. Initial conditions.
2. Failure introduced.
3. Expected user-visible behavior.
4. Expected durable state.
5. Recovery mechanism.
6. Evidence required to pass.

Avoid claiming recovery if data integrity has not been verified.

---

## 18. Security testing

Security testing must follow `docs/SECURITY.md`.

Minimum areas:

- Authentication and session handling.
- Project and workspace authorization.
- WebSocket authorization.
- Cross-user artifact access.
- Path traversal.
- Archive extraction.
- XSS and unsafe rendering.
- CSRF where applicable.
- CORS configuration.
- Git remote validation and SSRF protection.
- Compiler sandbox escapes.
- Package supply-chain risks.
- Rate limits and resource exhaustion.
- Secret leakage.
- Dependency and container image vulnerabilities.

Use automated dependency and image scanners as supporting evidence, not as a guarantee of security.

Run specialized security tests in disposable environments with appropriate permissions.

---

## 19. CI pipeline and release gates

A proposed pipeline:

```mermaid id="c1f8qm"
flowchart TD
    CHANGE[Code Change]
    STATIC[Formatting, Linting, Type Checking]
    UNIT[Unit Tests]
    INTEGRATION[Integration Tests]
    BUILD[Production Builds]
    E2E[Selected E2E Tests]
    SECURITY[Security Checks]
    RELEASE[Release Candidate]
    ACCEPT[Staging Acceptance]
    DEPLOY[Production Deployment]

    CHANGE --> STATIC
    STATIC --> UNIT
    UNIT --> INTEGRATION
    INTEGRATION --> BUILD
    BUILD --> E2E
    E2E --> SECURITY
    SECURITY --> RELEASE
    RELEASE --> ACCEPT
    ACCEPT --> DEPLOY
```

The pipeline may parallelize independent checks, but the release must not proceed when a required check fails.

### 19.1 Required checks

At minimum:

- Rust formatting.
- Rust linting.
- Rust unit tests.
- Frontend type checking.
- Frontend linting.
- Frontend tests.
- Production builds.
- Database integration tests.
- Collaboration integration tests.
- Compiler integration tests.
- Security-critical authorization tests.
- Migration validation.

### 19.2 Conditional checks

Run specialized suites when relevant code changes, and run the complete required suite before release.

Examples:

- Compiler sandbox tests for compiler/runtime changes.
- Git safety tests for Git-service changes.
- Package environment tests for package-manager changes.
- Deployment restoration tests before infrastructure releases.

Do not skip a required test merely because the related service is inconvenient to run.

### 19.3 Flaky tests

For every flaky test:

1. Identify the source of nondeterminism.
2. Reproduce the failure.
3. Fix the synchronization or environmental assumption.
4. Record any temporary quarantine.
5. Assign a clear owner and resolution condition.

Retries must not be used to conceal genuine failures.

---

## 20. Test data and fixtures

Fixtures must be small, version-controlled where appropriate, and free of sensitive data.

Recommended fixture groups:

- Minimal valid LaTeX projects.
- Unicode/XeLaTeX projects.
- Multi-file projects.
- Invalid LaTeX projects.
- Known package dependencies.
- Small valid PDFs.
- Git repositories with simple history.
- Git branches with deliberate conflicts.
- Archives containing safe and unsafe paths.
- Test users with different roles.

Avoid unnecessarily large fixtures that make every CI run slow.

---

## 21. Test reporting

A completed implementation task should report:

- What changed.
- Which tests were added.
- Which commands were run.
- Which tests passed.
- Which tests failed.
- Which tests were skipped and why.
- Known limitations.
- Remaining security concerns.

Example:

```text
Feature: XeLaTeX build workflow

Status: VERIFIED

Unit tests:
- Build state transitions: PASS
- Build request validation: PASS

Integration tests:
- Successful XeLaTeX build: PASS
- Invalid document diagnostics: PASS
- Timeout handling: PASS

Security tests:
- Project authorization: PASS
- Build workspace isolation: PASS

Not tested:
- High-concurrency stress test

Limitations:
- Stress testing is scheduled for staging.
```

Never report a test as passing unless it actually ran and passed in the relevant environment.

A compilation that succeeds locally does not prove that CI, production deployment, or sandbox isolation works.

---

## 22. Implementation order

### Phase 0 — Test infrastructure

- Define supported runtime versions.
- Configure Rust and frontend test commands.
- Set up isolated PostgreSQL for tests.
- Create a minimal XeLaTeX fixture.
- Validate browser automation.
- Decide the collaboration test harness.
- Establish CI.

### Phase 1 — Core backend

- Domain unit tests.
- Authentication tests.
- Database migration tests.
- Workspace and project authorization tests.
- File-path safety tests.

### Phase 2 — Editor and collaboration

- Component tests.
- Two-client convergence tests.
- Reconnect and persistence tests.
- WebSocket authorization tests.

### Phase 3 — Compiler

- Real XeLaTeX tests.
- Build state-machine tests.
- Timeout and cancellation tests.
- Snapshot consistency tests.
- Artifact authorization tests.

### Phase 4 — Git and package manager

- Temporary repository tests.
- Remote validation tests.
- Package environment publication tests.
- Reproducibility checks.

### Phase 5 — Production readiness

- End-to-end acceptance tests.
- Resource-limit tests.
- Service restart tests.
- Backup and restoration tests.
- Security release gates.

---

## 23. Definition of Done

A feature is considered complete only when:

- [ ] Expected behavior is documented.
- [ ] Relevant unit tests exist.
- [ ] Integration tests cover important boundaries.
- [ ] Authorization tests cover sensitive operations.
- [ ] Failure behavior is verified.
- [ ] Frontend behavior is tested where applicable.
- [ ] Tests pass in the supported environment.
- [ ] New configuration and migrations are documented.
- [ ] Known limitations are reported.
- [ ] Required security checks pass.

A release is ready only when the required end-to-end, security, deployment, and recovery checks pass.

**Final instruction to the implementation agent:** Build the testing infrastructure incrementally alongside each feature. Prioritize real multi-user collaboration, cross-tenant authorization, compiler isolation, immutable package environments, and recovery from service failures. Never replace a test with a success claim or treat an untested assumption as verified.
