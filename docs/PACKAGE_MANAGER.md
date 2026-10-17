# ThoTeX — LaTeX Package Manager Architecture

**File:** `docs/PACKAGE_MANAGER.md`  
**Status:** Proposed — pending Phase 0 validation  
**Frontend:** SvelteKit + TypeScript  
**Backend:** Rust + Axum + Tokio  
**TeX distribution:** TeX Live  
**Primary engine:** XeLaTeX  
**Package management:** `tlmgr`, wrapped by a controlled backend service  
**Related documents:** `MASTER_SPECIFICATION.md`, `AGENTS.md`, `docs/API.md`, `docs/DATABASE.md`, `docs/SECURITY.md`, `docs/COMPILER_ARCHITECTURE.md`, `docs/FRONTEND_ARCHITECTURE.md`

---

## 1. Purpose

This document defines the architecture for a graphical LaTeX package manager in ThoTeX.

Users must be able to discover, inspect, install, and manage LaTeX packages through the browser without manually operating the command line.

The package manager must integrate with TeX Live and the XeLaTeX compilation pipeline while preserving environment isolation, reproducibility, and security.

### 1.1 Product goals

The package manager should support:

- Search for packages by name.
- Browse package metadata and descriptions.
- Inspect package installation status.
- Install supported packages through the GUI.
- Display installation progress and errors.
- Identify the target TeX Live environment.
- Track package changes associated with a project.
- Support consistent compilation environments.
- Explain when package installation requires a new build.
- Handle unavailable, incompatible, or failed installations.
- Provide a clear environment-health status.

### 1.2 Non-goals for the initial MVP

The initial implementation does not need to support:

- Arbitrary user-supplied installation scripts.
- Unrestricted execution of `tlmgr`.
- Installing arbitrary system packages through the browser.
- Editing TeX Live internals directly.
- Automatically changing system fonts.
- Arbitrary package repositories supplied by users.
- Guaranteed compatibility with every third-party TeX distribution.
- Fully reproducible builds for every external dependency on the internet.

These capabilities require separate security and compatibility decisions.

---

## 2. Core terminology

The implementation must distinguish the following concepts.

### 2.1 TeX Live

TeX Live is a TeX distribution containing TeX engines, macros, fonts, utilities, and packages.

ThoTeX uses a controlled TeX Live installation as the basis of its compilation environments.

### 2.2 XeLaTeX

XeLaTeX is a TeX engine suitable for Unicode-oriented documents and system/OpenType font workflows supported by its environment.

It is not itself a package manager.

### 2.3 `tlmgr`

`tlmgr` is TeX Live's package-management utility.

ThoTeX may invoke it through a controlled backend service, but must not expose arbitrary `tlmgr` command execution to users.

### 2.4 Package versus TeX Live collection

A TeX Live package is an installable unit. A collection groups related packages.

A package manager UI may show both, but it must clearly distinguish individual packages from collections. Installing a collection can bring in many more dependencies than installing one package.

### 2.5 Package installation versus system dependencies

Some LaTeX functionality depends on more than TeX Live packages. It may require:

- Operating-system libraries.
- System fonts.
- External executables.
- Native utilities.
- Compiler-specific support.

Installing a TeX Live package does not guarantee that every external dependency is available.

ThoTeX must report unsupported dependencies rather than silently attempting arbitrary system-level installation.

---

## 3. Design principles

1. Never allow arbitrary shell commands from the browser.
2. Use a controlled TeX Live environment.
3. Prefer immutable, versioned environments for reproducible compilation.
4. Keep package metadata separate from installed environment state.
5. Treat package installation as an asynchronous operation.
6. Restrict package sources to approved repositories.
7. Isolate package operations from user project files.
8. Never allow package installation to mutate a running compilation environment unexpectedly.
9. Associate builds with an explicit environment identity.
10. Preserve package-operation logs and structured error states.
11. Prevent one project's environment changes from affecting unrelated projects.
12. Validate the selected installation strategy during Phase 0 before building the complete UI.

---

## 4. Architecture overview

```mermaid id="z3w4yq"
flowchart TD
    UI[Package Manager UI]
    API[Rust API]
    AUTH[Authorization]
    PM[Package Manager Service]
    CATALOG[Package Catalog]
    JOB[Package Operation Queue]
    ENV[Versioned TeX Live Environment]
    TL[Controlled tlmgr Invocation]
    BUILD[Isolated Compiler Worker]

    UI --> API
    API --> AUTH
    AUTH --> PM
    PM --> CATALOG
    PM --> JOB
    JOB --> TL
    TL --> ENV
    ENV --> BUILD
    BUILD --> ART[Build Artifacts]
```

