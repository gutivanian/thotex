# ThoTeX — Git Integration Architecture

**File:** `docs/GIT_INTEGRATION.md`  
**Status:** Proposed — pending implementation validation  
**Backend:** Rust + Axum + Tokio  
**Frontend:** SvelteKit + TypeScript  
**Version control:** Native Git repositories  
**Related documents:** `MASTER_SPECIFICATION.md`, `AGENTS.md`, `docs/API.md`, `docs/DATABASE.md`, `docs/SECURITY.md`, `docs/COLLABORATION_ARCHITECTURE.md`, `docs/COMPILER_ARCHITECTURE.md`

---

## 1. Purpose

This document defines how ThoTeX integrates Git into a browser-based LaTeX editing platform.

The objective is to make version control accessible to users who may understand LaTeX but have little or no experience with Git commands.

Users should be able to manage version history, inspect changes, create commits, work with branches, and synchronize with remote repositories through a graphical interface.

The implementation must preserve Git's underlying semantics while protecting active collaborative documents from accidental overwrites.

### 1.1 Product goals

The Git integration must support:

- Initialize a Git repository for a project.
- View working-tree status.
- Inspect file changes and unified diffs.
- Stage and unstage selected changes.
- Create commits with messages.
- Browse commit history.
- Inspect individual commits.
- Create, list, and switch branches.
- Configure and validate remote repositories.
- Fetch and pull changes.
- Push commits.
- Resolve merge conflicts through an explicit workflow.
- Integrate with real-time collaboration.
- Report progress, errors, and operation status.
- Protect credentials and prevent unauthorized repository access.

### 1.2 Non-goals for the initial MVP

The initial implementation does not need to provide:

- A complete replacement for advanced desktop Git clients.
- Git rebasing with an interactive rebase editor.
- Arbitrary Git hooks managed by project users.
- Submodule management.
- Git LFS support.
- A fully featured visual merge editor for every file type.
- Automatic conflict resolution for all concurrent CRDT and Git changes.
- Arbitrary server-side shell access.
- Unrestricted execution of Git commands supplied by the browser.

These features may be considered later, after the basic workflow is safe and reliable.

---

## 2. Core design principles

1. Use native Git repositories and standard Git objects.
2. Keep repository operations behind a dedicated Rust service boundary.
3. Never expose arbitrary shell execution through the API.
4. Authorize every operation against the owning project.
5. Use immutable source snapshots as the boundary between collaboration and Git.
6. Do not silently discard unsynchronized edits.
7. Make destructive operations explicit and recoverable where possible.
8. Use asynchronous jobs for network operations and long-running Git tasks.
9. Protect remote credentials and avoid logging secrets.
10. Keep Git state distinct from live editor state.
11. Return structured errors rather than raw command output alone.
12. Test failure and recovery behavior, not just successful Git commands.

---

## 3. Architecture

```mermaid
flowchart TD
    UI[Git GUI in SvelteKit]
    API[Rust API]
    AUTH[Project Authorization]
    SVC[Git Application Service]
    SNAP[Collaboration Snapshot Service]
    REPO[Isolated Git Repository]
    REMOTE[External Git Remote]
    DB[(PostgreSQL Metadata)]
    JOB[Background Git Jobs]

    UI --> API
    API --> AUTH
    AUTH --> SVC
    SVC --> SNAP
    SNAP --> SVC
    SVC --> REPO
    SVC --> DB
    SVC --> JOB
    JOB --> REPO
    JOB <-->|Fetch / Push / Pull| REMOTE
```

The Rust application service coordinates operations. Git commands are executed through a constrained process interface using explicit arguments, a controlled environment, and a validated working directory.

Long-running operations should be delegated to a background worker or job executor rather than blocking the HTTP request handler.

### 3.1 Repository ownership

Every ThoTeX project has at most one authoritative local Git repository for its managed Git workflow.

The repository must have a server-controlled filesystem location. The client must never provide an arbitrary filesystem path.

Conceptual mapping:

```text
workspace_id
  └── project_id
       ├── project files
       ├── collaboration state
       ├── source snapshots
       └── .git repository
```

The physical storage arrangement may differ, but repository ownership and project authorization must remain unambiguous.

