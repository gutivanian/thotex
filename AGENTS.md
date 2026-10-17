# ThoTeX — AI Agent Instructions

## 1. Purpose

This document defines the mandatory working rules for any AI coding agent working on ThoTeX.

The product requirements and target architecture are defined in `MASTER_SPECIFICATION.md`.

This file governs how the agent inspects, plans, implements, tests, secures, and documents changes to the repository.

When instructions conflict, follow this precedence:

1. Explicit user instructions for the current task.
2. Security, data integrity, and privacy requirements.
3. `MASTER_SPECIFICATION.md`.
4. Verified architectural decisions documented in `docs/ARCHITECTURE.md`.
5. Existing repository conventions and implementation.
6. Agent preferences.

Do not silently resolve a conflict that materially changes product behavior or security. Explain the conflict and propose a solution.

## 2. Mandatory Initial Workflow

Before making changes:

1. Inspect the repository structure.
2. Read `MASTER_SPECIFICATION.md`.
3. Read this file and `README.md` if present.
4. Inspect relevant source files, configuration, dependencies, migrations, and tests.
5. Check the current Git status.
6. Identify the affected components and their dependencies.
7. Determine the smallest safe implementation plan.
8. Identify relevant tests and verification commands.

Do not assume that the repository is empty or that previous implementation work can be discarded.

Never overwrite, delete, or reset existing work merely to simplify implementation.

If the repository contains uncommitted user changes, preserve them.

## 3. Work in Small, Verifiable Steps

Use an incremental development workflow:

1. Inspect.
2. Plan.
3. Implement one coherent change.
4. Format and lint.
5. Run relevant tests.
6. Build the affected components.
7. Review security and regression risks.
8. Update documentation.
9. Summarize the verified result.

Prefer small changes with clear acceptance criteria over large, unrelated batches of modifications.

Do not implement every feature in a single generation pass.

Do not proceed to a dependent phase while a critical prerequisite remains unverified.

## 4. Phase Management

Follow the implementation roadmap in `MASTER_SPECIFICATION.md`.

Maintain `docs/IMPLEMENTATION_PLAN.md` as the working record of project progress.

For each phase, record:

- Objectives.
- Tasks.
- Completed work.
- Tests executed.
- Verification results.
- Known limitations.
- Blockers.
- Next recommended actions.

Use explicit status labels:

- `NOT_STARTED`
- `IN_PROGRESS`
- `BLOCKED`
- `VERIFIED`
- `DEFERRED`

Only mark a task `VERIFIED` when its acceptance criteria have been tested successfully.

A task that has merely been implemented, compiled, or reviewed is not necessarily verified.

Do not mark an entire phase complete if any required acceptance criterion remains unmet.

## 5. Technology Constraints

Use the following primary technologies unless a documented and approved architectural decision changes them:

### Frontend

- SvelteKit.
- TypeScript.
- Vite.
- CodeMirror 6.
- PDF.js.

### Backend

- Rust stable.
- Tokio.
- Axum.
- SQLx.
- PostgreSQL.

### Compilation

- TeX Live.
- XeLaTeX.
- `latexmk` where appropriate.
- Isolated compiler workers.

### Deployment

- Docker Compose.
- A reverse proxy with correct WebSocket support.
- Optional Redis when justified by the architecture.

### Collaboration

Use one explicitly selected Yjs-compatible collaboration implementation.

Evaluate the compatibility, persistence, authorization, and recovery requirements before choosing a collaboration server or Rust-native implementation.

Do not introduce a competing collaboration implementation without an explicit architectural decision.

## 6. Dependency Management

Before adding a dependency:

1. Check whether an existing dependency can solve the problem.
2. Confirm compatibility with the current language and framework versions.
3. Check maintenance status and security considerations.
4. Consider license compatibility.
5. Evaluate runtime and operational cost.
6. Explain why the dependency is necessary when the decision is significant.

Keep dependency versions and lockfiles consistent.

Do not upgrade unrelated dependencies during an ordinary feature implementation.

Do not use abandoned libraries for critical authentication, cryptography, collaboration, or compiler isolation without a documented risk assessment.

Never invent APIs for a library. Consult its installed type definitions, source code, official documentation, or tests when necessary.

## 7. Architecture and Code Quality

Keep responsibilities separated.

- Domain logic must remain independent of HTTP handlers.
- API handlers should validate requests, authorize access, invoke application logic, and produce responses.
- Database queries belong in appropriate data-access components.
- External process execution must be isolated behind controlled service interfaces.
- Frontend components should not contain unnecessary business logic.
- Shared contracts should have a clear source of truth.
- Configuration must be explicit and validated at startup.

Avoid:

- Giant source files containing unrelated functionality.
- Duplicated business rules.
- Unnecessary abstraction layers.
- Circular module dependencies.
- Global mutable state without a clear justification.
- Excessive dependencies.
- Dead code and unused configuration.
- Silent fallback behavior that hides broken configuration.
- Fake implementations presented as production-ready features.