The Rust package-manager service owns application-level policy, authorization, operation tracking, and environment selection.

The TeX Live tooling performs package operations within a controlled environment. Compilation consumes an explicitly identified environment rather than whichever mutable installation happens to exist at runtime.

---

## 5. Environment strategy

Environment design is the most important architectural decision in this feature.

### 5.1 Option A — Shared mutable environment

All projects use the same TeX Live installation. Installing a package changes the shared environment.

**Advantages:**

- Straightforward initial implementation.
- Lower storage overhead.
- Simple environment administration.

**Disadvantages:**

- One project's package operation can affect other projects.
- Concurrent installation and compilation require careful coordination.
- Reproducing an old build becomes harder after package updates.
- Users may accidentally break another project's dependencies.

This approach is suitable only for a tightly controlled prototype or an environment with explicitly accepted shared semantics.

### 5.2 Option B — Per-project mutable environment

Each project has its own TeX Live environment.

**Advantages:**

- Better isolation between projects.
- Package changes are project-scoped.
- Users can manage dependencies independently.

**Disadvantages:**

- High storage overhead if environments duplicate large amounts of TeX Live.
- More complicated upgrades and cleanup.
- Concurrent environment operations require coordination.
- Copying full TeX Live installations per project may be operationally expensive.

Do not implement this by naively copying the entire TeX Live installation for every project.

### 5.3 Option C — Immutable base images and versioned overlays

A controlled base environment is shared, while package changes produce versioned project environments or overlays.

**Advantages:**

- Better reproducibility.
- Controlled package versions.
- Builds can reference a stable environment.
- Easier rollback to a previous environment identity.

**Disadvantages:**

- More complex environment construction.
- Overlay semantics must be validated.
- Filesystem and package-manager behavior must be tested carefully.
- Storage and garbage collection require planning.

### 5.4 Recommended direction

Use **versioned, immutable compilation environments** as the target architecture.

For the MVP, the implementation agent must select the simplest safe strategy supported by the chosen TeX Live setup.

Possible implementations include:

- Immutable prebuilt container images per environment revision.
- Prebuilt environment images plus controlled package-operation workers.
- A carefully validated shared content-addressed package store with immutable environment manifests.
- Another documented approach that provides equivalent isolation and reproducibility.

Do not assume that arbitrary filesystem overlays work correctly with every `tlmgr` operation.

Before committing to an overlay design, verify package installation, dependency resolution, file lookup, font discovery, and compiler compatibility in the actual deployment environment.

### 5.5 Environment identity

Every environment must have a stable identifier.

An environment record should identify:

- TeX Live release.
- Base image or distribution revision.
- Package manifest.
- Package versions where available.
- Compiler engine availability.
- Font and external-tool policy.
- Environment creation time.
- Environment status.

Every build must reference the environment identity used for compilation.

---

## 6. Package catalog

The UI needs searchable package metadata even when a package is not installed in the active project environment.

### 6.1 Catalog responsibilities

The catalog should provide:

- Package name.
- Short description, when available.
- Package or collection type.
- Repository availability.
- Installation status for the selected environment.
- Version metadata, where available.
- Dependency information, where available.
- Documentation links, when reliable.
- Compatibility information, when known.

Do not invent descriptions or compatibility guarantees that the catalog does not provide.

### 6.2 Metadata source

Use an approved TeX Live package catalog or metadata source.

The implementation must verify the source's format, update process, licensing requirements, and compatibility with the selected TeX Live release.

Do not make a live network request to the package repository for every keystroke in the search field.

Prefer a cached catalog with a defined refresh policy.

### 6.3 Search behavior

Search should support:

- Exact package names.
- Partial package names.
- Description matching when metadata is available.
- Filtering by package versus collection.
- Filtering by installation status.
- Filtering by target environment.

The initial implementation can use database-backed search or an in-memory catalog index. Select based on the actual catalog size and measured requirements.

### 6.4 Cache invalidation

Catalog metadata and installed environment state are different datasets.

Refreshing the catalog must not incorrectly mark packages as installed or removed.

The UI must identify when metadata is stale if that affects the accuracy of displayed results.

---

## 7. Package installation workflow

Package installation must be asynchronous.

### 7.1 User workflow