### 3.2 Git service boundary

Suggested Rust modules:

```text
crates/git_service/
├── domain/
│   ├── repository.rs
│   ├── branch.rs
│   ├── commit.rs
│   ├── diff.rs
│   ├── remote.rs
│   └── operation.rs
├── application/
│   ├── status.rs
│   ├── stage.rs
│   ├── commit.rs
│   ├── branch.rs
│   ├── fetch.rs
│   ├── pull.rs
│   ├── push.rs
│   └── conflict_resolution.rs
├── infrastructure/
│   ├── git_cli.rs
│   ├── repository_storage.rs
│   └── credential_provider.rs
└── lib.rs
```

This is a suggested logical structure, not a requirement to create every file immediately.

Use the system Git CLI initially unless a tested library offers a clear advantage. The CLI provides mature Git behavior and broad compatibility, but it must be wrapped safely.

---

## 4. Git repository lifecycle

### 4.1 Initialization

When a user initializes Git:

1. Authenticate the user.
2. Verify project membership and Git permissions.
3. Verify that the project is not already initialized.
4. Obtain a consistent source snapshot.
5. Create or initialize the repository in a controlled location.
6. Materialize the initial project files.
7. Validate the repository and file manifest.
8. Report the repository's initialized state.

The user must receive a clear result when the project already has a repository.

Initialization must not delete or replace existing project files.

### 4.2 Initial commit

The UI may offer to create an initial commit after initialization.

If the project has no commit yet, the application should explain that Git history starts with the first commit.

Do not create commits silently without an explicit user action or a documented product behavior.

### 4.3 Repository health

The service must detect and report conditions such as:

- Repository not initialized.
- Invalid repository metadata.
- Missing or inaccessible repository storage.
- Lock files or an operation in progress.
- Missing Git executable.
- Unsupported repository state.
- Corrupt object database.

Avoid automatically deleting lock files or resetting repository state. Diagnose the condition and use a recovery procedure.

---

## 5. Working-tree status

The Git GUI must distinguish three concepts:

1. **Working-tree changes:** Differences between the materialized working tree and the index.
2. **Staged changes:** Differences between the index and the current commit.
3. **Untracked files:** Files not yet tracked by Git.

Suggested status groups:

- Staged changes.
- Unstaged changes.
- Untracked files.
- Deleted files.
- Renamed files.
- Conflicts.
- Clean working tree.

The API should return structured file-status records rather than forcing the frontend to parse human-oriented terminal output.

A status record may include:

```json
{
  "path": "chapters/introduction.tex",
  "index_status": "modified",
  "worktree_status": "modified",
  "is_untracked": false,
  "is_conflicted": false
}
```

This is an illustrative API shape. Final field names and enums must match `docs/API.md` and the implemented response schemas.

### 5.1 Status refresh

Refresh status after successful operations that can change repository state, including:

- Materialization.
- Stage and unstage.
- Commit.
- Branch checkout.
- Fetch, pull, and merge.
- Conflict resolution.
- Push when remote-tracking metadata changes.

Do not run expensive repository scans unnecessarily on every editor keystroke.

Use explicit refreshes, operation-completion events, and carefully selected polling or caching.

---

## 6. Diff viewer

The diff viewer is one of the most important features for users who are unfamiliar with Git.

### 6.1 Required views

The MVP should support:

- Unstaged diff.
- Staged diff.
- Commit diff.
- File-level change summary.
- Added and deleted lines.
- Context lines.
- Binary-file indication.
- Renamed-file indication when detected.

Use unified diff data from Git and render it in the frontend.

Do not reconstruct Git semantics solely from the current editor contents.

### 6.2 Diff safety

- Escape all rendered source content.
- Never interpret file content as HTML.
- Bound response size for large diffs.
- Paginate or truncate very large output with an explicit indicator.
- Do not expose paths outside the project.
- Handle binary files without attempting to render them as text.
- Preserve line-ending and encoding information where relevant.

### 6.3 Conflict presentation

A conflict view should distinguish:

- Current branch version.
- Incoming version.
- Conflict markers or structured conflict regions.
- Resolved versus unresolved files.

Do not label a file as resolved merely because the conflict markers have been removed. Git's index and conflict state must also be updated correctly.