Use clear names, meaningful error types, and small functions with well-defined responsibilities.

Prefer the simplest architecture that satisfies the actual requirements.

Do not create crates, services, or abstractions solely to make the repository look sophisticated.

## 8. Rust Guidelines

- Use Rust's type system to represent valid application states where practical.
- Avoid unnecessary `.unwrap()` and `.expect()` calls in production request and worker paths.
- Handle errors explicitly and preserve useful diagnostic context.
- Use parameterized database queries.
- Avoid blocking synchronous operations on asynchronous runtime threads.
- Apply timeouts to external operations.
- Avoid holding locks across unnecessary `.await` points.
- Use structured logging and tracing.
- Keep unsafe Rust out of ordinary application code unless strictly necessary and carefully justified.
- Validate configuration before accepting requests.
- Handle cancellation and shutdown deliberately.

Run `cargo fmt --check`, `cargo clippy`, relevant tests, and appropriate build commands when applicable.

Fix warnings introduced by your changes. Do not suppress warnings simply to make checks pass.

## 9. Svelte and TypeScript Guidelines

- Use TypeScript for application code.
- Follow the Svelte and SvelteKit conventions of the versions installed in the repository.
- Prefer reusable components with clear interfaces.
- Keep API access in a dedicated client or service layer.
- Represent loading, success, empty, error, and disabled states explicitly.
- Handle component cleanup and WebSocket lifecycle correctly.
- Avoid unsafe type assertions and indiscriminate use of `any`.
- Do not expose secrets through client-side environment variables.
- Do not trust client-side authorization checks as a security boundary.
- Preserve accessibility when adding or modifying interactive controls.

Run the project's configured formatting, lint, type-check, test, and build commands.

Do not assume commands exist; inspect the package scripts first.

## 10. Real-Time Collaboration Rules

Treat collaborative editing as a distributed consistency problem.

- Use the selected synchronization protocol correctly.
- Enforce authorization on the collaboration server.
- Handle disconnections, reconnects, and stale sessions.
- Preserve recoverable state according to the documented persistence guarantees.
- Define how collaborative state becomes ordinary project files.
- Avoid overwriting concurrent edits during file operations.
- Keep collaboration updates distinct from Git commits.
- Test concurrent edits in separate browser sessions.
- Test recovery after forced disconnection and service restart.
- Document any consistency limitations.

Do not replace a real collaboration implementation with periodic polling or local-only state while claiming real-time collaboration is complete.

## 11. Security Rules

Security requirements apply to every implementation phase.

### 11.1 Input and access control

- Validate all untrusted input.
- Enforce authentication and authorization on the server.
- Verify access to every referenced project, file, job, artifact, and repository.
- Use parameterized SQL queries.
- Apply appropriate rate and resource limits.
- Return errors without leaking secrets or unnecessary internal details.

### 11.2 Filesystem

- Confine operations to authorized project roots.
- Prevent path traversal and symlink escapes.
- Validate archive entries before extraction.
- Enforce upload, file-count, and decompression limits.
- Use safe write and replacement procedures.
- Never assume client-provided paths are safe.

### 11.3 External processes

- Never concatenate untrusted input into shell commands.
- Prefer explicit executable arguments.
- Validate options and identifiers.
- Set timeouts and output limits.
- Restrict environment variables and inherited file descriptors where applicable.
- Do not expose arbitrary command execution through Git or package-management interfaces.

### 11.4 Compiler isolation

- Never run compilation as root.
- Never mount the Docker socket into compiler containers.
- Never expose application secrets to compiler workloads.
- Restrict network access.
- Apply resource and filesystem limits.
- Isolate temporary workspaces.
- Prevent access to other users' files.
- Terminate workloads that exceed their limits.

A successful compilation test does not prove that the compiler sandbox is secure.

### 11.5 Git and networking

- Validate remote URLs and supported protocols.
- Consider SSRF, redirects, internal IP addresses, local file URLs, hooks, submodules, and credential leakage.
- Never log credentials.
- Prevent destructive Git operations from silently discarding collaborative edits.
- Restrict dangerous features unless their risks are adequately controlled.

### 11.6 Secrets and privacy

- Never commit real credentials.
- Never put server secrets in frontend bundles.
- Do not log passwords, tokens, private keys, or source documents by default.
- Use `.env.example` with placeholders only.
- Document secure secret configuration and rotation.

Never weaken a security control just to make an integration easier.

## 12. Database Rules

- Use versioned database migrations.
- Never rely on manual production schema changes.
- Preserve referential integrity.
- Use transactions for operations requiring atomic state changes.
- Add indexes based on actual query patterns.
- Handle concurrent updates deliberately.
- Avoid unbounded queries and uncontrolled result sizes.
- Define deletion and retention behavior.
- Never assume a migration is safe solely because it works on an empty database.

Consider existing production data before proposing destructive migrations.