1. Open the package manager.
2. Select the project environment.
3. Search for a package.
4. Inspect its details and installation implications.
5. Confirm the installation.
6. Submit the installation request.
7. Observe the queued and running states.
8. Review the result.
9. Rebuild the document using the updated environment.

### 7.2 Backend workflow

1. Authenticate the user.
2. Authorize access to the project and environment.
3. Validate the requested package identifier.
4. Verify that the package exists in the approved catalog.
5. Verify environment compatibility.
6. Deduplicate or reject conflicting package operations.
7. Create a durable operation record.
8. Queue the operation.
9. Prepare an isolated target environment.
10. Run the approved package operation.
11. Validate the resulting environment.
12. Create a new immutable environment revision.
13. Publish the revision only after validation succeeds.
14. Update the project environment reference according to the operation policy.
15. Record logs and the final result.

The exact implementation may combine or split these steps, but the final environment must not become active before validation completes.

### 7.3 Atomic environment publication

Do not mutate the currently active environment in place while builds may be using it.

Instead:

- Build or prepare a candidate environment.
- Install the requested package and required dependencies.
- Validate package metadata and compiler availability.
- Finalize the candidate revision.
- Atomically update the project's active environment reference.
- Retain the previous revision according to the rollback policy.

If installation fails, the active environment must remain unchanged.

---

## 8. Operation state model

Use durable operation records.

Suggested states:

- `QUEUED`
- `PREPARING`
- `RUNNING`
- `VALIDATING`
- `SUCCEEDED`
- `FAILED`
- `CANCEL_REQUESTED`
- `CANCELLED`
- `TIMED_OUT`

The UI may present friendlier labels, but it must preserve the distinction between active, successful, and failed operations.

### 8.1 Progress reporting

Display progress information only when the backend can substantiate it.

For example:

- Waiting for an available worker.
- Preparing environment.
- Resolving dependencies.
- Installing packages.
- Validating environment.
- Publishing environment revision.

Do not display a percentage merely because a timer is running. If reliable numeric progress is unavailable, use a clear indeterminate progress indicator.

### 8.2 Cancellation

Cancellation must be best-effort.

If a package installation is cancelled:

- Stop the process safely when possible.
- Terminate child processes where necessary.
- Discard incomplete candidate environments.
- Preserve the previously active environment.
- Record the final state.
- Verify that no partial revision was published.

Never claim that cancellation rolled back an already published environment unless rollback actually completed.

---

## 9. Package removal and upgrades

Package removal and package upgrades are more dangerous than initial installation because other documents may depend on the affected packages.

### 9.1 Initial MVP policy

The MVP may support package installation first and defer package removal and upgrades.

This is preferable to exposing destructive package operations without dependency analysis and rollback.

### 9.2 Future removal workflow

Before removal:

- Identify the package and its environment.
- Check known dependencies.
- Explain possible effects.
- Create a candidate environment.
- Apply the removal.
- Validate the candidate.
- Publish only after successful validation.

If dependency metadata is incomplete, explain that the impact analysis is best-effort.

### 9.3 Upgrades

Treat upgrades as creation of a new environment revision, not mutation of an existing immutable revision.

Record which packages changed and provide a path to restore the prior environment.

Never automatically upgrade the package set used by a running build.

---

## 10. Package sources and supply-chain security

### 10.1 Approved repositories

Only approved package repositories may be used by the package service.

Users must not be able to submit an arbitrary mirror URL or installation script through the ordinary package-manager UI.

Repository configuration should be controlled by deployment configuration or an explicitly authorized administrator workflow.

### 10.2 Integrity

Where supported, verify repository metadata and downloaded artifacts according to the selected TeX Live distribution's documented mechanisms.

Use trusted repository configuration and pin the relevant TeX Live release.

Do not assume every package source provides identical integrity guarantees.

### 10.3 Network policy

Package workers may need outbound network access to approved repositories.

Restrict that access as narrowly as the deployment allows.

Do not give the general compiler sandbox unrestricted network access simply because the package manager needs to download packages.

Separate package-installation capabilities from normal compilation capabilities.

### 10.4 Privileges

Package operations must run in a controlled worker environment with the minimum privileges required by the selected installation model.

Do not expose a privileged host TeX Live installation directly to untrusted project code.

The package worker must not have access to unrelated projects' writable directories or application secrets.

---

## 11. XeLaTeX compatibility

Installing a package does not guarantee that a document will compile.

The selected environment must provide a working XeLaTeX engine and the required supporting tools.

### 11.1 Validation

Validate at least:

- The expected TeX Live installation is present.
- XeLaTeX is available.
- Required package metadata can be read.
- Installed package files are discoverable by the TeX environment.
- Font lookup behaves according to the configured policy.
- The environment can compile a representative test document.
- The environment revision is identifiable.

### 11.2 Font handling

XeLaTeX supports Unicode and OpenType font workflows, but font availability depends on the environment.

The UI should distinguish a missing TeX package from a missing system font.

Do not automatically install arbitrary operating-system fonts through the TeX package manager.

A future font manager would require its own security, licensing, and environment-isolation design.

### 11.3 External dependencies

Packages may depend on external programs or system facilities.

If a required tool is unavailable, return a diagnostic that distinguishes:

- Missing TeX Live package.
- Missing external executable.
- Missing system library.
- Missing font.
- Unsupported compiler feature.

Avoid reporting every compilation failure as a missing package.

---

## 12. Integration with the compiler

Follow `docs/COMPILER_ARCHITECTURE.md`.

### 12.1 Environment binding

Each build must use a specific immutable environment revision.

Conceptually:

```text
project_id
  ├── source_snapshot_id
  └── environment_revision_id
       ├── TeX Live release
       ├── package manifest
       └── compiler configuration
```

This binding allows ThoTeX to identify which source and package environment produced a PDF.

### 12.2 Concurrent installation and compilation

If a build starts while a package installation is in progress:

- The build uses the previously active environment revision, or
- The build waits until the user explicitly selects the newly published revision.

It must never observe a partially installed environment.

### 12.3 Reproducibility

A successful build should record:

- Source snapshot ID.
- Source manifest hash.
- Environment revision ID.
- TeX Live release.
- Engine and relevant tool versions.
- Build options.
- Build result.

Perfect bit-for-bit reproducibility may be affected by timestamps, external dependencies, fonts, and other factors. Do not claim that environment versioning alone guarantees byte-identical PDFs.

### 12.4 Cache keys

A compilation cache must include the environment identity in addition to the source and build configuration.

Otherwise, two identical source files compiled under different package versions may incorrectly reuse the same artifact.

---

## 13. Database model

The final schema must align with `docs/DATABASE.md`.

Suggested entities:

### `project_environments`

- `id`
- `project_id`
- `environment_revision`
- `base_distribution`
- `texlive_release`
- `manifest_hash`
- `status`
- `created_by`
- `created_at`
- `activated_at`

The exact fields depend on the chosen immutable environment implementation.

### `environment_packages`

- `environment_id`
- `package_name`
- `package_version`
- `package_type`
- `installation_source`

Store versions and source metadata only when the selected catalog provides reliable values.

### `package_operations`

- `id`
- `project_id`
- `environment_id`
- `requested_by`
- `operation_type`
- `package_name`
- `status`
- `idempotency_key`
- `log_reference`
- `error_code`
- `started_at`
- `completed_at`

### `package_catalog_cache`

An optional table or other cache may hold package metadata.

Do not use a database table for a catalog if a simpler, validated file-based cache meets the requirements.

### 13.1 Data ownership

- The package catalog describes what may be installed.
- Environment metadata describes what an environment is intended to contain.
- The environment itself determines which files are actually available.
- Operation records describe installation attempts and outcomes.
- Build records identify the environment revision used.

The system must detect and report inconsistencies rather than trusting metadata without validation.

---

## 14. API contract

Follow `docs/API.md` and use the shared versioned API prefix.

Proposed endpoints:

| Method | Endpoint | Purpose |
|---|---|---|
| GET | `/projects/{project_id}/packages` | Search the package catalog |
| GET | `/projects/{project_id}/packages/{package_name}` | Get package details |
| GET | `/projects/{project_id}/environment` | Get active environment |
| GET | `/projects/{project_id}/environment/packages` | List installed packages |
| POST | `/projects/{project_id}/package-operations` | Request installation or supported operation |
| GET | `/projects/{project_id}/package-operations/{operation_id}` | Get operation status |
| POST | `/projects/{project_id}/package-operations/{operation_id}/cancel` | Request cancellation |
| GET | `/projects/{project_id}/environments` | List available environment revisions |
| POST | `/projects/{project_id}/environments/{environment_id}/activate` | Activate an eligible revision |

These endpoints are proposed. Use the existing API conventions rather than implementing duplicate routes with inconsistent semantics.

### 14.1 Example installation request

```json
{
  "operation_type": "install",
  "package_name": "booktabs",
  "target_environment_id": "environment-id"
}
```