---

## 7. Staging and unstaging

The interface should allow users to stage or unstage selected files.

Suggested actions:

- Stage file.
- Unstage file.
- Stage all eligible changes.
- Unstage all changes.
- Inspect staged diff.

Partial-line or partial-hunk staging may be deferred until the full-file workflow is reliable.

### 7.1 Stage workflow

1. Verify the user has permission to modify Git state.
2. Validate each selected project-relative path.
3. Ensure no path escapes the repository.
4. Apply the operation to the intended index.
5. Verify the resulting status.
6. Return updated repository state.

Never pass an unrestricted client-supplied path directly into a Git command.

### 7.2 Index isolation

Git operations must not share an index across unrelated projects.

If concurrent operations on the same repository are possible, use a per-repository coordination mechanism and detect Git lock contention.

Do not automatically overwrite `.git/index.lock`.

---

## 8. Commit workflow

### 8.1 Commit interface

The commit dialog should show:

- Commit message.
- Number of staged files.
- Summary of staged additions, modifications, and deletions.
- A link to inspect staged diffs.
- Validation errors before submission.

The UI must make it clear that only staged changes will be committed.

### 8.2 Commit process

1. Validate the commit message.
2. Verify commit permission.
3. Acquire repository-level operation coordination.
4. Obtain a consistent collaboration snapshot if the commit includes live editor changes.
5. Materialize the snapshot according to the synchronization contract.
6. Reconcile the resulting working-tree changes with the Git index.
7. Confirm the intended staged content has not changed unexpectedly.
8. Create the commit.
9. Record the commit hash and operation result.
10. Refresh status and history.

The exact workflow must preserve user staging intent.

**Important:** A snapshot must not silently stage every project file and replace the user's previously staged selection. If materialization changes the working tree, the service must preserve the intended index semantics or explicitly ask the user to review the resulting staged changes.

### 8.3 Commit metadata

Store or expose:

- Commit hash.
- Parent commit references.
- Commit message.
- Author and committer metadata.
- Commit timestamp.
- Changed-file summary.

Distinguish the authenticated ThoTeX user from Git author metadata. Git author information may be configured separately, subject to product policy.

### 8.4 Empty commits

Reject empty commits by default unless an explicit advanced option is implemented.

Do not silently create empty commits when users expect a content change.

---

## 9. Commit history

The history view should support:

- Recent commits.
- Commit hash.
- Message.
- Author.
- Date.
- Changed-file count.
- Commit details.
- File-level diff.
- Parent commit navigation.

The initial version may use a linear history view. A graphical commit DAG can be added later.

### 9.1 Pagination

Use cursor-based or commit-hash-based pagination where appropriate.

Do not assume the repository history is small enough to load entirely into the browser.

### 9.2 History integrity

Commit history is read-only through ordinary history browsing.

History rewriting, force pushes, and destructive resets should not be included in the basic workflow.

If such features are introduced later, they require explicit permissions, clear warnings, and additional recovery safeguards.

---

## 10. Branch management

The Git GUI should support:

- Listing local branches.
- Showing the current branch.
- Creating a branch.
- Switching branches.
- Showing upstream tracking information.
- Listing remote branches when fetched.
- Detecting dirty or conflicted repository state.

### 10.1 Creating a branch

Require:

- A valid branch name.
- An existing starting reference.
- Authorization.
- A safe repository state.

Use Git's branch-name validation rules. Do not implement a partial custom validator that accepts names Git rejects.

### 10.2 Switching branches

Branch switching is particularly sensitive because the project may contain active collaborative documents.

Before checkout:

1. Verify repository state.
2. Check for staged and unstaged changes.
3. Obtain a consistent collaboration snapshot.
4. Check for unsynchronized local editor changes.
5. Detect active document sessions that would be affected.
6. Explain any blocking condition.
7. Perform the checkout only when the transition is safe.
8. Reconcile the collaborative document baseline.
9. Notify connected clients of the new branch state.

The application must not switch a branch by force-discarding working-tree changes.

### 10.3 Branch identity in collaboration

A project has a shared collaboration context, while Git branches represent different source baselines.