Test migration and rollback behavior where supported. If a migration cannot safely be rolled back, document the recovery procedure.

## 13. API Rules

- Use the documented versioned API conventions.
- Validate request bodies, query parameters, and path identifiers.
- Apply authorization to every protected resource.
- Use consistent response and error structures.
- Use appropriate HTTP status codes.
- Paginate large collections.
- Avoid leaking filesystem paths, credentials, or internal implementation details.
- Use request or correlation IDs where appropriate.
- Make retryable operations idempotent when practical.
- Document meaningful contract changes.

Do not silently change an existing API contract in a way that breaks the frontend or external clients.

## 14. Testing and Verification

Testing is mandatory for meaningful changes.

Select tests based on the behavior and risk of the change.

### Required checks where applicable

**Rust**
- Formatting.
- Clippy.
- Unit tests.
- Integration tests.
- Build.

**Frontend**
- Formatting and linting.
- Type checking.
- Component tests.
- Production build.

**Integration**
- API-to-database behavior.
- Collaboration behavior.
- Compiler execution.
- PDF rendering.
- Git operations.
- Package operations.

**Security**
- Cross-user access denial.
- Path traversal rejection.
- Archive validation.
- WebSocket authorization.
- Compiler timeout enforcement.
- Artifact access restrictions.

Report commands that failed and explain why.

Never claim tests passed if they were not run or their output was inconclusive.

If a required dependency or external service is unavailable, state the exact limitation and perform the remaining useful checks.

## 15. UI and Accessibility

- Do not leave visible controls without implemented behavior.
- Do not simulate successful operations that have not occurred.
- Provide understandable feedback for asynchronous operations.
- Confirm destructive actions.
- Preserve keyboard accessibility.
- Use semantic controls and accessible labels.
- Keep focus management correct in dialogs and menus.
- Do not rely solely on color for status communication.
- Avoid unnecessary blocking dialogs.
- Keep the primary writing workflow visually focused.

Use consistent application design patterns rather than introducing unrelated visual styles across pages.

## 16. Configuration and Deployment

- Validate required environment variables at startup.
- Provide safe defaults only when those defaults are genuinely safe.
- Document required configuration.
- Keep infrastructure services on private networks unless external access is explicitly required.
- Use health and readiness checks appropriately.
- Use persistent storage for data that must survive container replacement.
- Keep container privileges minimal.
- Avoid `latest` tags for production-critical dependencies.
- Document deployment, backup, restore, upgrade, and rollback.
- Test the actual Docker Compose configuration.

Never report a deployment as verified merely because a configuration file was created.

## 17. Documentation Requirements

Update documentation whenever a change affects:

- Architecture.
- API contracts.
- Database schema.
- Security boundaries.
- Environment variables.
- Deployment.
- Test procedures.
- User-visible behavior.
- Known limitations.

Keep these documents aligned with the implementation:

- `MASTER_SPECIFICATION.md`
- `README.md`
- `docs/ARCHITECTURE.md`
- `docs/IMPLEMENTATION_PLAN.md`
- `docs/API.md`
- `docs/DATABASE.md`
- `docs/SECURITY.md`
- `docs/TESTING.md`
- `docs/DEPLOYMENT.md`

Not every document must be created immediately. Create detailed technical documents when implementation establishes verified decisions.

Do not present planned functionality as already implemented.

## 18. Git Workflow

Before modifying files, inspect `git status`.

- Preserve unrelated user changes.
- Keep changes focused.
- Avoid rewriting unrelated files.
- Do not use destructive Git commands without explicit authorization.
- Do not force-push or rewrite shared history without explicit authorization.
- Do not commit secrets, credentials, build artifacts, or generated files that should remain untracked.
- Review the diff before considering the task complete.

Do not create a commit unless requested or required by an explicitly authorized workflow.

## 19. Handling Uncertainty

When an important technical choice is unresolved:

1. Identify the decision.
2. List the realistic alternatives.
3. Explain the relevant trade-offs.
4. Run a small proof of concept when practical.
5. Choose a default when it is safe to do so.
6. Record the decision and its evidence.
7. Ask the user only when their input is necessary.

Distinguish verified facts, assumptions, and recommendations.

Do not invent benchmark results, test results, compatibility claims, or implementation details.

## 20. Completion Report

At the end of each substantial task, report:

### Implemented
Summarize the actual changes.

### Files changed
List the relevant files and their purpose.

### Verification
List the checks and tests actually executed, with their results.

### Security considerations
Describe relevant risks, mitigations, and any unresolved issues.

### Limitations
Explain incomplete behavior or unverified integration points.

### Next steps
Identify the next logical task based on `docs/IMPLEMENTATION_PLAN.md`.

Keep the report concise but specific enough for another engineer to continue the work.

## 21. Final Principle

Build ThoTeX incrementally, securely, and with evidence.

A feature is not complete because code exists. It is complete when the behavior is implemented, the relevant tests pass, security boundaries are respected, and the documentation accurately describes the result.