This is illustrative. The backend must validate the package name against the approved catalog and must not treat arbitrary client input as a shell argument.

### 14.2 Error codes

Suggested stable error codes:

- `PACKAGE_NOT_FOUND`
- `PACKAGE_UNAVAILABLE`
- `PACKAGE_ALREADY_INSTALLED`
- `PACKAGE_OPERATION_IN_PROGRESS`
- `PACKAGE_INSTALL_FAILED`
- `PACKAGE_DEPENDENCY_FAILURE`
- `PACKAGE_SOURCE_UNAVAILABLE`
- `PACKAGE_ENVIRONMENT_INVALID`
- `PACKAGE_ENVIRONMENT_BUSY`
- `PACKAGE_ENVIRONMENT_PUBLICATION_FAILED`
- `PACKAGE_CANCELLATION_FAILED`
- `PACKAGE_EXTERNAL_DEPENDENCY_MISSING`

Use the shared API error envelope and avoid returning raw secrets or unrestricted internal filesystem paths.

---

## 15. Frontend package-manager UI

Follow `docs/FRONTEND_ARCHITECTURE.md`.

Suggested components:

```text
apps/web/src/lib/components/packages/
├── PackageManagerPanel.svelte
├── PackageSearch.svelte
├── PackageFilters.svelte
├── PackageResults.svelte
├── PackageDetails.svelte
├── EnvironmentSelector.svelte
├── InstalledPackages.svelte
├── PackageInstallDialog.svelte
├── PackageOperationStatus.svelte
└── EnvironmentHistory.svelte
```

### 15.1 Main panel

The panel should show:

- Active environment.
- Environment revision.
- Package search.
- Installed packages.
- Pending operations.
- Installation errors.
- Environment history when supported.

### 15.2 Search results

Each result may show:

- Package name.
- Description.
- Package or collection label.
- Installation state.
- Version where available.
- A details action.
- An installation action when permitted.

### 15.3 Confirmation dialog

Before installing a package, explain:

- Which project environment will change.
- Whether dependencies may also be installed.
- Whether the environment will be versioned.
- Whether a new compilation is required.
- Whether the operation may affect other projects.

Never tell the user that only one package will be installed if the dependency resolver may install additional dependencies.

### 15.4 Installation feedback

Display the actual operation status.

After successful publication:

- Refresh environment metadata.
- Refresh installed-package state.
- Indicate the new active revision if it was activated.
- Explain that an existing PDF remains the output of its previous build.

---

## 16. Caching and garbage collection

Immutable environment revisions consume storage.

The implementation must define how to retain revisions without deleting environments still referenced by active projects or builds.

### 16.1 Retention rules

Do not delete an environment revision while it is referenced by:

- An active project configuration.
- A running build.
- A retained build record that requires its environment for reproduction.
- A recovery operation.
- Another explicit retention policy.

The exact retention duration is an operational policy, not a hardcoded assumption.

### 16.2 Shared immutable content

If the selected architecture safely supports shared immutable package content, it may reduce storage overhead.

Such sharing must not create a writable shared directory that allows one environment or project to modify another's package files.

### 16.3 Cache invalidation

After a new environment revision is published:

- Update the active revision reference when appropriate.
- Invalidate cached installed-package metadata.
- Ensure new builds use the correct revision.
- Preserve the identity of existing builds.
- Keep old artifacts associated with their original environment.

---

## 17. Observability and operations

Track:

- Package search latency.
- Catalog freshness.
- Installation queue depth.
- Operation duration.
- Installation failures by stable error code.
- Environment preparation duration.
- Validation failures.
- Environment publication failures.
- Storage consumption.
- Number of retained environment revisions.
- Cancellation and timeout counts.

Logs should identify the operation and environment revision without exposing credentials or unnecessary project source.

### 17.1 Operational alerts

Consider alerts for:

- Repeated package repository failures.
- Growing operation queues.
- Failed environment validation.
- Insufficient disk space.
- Corrupted environment metadata.
- Repeated worker crashes.
- Cleanup failures.

The application should fail safely if disk capacity is insufficient to publish a new environment revision.

---

## 18. Security requirements

- Use approved package sources.
- Validate package identifiers against the catalog.
- Never execute arbitrary user-supplied shell commands.
- Restrict package worker network access.
- Keep package installation separate from normal compilation.
- Run workers with minimum required privileges.
- Prevent cross-project filesystem access.
- Do not expose the Docker socket to package or compiler workers.
- Bound operation duration and resource consumption.
- Protect logs and operation metadata.
- Verify environment ownership and project permissions.
- Validate candidate environments before publication.
- Keep active environment revisions immutable.
- Audit package installation and environment activation.
- Maintain backup and recovery procedures.