For the initial MVP, treat branch switching as a coordinated project-level operation rather than allowing individual collaborators to silently edit different Git branches within the same shared live document state.

Independent branch workspaces can be designed later as separate collaboration contexts.

---

## 11. Remote repository management

### 11.1 Supported remote operations

The MVP should support:

- Add a remote.
- List configured remotes.
- Update a remote URL.
- Remove a remote.
- Validate remote configuration.
- Fetch.
- Pull.
- Push.
- Show operation progress and results.

Use a constrained remote-name policy and validate remote URLs before use.

### 11.2 URL validation and SSRF

Remote URLs can cause the server to initiate outbound connections.

Apply explicit policy to:

- HTTPS URLs.
- SSH URLs, if supported.
- Local filesystem remotes.
- Private IP addresses.
- Loopback and link-local addresses.
- Cloud metadata endpoints.
- Redirects.
- DNS resolution and rebinding risks.
- Unsupported URL schemes.

A hostname-only blocklist is insufficient to protect against SSRF.

Prefer HTTPS remotes for the initial MVP. Add SSH support only after defining key management, host-key verification, outbound network policy, and credential isolation.

Reject arbitrary local filesystem remotes unless a specific safe use case is implemented.

### 11.3 Credential storage

Never store remote passwords, personal access tokens, or private keys in:

- Project source files.
- Git commit messages.
- Browser local storage.
- Plaintext database columns.
- Application logs.
- Error responses.

Use an appropriate secret-management mechanism or envelope encryption with managed keys.

Persist only the minimum metadata needed to identify and manage credentials.

Credentials must be scoped to the appropriate user or workspace and must not be exposed to other project members without an explicit sharing policy.

### 11.4 Credential prompts

If authentication is required:

- Report that authentication is needed.
- Use a secure credential-entry flow.
- Avoid embedding credentials in remote URLs.
- Redact credentials from command output and errors.
- Never return credential values to the browser after storage.

### 11.5 SSH support

If SSH remotes are supported:

- Use controlled SSH configuration.
- Enforce host-key verification.
- Prevent arbitrary SSH command execution.
- Restrict identity-file access.
- Avoid forwarding the host's SSH agent indiscriminately.
- Apply network egress restrictions.
- Isolate credentials from compiler workers.

Do not disable host-key checking as a convenience workaround.

---

## 12. Fetch, pull, and push

These operations must be asynchronous where execution duration is unpredictable.

### 12.1 Fetch

Fetch updates remote-tracking references without automatically changing the checked-out working tree.

The UI should show:

- Remote being fetched.
- Progress state.
- Updated remote-tracking references.
- Success or failure.
- Authentication or network errors.

A failed fetch must not be reported as successful merely because the Git process started.

### 12.2 Pull

Pull may fetch and merge or rebase, depending on configuration.

For the MVP, choose one explicit and documented policy. A fetch-then-merge workflow is easier to reason about than silently honoring arbitrary per-repository pull configurations.

Before integrating changes:

1. Fetch the requested remote and branch.
2. Verify the current branch and upstream.
3. Check working-tree and index state.
4. Ensure a recoverable source snapshot exists.
5. Check active collaboration state.
6. Detect whether integration can proceed safely.
7. Perform the merge through a controlled workflow.
8. Record conflicts or success.
9. Reconcile collaborative documents.
10. Refresh status and history.

Do not automatically discard local edits or overwrite live collaborative state.

If a safe merge cannot be guaranteed, stop and present a recoverable conflict state.

### 12.3 Push

Before pushing:

- Verify permission.
- Verify the target remote and branch.
- Confirm the current repository state.
- Ensure the intended commit exists.
- Check whether the remote has advanced when required by the selected policy.
- Apply network and credential restrictions.

For the MVP, disallow force push by default.

If a non-fast-forward push is rejected, report the condition and guide the user to fetch and review the incoming changes.

### 12.4 Operation cancellation

Cancellation must be best-effort and must not falsely imply rollback.

If a user cancels a network operation:

- Stop the process when safely possible.
- Terminate child processes when necessary.
- Record the final operation state.
- Inspect repository health before allowing another mutation.
- Explain whether repository state may have changed.

---

## 13. Merge conflicts

Git conflicts and CRDT concurrent edits are different conflict domains.

CRDTs resolve concurrent text operations according to their merge semantics. Git can report conflicts when histories contain incompatible changes.

ThoTeX must not treat these mechanisms as interchangeable.

### 13.1 Conflict states

Track at least:

- No conflict.
- Merge in progress.
- Conflicts detected.
- Resolution in progress.
- Resolution ready for completion.
- Merge completed.
- Merge aborted.
- Recovery required.

The application-level state must be consistent with the underlying Git repository.

### 13.2 Conflict UI

For text files, the UI should display:

- Current branch content.
- Incoming content.
- Conflict regions.
- A way to inspect both versions.
- A way to select or edit a resolution.
- Validation before completing the merge.

For binary files, provide an explicit selection or replacement workflow rather than a text merge editor.

### 13.3 Resolution safety

A resolution is complete only when:

1. The user has supplied or selected the intended content.
2. The file has been validated.
3. The resolved file has been written safely.
4. The Git index marks the path resolved.
5. The repository's conflict state has been rechecked.

Do not automatically commit a merge unless the user has explicitly requested that behavior.

### 13.4 CRDT integration

Before a pull or merge modifies a file with active collaborators:

- Obtain a recoverable snapshot.
- Detect active and unsynchronized editing state.
- Prevent uncontrolled file replacement.
- Apply changes through an explicit collaboration reconciliation process.
- Notify connected clients of the resulting source baseline.

If the reconciliation mechanism is not implemented, block the operation rather than pretending the two conflict systems can merge safely.

---

## 14. Collaboration and Git consistency

The integration must follow `docs/COLLABORATION_ARCHITECTURE.md`.

### 14.1 Three separate states

Keep the following concepts distinct:

**Live document state**

The current collaborative CRDT state, including edits not yet committed.

**Materialized source state**

A consistent filesystem snapshot of the project files.

**Git repository state**

The current commit, index, working tree, branches, and remote references.

These states may temporarily differ. The application must make their relationships explicit.

### 14.2 Shared snapshot contract

Every commit or build that incorporates collaborative edits must reference a consistent immutable source snapshot.

A snapshot should include:

- Project ID.
- Snapshot ID.
- File manifest.
- Content hashes.
- Collaboration checkpoint or version references.
- Creation timestamp.

A Git commit should record which snapshot it represents in application metadata. Do not rely solely on the commit message to maintain this relationship.

### 14.3 Repository operation lock

Use a per-repository operation coordinator for conflicting mutations such as:

- Stage and commit.
- Checkout.
- Merge and pull.
- Index modification.
- Repository initialization.
- Repository recovery.

The coordinator may use a database lease, a process-local lock for a single instance, or another design validated for the deployment topology.

A process-local mutex alone is insufficient if multiple API or worker replicas can mutate the same repository.

Read-only operations may run concurrently when safe, but they must tolerate repository changes occurring during inspection.

### 14.4 Snapshot isolation

Once a snapshot has been published, its contents must not change.

Compilation and Git operations should refer to that exact snapshot rather than repeatedly reading mutable editor buffers or live project files.

This prevents a build from compiling one version while a commit records another version unintentionally.

---

## 15. API contract

Use the versioned API base defined in `docs/API.md`.

Proposed routes:

| Method | Endpoint | Purpose |
|---|---|---|
| POST | `/projects/{project_id}/git/init` | Initialize repository |
| GET | `/projects/{project_id}/git/status` | Get working-tree status |
| GET | `/projects/{project_id}/git/diff` | Retrieve a diff |
| POST | `/projects/{project_id}/git/stage` | Stage selected paths |
| POST | `/projects/{project_id}/git/unstage` | Unstage selected paths |
| POST | `/projects/{project_id}/git/commit` | Create commit |
| GET | `/projects/{project_id}/git/commits` | List history |
| GET | `/projects/{project_id}/git/commits/{commit_id}` | Get commit details |
| GET | `/projects/{project_id}/git/branches` | List branches |
| POST | `/projects/{project_id}/git/branches` | Create branch |
| POST | `/projects/{project_id}/git/checkout` | Switch branch |
| GET | `/projects/{project_id}/git/remotes` | List remotes |
| POST | `/projects/{project_id}/git/remotes` | Add remote |
| PATCH | `/projects/{project_id}/git/remotes/{remote_id}` | Update remote |
| DELETE | `/projects/{project_id}/git/remotes/{remote_id}` | Remove remote |
| POST | `/projects/{project_id}/git/fetch` | Fetch remote |
| POST | `/projects/{project_id}/git/pull` | Pull changes |
| POST | `/projects/{project_id}/git/push` | Push changes |
| GET | `/projects/{project_id}/git/operations/{operation_id}` | Get operation status |
| POST | `/projects/{project_id}/git/operations/{operation_id}/cancel` | Request cancellation |