See `docs/SECURITY.md` for the broader threat model.

---

## 19. Testing strategy

### Catalog

- Search exact and partial package names.
- Handle unavailable metadata.
- Refresh stale catalogs.
- Distinguish packages from collections.
- Handle packages that are not installable in the selected release.

### Installation

- Install an approved package.
- Reject an unknown package.
- Handle repository failure.
- Handle dependency-resolution failure.
- Handle worker timeout.
- Handle cancellation.
- Prevent duplicate concurrent installations.
- Preserve the active environment after failure.

### Environment isolation

- A project's package change does not unexpectedly alter another project's active environment.
- Running builds retain their original environment.
- Immutable revisions cannot be modified through ordinary operations.
- Concurrent builds do not observe partial installations.
- Environment activation is atomic.
- Garbage collection preserves referenced revisions.

### XeLaTeX

- Compile a baseline Unicode document.
- Compile a document using an installed package.
- Detect a missing package.
- Distinguish a missing font from a missing package.
- Verify package files are discoverable.
- Verify build metadata references the correct environment revision.

### Security

- Reject arbitrary repository URLs.
- Reject invalid package identifiers.
- Prevent command injection.
- Prevent path traversal.
- Prevent cross-project access.
- Restrict worker network and filesystem permissions.
- Ensure secrets do not appear in logs.

### Recovery

- Restart a package worker during installation.
- Recover after a failed candidate environment.
- Recover after interrupted publication.
- Restore a previous environment revision.
- Verify that active projects and retained builds remain valid.

---

## 20. Implementation roadmap

### Phase 0 — Validate TeX Live architecture

Before building the full package manager:

1. Pin a supported TeX Live release.
2. Confirm XeLaTeX availability.
3. Validate the chosen `tlmgr` installation mode.
4. Test installation of a known package.
5. Inspect dependency handling.
6. Test environment isolation.
7. Test rollback after a failed operation.
8. Measure environment storage overhead.
9. Verify concurrent builds remain stable.
10. Document the selected environment strategy.

The proof of concept must use the actual intended deployment model rather than a local-only approximation that cannot be reproduced in production.

### Phase 1 — Package discovery

Implement:

- Approved package catalog.
- Search and filtering.
- Package details.
- Installed-state lookup.
- Environment metadata.

### Phase 2 — Installation workflow

Implement:

- Durable operation records.
- Controlled package worker.
- Installation queue.
- Structured logs and errors.
- Candidate environment validation.
- Safe environment publication.

### Phase 3 — Compiler integration

Implement:

- Environment revision selection.
- Build-to-environment association.
- Cache-key integration.
- Environment-aware diagnostics.
- Regression tests for concurrent builds.

### Phase 4 — Environment lifecycle

Implement:

- Revision history.
- Rollback or reactivation.
- Retention policy.
- Garbage collection.
- Operational metrics.

### Phase 5 — Production hardening

Implement:

- Worker isolation.
- Network restrictions.
- Resource quotas.
- Failure recovery.
- Backup and restore tests.
- Security review.

---

## 21. Definition of Done

The initial package manager is ready when:

- [ ] Users can search an approved package catalog.
- [ ] Package and collection types are distinguishable.
- [ ] Installation is available through the GUI.
- [ ] Package operations have durable status records.
- [ ] Package installation runs in a controlled environment.
- [ ] Failed installation does not corrupt the active environment.
- [ ] Environment publication is atomic.
- [ ] Builds use explicit environment revisions.
- [ ] Concurrent builds cannot observe a partial installation.
- [ ] The UI reports actual operation status and meaningful errors.
- [ ] Project environment changes respect authorization.
- [ ] Package workers cannot arbitrarily access other projects.
- [ ] Package repository configuration is controlled.
- [ ] Environment retention preserves required revisions.
- [ ] XeLaTeX regression tests pass.
- [ ] Recovery and security tests pass.
- [ ] The implementation matches the documented environment strategy.

**Final instruction to the implementation agent:** Do not begin by exposing `tlmgr` commands directly through an API. First validate how TeX Live environments will be isolated and versioned. Build the GUI around controlled, durable package operations and immutable environment revisions so package changes cannot unpredictably break other projects or running compilations.