These routes are proposed contracts. Align them with the implemented API and avoid creating duplicate endpoints that perform the same operation differently.

### 15.1 Asynchronous operations

Operations with unpredictable duration should return a job or operation identifier.

Illustrative response:

```json
{
  "operation_id": "opaque-operation-id",
  "status": "QUEUED"
}
```

The client can poll the operation endpoint or subscribe to the application's supported job updates.

Use stable status values, including appropriate terminal success, failure, cancellation, and timeout states.

### 15.2 Idempotency

For mutation requests that may be retried after a network failure, support idempotency keys where appropriate.

A retry must not accidentally create duplicate commits or launch multiple conflicting operations.

Idempotency records must be scoped to the authenticated actor and intended operation.

### 15.3 Error responses

Use the common error envelope from `docs/API.md`.

Suggested stable error codes include:

- `GIT_NOT_INITIALIZED`
- `GIT_OPERATION_IN_PROGRESS`
- `GIT_DIRTY_WORKTREE`
- `GIT_CONFLICTS_DETECTED`
- `GIT_AUTHENTICATION_REQUIRED`
- `GIT_REMOTE_REJECTED`
- `GIT_NON_FAST_FORWARD`
- `GIT_INVALID_BRANCH_NAME`
- `GIT_UNSAFE_REMOTE`
- `GIT_SNAPSHOT_UNAVAILABLE`
- `GIT_COLLABORATION_UNSYNCHRONIZED`
- `GIT_REPOSITORY_CORRUPT`

Do not expose access tokens, private keys, full credential-bearing URLs, or unrestricted internal paths in error messages.

---

## 16. Frontend architecture

Suggested Svelte components:

```text
apps/web/src/lib/components/git/
├── GitPanel.svelte
├── GitStatusView.svelte
├── GitFileList.svelte
├── GitDiffViewer.svelte
├── GitStageControls.svelte
├── GitCommitDialog.svelte
├── GitHistoryView.svelte
├── GitCommitDetails.svelte
├── GitBranchSelector.svelte
├── GitRemoteDialog.svelte
├── GitOperationStatus.svelte
├── GitConflictResolver.svelte
└── GitEmptyState.svelte
```

Use existing project conventions if they differ.

### 16.1 Git panel

The Git panel should make the current repository state easy to understand.

Display:

- Current branch.
- Working-tree status.
- Staged and unstaged change counts.
- Recent commits.
- Current remote synchronization status.
- Ongoing Git operations.
- Actionable error messages.

### 16.2 Usability

- Explain technical terms when necessary.
- Confirm destructive operations.
- Disable conflicting actions while an operation is running.
- Preserve user selections when refreshing status if still valid.
- Show progress for long-running network operations.
- Make cancellation behavior explicit.
- Avoid treating an uninitialized repository as an error when initialization is expected.
- Provide clear empty states for projects without history or remotes.

### 16.3 State management

Keep Git server state separate from editor document state.

Invalidate or refresh Git status after successful mutations and source materialization. Do not infer authoritative repository status from the currently visible editor buffer.

---

## 17. Rust implementation requirements

### 17.1 Process execution

If invoking Git through the CLI:

- Use `std::process::Command` or an appropriate Tokio process API.
- Pass arguments as separate values.
- Never interpolate user input into a shell command.
- Avoid shell execution entirely where possible.
- Set a controlled working directory.
- Use a minimal, controlled environment.
- Bound execution time.
- Capture and bound stdout and stderr.
- Redact secrets.
- Terminate child processes safely on timeout or cancellation.

Do not expose a generic API such as:

```text
POST /git/execute
{
  "command": "arbitrary user-supplied command"
}
```

Expose typed application operations only.

### 17.2 Repository path validation

Resolve the repository path from trusted project metadata.

Validate all file paths as project-relative paths and reject:

- Absolute paths.
- Parent-directory traversal.
- Unexpected path separators or ambiguous normalization.
- Paths escaping the repository after canonicalization.
- Unsupported or dangerous path types.

Be mindful of symlinks and time-of-check/time-of-use races. Do not assume lexical path validation alone proves filesystem containment.

### 17.3 Environment control

Do not inherit an unrestricted host environment.

Explicitly control variables that can affect Git behavior, including:

- Git configuration overrides.
- External diff and merge tools.
- Pager settings.
- Credential helpers.
- SSH command settings.
- Hooks paths.
- Locale-sensitive output when parsing CLI responses.

Use stable machine-readable formats where available rather than parsing localized human output.

### 17.4 Git hooks

Do not execute arbitrary repository hooks as part of server-side operations.

Disable or constrain hooks for managed repositories unless a reviewed and isolated hook system is intentionally implemented.

### 17.5 Repository isolation

Each repository must be isolated by project authorization and filesystem permissions.

Never permit one project to reference another project's internal repository path.

Repository storage must not be writable by the compiler sandbox unless a specifically designed snapshot interface grants access to an immutable build input.

---

## 18. Database model

PostgreSQL should store Git-related application metadata, not duplicate Git's entire object database.

Suggested entities:

### `git_remotes`

- `id`
- `project_id`
- `name`
- `url`
- `credential_reference`
- `created_by`
- `created_at`
- `updated_at`

The URL must be sanitized when displayed or logged. Credential references must not contain secret values.

### `git_operations`

- `id`
- `project_id`
- `actor_user_id`
- `operation_type`
- `status`
- `idempotency_key`
- `source_snapshot_id`
- `target_remote_id`
- `target_branch`
- `result_commit_hash`
- `error_code`
- `started_at`
- `completed_at`

Add appropriate constraints and indexes, including project-scoped uniqueness for idempotency where applicable.

### `git_commit_snapshots`

An optional mapping table can associate Git commit hashes with ThoTeX source snapshot IDs.

This is useful when users need to trace which exact project snapshot produced a commit.

The final schema must align with `docs/DATABASE.md`. Do not create a second incompatible `git_operations` definition.

### 18.1 Git is authoritative for Git objects

Commit objects, trees, refs, and repository history remain in Git.

PostgreSQL stores operation status, ownership, application metadata, and cross-system references.

The application must be able to reconstruct derived Git information from the repository if metadata becomes stale, wherever practical.

---

## 19. Security and permissions

Use the authorization model in `docs/SECURITY.md`.

At minimum, distinguish:

- Permission to read repository status and history.
- Permission to modify the index.
- Permission to create commits.
- Permission to change branches.
- Permission to configure remotes.
- Permission to fetch, pull, and push.
- Permission to perform recovery or destructive operations.

Do not assume that project edit permission automatically implies permission to configure arbitrary outbound remotes or use shared credentials.

All operations must verify the project boundary and the actor's current permissions.

Audit security-sensitive operations such as:

- Remote changes.
- Pushes.
- Branch switches.
- Conflict resolution.
- Recovery actions.
- Credential association changes.

Do not log secret values or unnecessary source content.

---

## 20. Backup and recovery

Git provides history, but it is not a complete backup strategy for ThoTeX.

A project may contain uncommitted source files, collaboration updates, metadata, remote configuration, and build artifacts that are not represented by a Git commit.

Backup and recovery must cover:

- Git repositories.
- Current project files and snapshots.
- Collaboration persistence.
- Project and workspace metadata.
- Necessary credential references and encryption configuration.
- Any required object storage.

### 20.1 Repository recovery

If a repository becomes corrupt:

1. Prevent further mutating operations.
2. Record the repository health condition.
3. Preserve recoverable files and logs.
4. Attempt only validated diagnostic operations.
5. Restore from backup or rebuild a repository when possible.
6. Reconcile recovered Git state with project and collaboration metadata.
7. Verify access permissions and repository integrity before resuming operations.

Do not automatically run destructive repair commands on a user's repository.

---

## 21. Testing strategy

### Repository lifecycle

- Initialize a new repository.
- Handle repeated initialization safely.
- Detect an invalid repository.
- Preserve project files during initialization.
- Recover from a failed initialization.

### Status and diffs

- Detect staged, unstaged, untracked, renamed, and deleted files.
- Display correct diffs.
- Handle binary files and large diffs.
- Reject paths outside the repository.

### Commits and branches

- Commit staged content only.
- Preserve staging intent during snapshot materialization.
- List history accurately.
- Create and switch branches safely.
- Reject invalid branch names.
- Prevent destructive checkout with uncommitted changes.

### Remotes and networking

- Add, update, and remove remotes.
- Reject unsafe remote targets.
- Handle authentication failure.
- Handle timeouts and cancellation.
- Handle non-fast-forward pushes.
- Redact secrets from logs and responses.

### Merge conflicts

- Detect conflicts.
- Preserve recoverable state.
- Reject incomplete resolutions.
- Correctly update the Git index.
- Avoid automatic overwrite of active collaborative documents.

### Collaboration consistency

- Commit a known immutable source snapshot.
- Verify commit-to-snapshot mapping.
- Reject commits when the collaboration state is not safely synchronized.
- Prevent concurrent repository mutations from corrupting the workflow.
- Verify branch changes across connected clients.

### Reliability and security

- Test duplicate mutation requests.
- Test operation timeouts.
- Test service restarts during Git operations.
- Test concurrent API and worker access.
- Test authorization revocation.
- Test malicious path names and symlinks.
- Test oversized command output and hostile repository content.

---

## 22. Implementation roadmap

### Phase 0 — Validate repository execution

- Verify Git availability in the deployment environment.
- Validate controlled process execution.
- Define repository storage layout.
- Prove path isolation.
- Test structured status and diff parsing.
- Document the chosen Git CLI strategy.

### Phase 1 — Local Git MVP

Implement:

- Repository initialization.
- Status.
- Diff.
- Stage and unstage.
- Commit.
- History.
- Basic branch listing and creation.

Use local repositories only. Do not begin with remote credentials or complex merges.

### Phase 2 — Collaboration-safe operations

Implement:

- Snapshot-based commit workflow.
- Repository-level mutation coordination.
- Safe branch switching.
- Commit-to-snapshot mapping.
- Explicit handling of unsynchronized edits.

### Phase 3 — Remote operations

Implement:

- Remote configuration.
- URL validation.
- Fetch.
- Push.
- Pull with a documented merge policy.
- Operation status and cancellation.

### Phase 4 — Conflict handling

Implement:

- Conflict detection.
- Text conflict UI.
- Explicit resolution.
- Merge completion and abort.
- Recovery procedures.

### Phase 5 — Production hardening

Implement:

- Credential isolation.
- Network restrictions.
- Rate limits and quotas.
- Auditing.
- Repository health monitoring.
- Backup and recovery testing.
- Concurrent-operation tests.

---

## 23. Definition of Done

The initial Git integration is ready when:

- [ ] Users can initialize a repository without losing project files.
- [ ] Working-tree status and staged changes are accurately represented.
- [ ] Users can inspect diffs safely.
- [ ] Staging and unstaging operate on validated paths.
- [ ] Commits include the intended staged content.
- [ ] Commit history is available through the GUI.
- [ ] Basic branch operations are safe.
- [ ] Remote operations use validated URLs and protected credentials.
- [ ] Long-running operations report accurate status.
- [ ] Conflicts are explicit and recoverable.
- [ ] Git operations respect real-time collaboration state.
- [ ] Builds and commits can reference immutable source snapshots.
- [ ] Repository access is restricted to authorized users.
- [ ] Arbitrary shell execution is impossible through the public API.
- [ ] Failure and recovery tests pass.
- [ ] Documentation reflects the implemented behavior.

**Final instruction to the implementation agent:** Build Git integration as a typed, security-sensitive application service—not as a thin wrapper around arbitrary shell commands. Prioritize local Git workflows and immutable snapshot consistency before implementing remote synchronization. Never trade away a user's unsynchronized collaborative edits for convenience.
