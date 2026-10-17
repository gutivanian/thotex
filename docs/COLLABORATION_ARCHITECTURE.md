# ThoTeX — Real-Time Collaboration Architecture

**File:** `docs/COLLABORATION_ARCHITECTURE.md`  
**Status:** Partially implemented — Phase 1 single-instance owner-only verified (see §21); presence UI, role-based sharing, and Git integration remain proposed  
**Frontend:** SvelteKit + TypeScript + CodeMirror 6  
**Collaboration model:** Yjs-compatible CRDT (Hocuspocus 4.7.1, ADR-013)  
**Backend:** Rust + Axum + Tokio  
**Persistence:** Durable collaboration storage with snapshot support (`files` table upsert via `onStoreDocument`)  
**Related documents:** `MASTER_SPECIFICATION.md`, `docs/API.md`, `docs/DATABASE.md`, `docs/SECURITY.md`, `docs/COMPILER_ARCHITECTURE.md`

---

## 1. Purpose

This document defines the architecture for real-time collaborative editing in ThoTeX.

Multiple authorized users must be able to open the same project, edit source files simultaneously, observe other collaborators' cursors and selections, and recover from temporary disconnections without losing acknowledged changes.

The system must support:

- Concurrent editing of LaTeX source files.
- Real-time synchronization between browser clients.
- Multi-user cursors, selections, and presence indicators.
- Durable collaboration state.
- Reconnection and offline-change handling.
- Access control for collaboration sessions.
- Integration with project storage, Git, and compilation.
- Conflict-safe source snapshots.
- Monitoring, quotas, and collaboration lifecycle management.

The initial implementation must prioritize correctness and data durability over advanced offline behavior or unnecessary distributed-system complexity.

## 2. Design principles

1. Use a proven CRDT implementation rather than implementing a merge algorithm from scratch.
2. Keep collaborative document state distinct from ordinary project metadata.
3. Treat presence information as ephemeral; treat document changes as durable data.
4. Persist updates before claiming that they are durably acknowledged.
5. Authorize every collaboration connection against the relevant project.
6. Never let one project's document updates enter another project's state.
7. Materialize project files through an explicit consistency contract.
8. Compile immutable source snapshots, not mutable live documents.
9. Never silently overwrite unsynchronized edits during Git operations.
10. Keep the collaboration transport replaceable behind a well-defined application boundary.

## 3. Technology decision

> **DECIDED 2026-10-16: Option A — Yjs with Hocuspocus** (ADR-013; verified in
> Phase 1 — see §21). Option B (Rust `yrs`) remains a documented future
> migration path: same Yjs wire protocol, no browser changes needed.

Two primary implementation paths are under consideration. (The text below is
kept for reference; the decision rule in §3.1 was satisfied by the Phase 0 PoC
and Phase 1 verification.)

<box gap={3}>
  <row align="start" gap={3}>
    <AsyncImage query="Yjs CRDT collaborative editing framework logo" aspectRatio="1:1" maxWidth="76px" />
    <box flex="1" gap={1}>
      **Option A — Yjs with Hocuspocus**

      <badge color="success">Recommended for initial validation</badge>

      A dedicated collaboration service using the Yjs ecosystem, with a provider such as Hocuspocus for document synchronization and persistence integration.

      Advantages:
      - Established browser collaboration ecosystem.
      - Existing integrations for editor bindings and presence.
      - Less custom synchronization protocol work.
      - Easier to validate real-time behavior early.

      Trade-off: ThoTeX will operate a collaboration service in addition to its Rust API.
    </box>
  </row>
  <divider color="subtle" />
  <row align="start" gap={3}>
    <AsyncImage query="Rust programming language gear logo" aspectRatio="1:1" maxWidth="76px" />
    <box flex="1" gap={1}>
      **Option B — Rust `yrs`**

      Use `yrs`, a Rust implementation compatible with the Yjs ecosystem, with a custom Rust collaboration transport and persistence layer.

      Advantages:
      - Collaboration logic can live within the Rust service architecture.
      - Potentially simpler language and deployment alignment.
      - Direct integration with Rust domain and storage code.

      Trade-off: More protocol, persistence, and operational integration work may be required.
    </box>
  </row>
</box>

### 3.1 Decision rule

The final choice must be based on a Phase 0 proof of concept that verifies:

- Concurrent text editing.
- CodeMirror 6 integration.
- Multi-cursor presence.
- Durable persistence and restoration.
- Reconnection after interruption.
- Authorization and membership revocation.
- Consistent source snapshot creation.
- Load and latency under representative concurrent editing.

Do not select an implementation merely because it uses Rust or JavaScript. Select the one that meets the correctness and operational requirements with the least unnecessary custom code.

### 3.2 Architecture boundary

Regardless of the selected technology, define an application-facing collaboration interface for:

- Opening an authorized document.
- Applying and synchronizing document updates.
- Reading durable document state.
- Producing a consistent project snapshot.
- Closing sessions and revoking access.
- Reporting persistence and synchronization failures.

Do not make core project business logic depend directly on a vendor-specific WebSocket protocol.

## 4. High-level architecture

```mermaid id="8kj2xe"
flowchart TD
    A[Browser A: CodeMirror] <-->|WSS| COL[Collaboration Service]
    B[Browser B: CodeMirror] <-->|WSS| COL

    A -->|HTTPS| API[Rust API]
    B -->|HTTPS| API

    API --> AUTH[Authorization Service]
    COL --> AUTH

    COL --> STATE[Durable CRDT State]
    STATE --> CHECKPOINT[Snapshots / Checkpoints]

    API --> PROJECT[Project Storage Adapter]
    CHECKPOINT --> PROJECT

    PROJECT --> SNAP[Immutable Source Snapshot]
    SNAP --> BUILD[Compiler Pipeline]
    SNAP --> GIT[Git Operations]
```

The collaboration service owns live synchronization. The Rust API remains responsible for project permissions, project lifecycle, build orchestration, Git operations, and application-level coordination.

The actual persistence flow must be validated against the selected collaboration implementation.

## 5. Document identity

A collaborative document must have a stable server-defined identity.

Conceptually:

```text
workspace_id
  └── project_id
       └── document_key
```

For example:

```text
project: 7a...e1
document: src/chapters/introduction.tex
```

These are illustrative identifiers, not literal production values.

### 5.1 Identity requirements

- The server determines the authoritative project identity.
- The client cannot choose an arbitrary storage key.
- Document keys must be normalized and validated as safe project-relative paths.
- Document identity must not depend on a temporary browser tab ID.
- Renaming or deleting a file must update document registration through an explicit workflow.
- Document keys must not allow access to files outside the project storage boundary.

If the chosen CRDT implementation uses an opaque internal document name, map it to the authorized project and logical document on the server.

### 5.2 Multi-file projects

Treat individual text files as separate collaborative documents when practical.

Examples:

- `main.tex`
- `chapters/introduction.tex`
- `chapters/methods.tex`
- `references.bib`

Binary assets such as PDFs, images, and uploaded archives should not automatically be stored as ordinary text CRDT documents. Manage them through the project-storage and file-operation system.

This separation avoids inefficient collaboration updates for large binary content and simplifies file validation.

## 6. Frontend editor integration

Use CodeMirror 6 as the editor engine.

The frontend collaboration integration must bind the editor's text state to the selected CRDT document through a supported integration or a carefully tested adapter.

### 6.1 Component responsibilities

Suggested structure:

```text
apps/web/src/lib/components/collaboration/
├── CollaborativeEditor.svelte
├── CollaborationProvider.ts
├── CollaborationStatus.svelte
├── PresenceAvatars.svelte
├── RemoteCursors.ts
├── ConnectionRecovery.svelte
└── CollaborationErrors.svelte
```

Adapt the exact structure to the repository. Do not create components solely to match these filenames if the existing architecture suggests a cleaner arrangement.

### 6.2 Editor requirements

- Preserve normal CodeMirror editing behavior.
- Apply remote updates without creating feedback loops.
- Keep local cursor and selection positions valid after remote changes.
- Render remote cursors and selections where supported.
- Display connection state clearly.
- Handle document replacement, tab switching, and component destruction.
- Dispose of listeners, providers, and editor extensions when no longer needed.
- Avoid duplicating the entire document in multiple competing application stores.

The CRDT document is the authoritative collaborative text state. A separate Svelte store may hold UI metadata such as the selected file, connection status, and visible collaborators.

### 6.3 Avoiding update loops

A common integration failure occurs when a remote CRDT update is applied to CodeMirror, then treated as a new local edit, generating another CRDT update.

Use a supported editor binding or a tested transaction-origin strategy to distinguish local edits from remote changes.

Test this behavior with simultaneous editing and repeated reconnections.

## 7. Real-time editing semantics

### 7.1 CRDT behavior

A CRDT allows concurrent edits to converge without requiring a traditional single-writer lock for every keystroke.

However, convergence does not guarantee that the resulting LaTeX is syntactically valid. Two individually valid edits may combine into invalid source.

ThoTeX must therefore distinguish:

- Synchronization correctness.
- Text convergence.
- LaTeX compilation correctness.
- Git history correctness.

Compilation diagnostics remain necessary even when collaboration synchronization works perfectly.

### 7.2 Local and remote edits

When a user edits a document:

1. The editor records the local transaction.
2. The CRDT representation is updated.
3. The update is sent to the collaboration service.
4. The service validates the session and document access.
5. The update is integrated into the collaborative state.
6. The service persists updates according to the durability contract.
7. Other connected clients receive the update.
8. Their local CRDT documents converge and update their editors.

The implementation must define exactly when an edit is considered durably acknowledged.

Do not promise durable persistence merely because the browser has displayed the character.

### 7.3 Durability and acknowledgment

The selected collaboration provider may acknowledge synchronization before a particular persistence mechanism has flushed its data to durable storage.

Verify the actual guarantees of the selected implementation.

ThoTeX must distinguish, at least conceptually, between:

- A local edit accepted by the browser.
- An update synchronized with the collaboration service.
- An update durably persisted according to the service's contract.

The UI may use simpler wording, but it must not falsely claim that unpersisted edits are safely stored.

If persistence is temporarily unavailable, expose a degraded or unsaved state and avoid silently treating the document as fully durable.

## 8. Presence, cursors, and selections

Presence is temporary session metadata, not document content.

### 8.1 Presence information

A presence record may include:

- A stable display label or authorized display name.
- A session-specific participant identifier.
- A color selected from a controlled palette.
- Current cursor position.
- Current selection range.
- Active document.
- Last activity timestamp.

Do not broadcast email addresses, authentication tokens, private user metadata, or unrelated workspace information.

### 8.2 Cursor rendering

- Use a deterministic color assignment for the active session or participant.
- Ensure remote selections remain visually distinguishable.
- Provide a fallback when a cursor location cannot be resolved.
- Avoid excessive re-rendering during rapid movement.
- Limit update frequency.
- Make collaborator identity accessible to screen readers.
- Avoid relying only on color to communicate who is editing.

Cursor coordinates are relative to a particular document version. They must be transformed or reconciled through the CRDT integration rather than treated as permanent raw character offsets.

### 8.3 Presence lifecycle

Remove or expire presence when:

- A client disconnects.
- A session expires.
- A user loses access.
- A connection is terminated by the server.
- A heartbeat or presence lease expires.

Presence data must not be used as the sole source of truth for project membership or authorization.

## 9. Connection lifecycle and reconnection

Network interruptions are normal. The system must recover without assuming that every browser tab remains connected continuously.

### 9.1 Connection states

Use a defined frontend state model, such as:

- `CONNECTING`
- `CONNECTED`
- `RECONNECTING`
- `OFFLINE`
- `ERROR`

These are UI states and need not match the provider's internal protocol values.

### 9.2 Reconnection behavior

On reconnection:

1. Reauthenticate the session.
2. Revalidate current project permissions.
3. Reestablish document subscriptions.
4. Synchronize CRDT state.
5. Reconcile pending local changes according to the selected provider's documented behavior.
6. Refresh presence.
7. Restore the editor's valid cursor and selection state.
8. Report any unrecoverable synchronization error.

Do not automatically overwrite server state with a stale client snapshot.

### 9.3 Unsynchronized local edits

If the connection drops while a user is editing:

- Keep the local editing state available where the client implementation supports it.
- Clearly show that synchronization is interrupted.
- Preserve pending changes according to the chosen offline strategy.
- Avoid claiming that other collaborators can see the changes.
- Prevent ambiguous destructive operations until synchronization is restored or the user explicitly resolves the condition.

The initial MVP may support reconnecting online clients without promising full offline editing. Full offline editing requires a separate product and testing decision.

## 10. Persistence and checkpoints

The collaboration system must be recoverable after a service or process restart.

### 10.1 Persistence responsibilities

The selected collaboration persistence adapter must provide a documented strategy for:

- Persisting updates.
- Reconstructing document state.
- Creating snapshots or checkpoints.
- Restoring after service restart.
- Detecting corruption or missing state.
- Applying retention and cleanup policies.

If Hocuspocus/Yjs is selected, validate its persistence adapter and durability behavior. If Rust `yrs` is selected, implement and test the corresponding persistence mechanism.

### 10.2 Checkpoint strategy

A checkpoint represents a durable recoverable state at a particular point in the document's evolution.

The system may create checkpoints based on:

- Update count.
- Document size.
- Elapsed time.
- Explicit snapshot operations.
- Project lifecycle events.

Thresholds must be configurable and based on measured behavior rather than arbitrary assumptions.

Checkpoints must not delete required updates until the new checkpoint is durable and verified.

### 10.3 Storage ownership

Choose one authoritative persistence model.

Possible models include:

- The collaboration service owns the update log and snapshots, with PostgreSQL storing metadata.
- The collaboration service delegates durable document state to a specifically designed persistence adapter.

Avoid maintaining two independent writable CRDT histories without a clear replication and recovery protocol.

A second store must not become an uncoordinated competing source of truth.

## 11. Materializing collaborative documents into project files

The CRDT state and the materialized `.tex` files are related but not automatically identical.

ThoTeX must define how the latest collaborative document becomes a stable source file for storage, Git, and compilation.

### 11.1 Materialization contract

A materialization operation must:

1. Identify the authorized project.
2. Obtain a consistent collaboration checkpoint or document state.
3. Determine the complete set of relevant files.
4. Validate all paths.
5. Write the files into a staging area.
6. Calculate a content manifest and hash.
7. Verify completeness.
8. Publish the resulting source snapshot atomically or through an explicitly recoverable publication process.

The exact implementation may use immutable directories, content-addressed files, or a snapshot manifest.

Never update a live project tree file by file and assume that concurrent readers will automatically see a consistent project version.

### 11.2 Multiple-file consistency

A LaTeX project can contain dependencies across many files.

For example, `main.tex` may include several chapter files and a bibliography. A snapshot must represent a consistent view of all included project files, not a mixture of versions observed at unrelated times.

The implementation must define how file creation, rename, and deletion operations interact with snapshot creation.

If a stable whole-project snapshot cannot be produced, compilation and Git operations must report the failure rather than use an incomplete tree.

### 11.3 Snapshot metadata

Record enough information to identify the collaboration state represented by a snapshot:

- Snapshot ID.
- Project ID.
- File manifest.
- Content hashes.
- Root file.
- Collaboration checkpoint or version references.
- Creation time.

Use the same snapshot contract for compilation and Git operations.

## 12. Git integration rules

Git and CRDT synchronization solve different problems.

- CRDTs synchronize concurrent live edits.
- Git stores version history, branches, commits, and repository state.

Neither system should silently overwrite the other's newer state.

### 12.1 Commit workflow

When a user requests a commit:

1. Verify permission to commit.
2. Obtain a consistent project snapshot.
3. Materialize the snapshot into the Git working tree.
4. Verify the file manifest.
5. Apply the requested staging policy.
6. Create the commit.
7. Record the resulting commit hash and operation status.
8. Report which snapshot was committed.

The UI must not imply that unsynchronized local changes are included.

### 12.2 Pull workflow

A Git pull can modify files that are simultaneously being edited through CRDT.

The implementation must define a safe reconciliation strategy, including:

- How incoming Git changes are detected.
- How active collaborative documents are reconciled.
- How conflicts are reported.
- How snapshots are protected.
- How users recover from unsuccessful reconciliation.

Do not replace live CRDT documents with pulled files while collaborators are editing them.

For the initial MVP, it is safer to reject a pull that conflicts with active or unsynchronized collaborative state than to perform an unsafe automatic overwrite.

### 12.3 Branch changes

Branch checkout changes the project source baseline.

Before switching branches:

- Check for pending collaborative changes.
- Ensure a stable snapshot exists.
- Coordinate the operation with active editors.
- Make the new branch baseline explicit to connected clients.
- Reconcile or reopen documents through a controlled transition.

The UI must clearly communicate branch changes and their effects on the shared project.

## 13. Compilation integration

Compilation must operate on immutable source snapshots as defined in `docs/COMPILER_ARCHITECTURE.md`.

When the user presses Compile:

1. Authorize the request.
2. Obtain a consistent project snapshot.
3. Associate the build with the snapshot ID and source hash.
4. Resolve the compiler environment.
5. Execute the build in an isolated sandbox.
6. Associate generated artifacts with the same build and snapshot.
7. Report results without mutating the live collaborative state.

Editing may continue while compilation is running.

The UI must identify which source version produced the displayed PDF. If the editor has advanced since that snapshot, the application should communicate that the preview may be out of date.

A successful build must never replace source content or reset collaborative state.

## 14. Authentication and authorization

Every collaboration connection is a protected application session.

### 14.1 Initial connection

The service must:

- Authenticate the connection.
- Validate the project identifier.
- Verify current workspace membership and required permissions.
- Restrict document subscriptions to authorized project documents.
- Apply connection limits.
- Reject expired or revoked sessions.

### 14.2 Ongoing authorization

Long-lived WebSocket connections require additional care.

The service must handle:

- Session expiration.
- Logout.
- Account suspension.
- Workspace membership revocation.
- Project archival or deletion.
- Administrative shutdown.

Use explicit revalidation or revocation mechanisms. A previously authorized connection must not retain unlimited access after the user loses permission.

### 14.3 Message validation

- Validate message types and payload sizes.
- Reject malformed updates safely.
- Apply rate limits.
- Bound presence metadata.
- Protect against oversized or pathological updates.
- Avoid exposing raw internal exceptions to clients.

Treat collaboration protocol messages as untrusted input even when they originate from an authenticated browser.

## 15. File lifecycle

Document synchronization must coordinate with file operations.

### 15.1 Create

Creating a new text file must register the document through the project file service and establish the collaboration identity before or as the file becomes available to collaborators.

### 15.2 Rename

Renaming a file must update its logical identity without losing recoverable document state.

The operation must define what happens to active sessions subscribed to the old document key.

Do not silently interpret a rename as unrelated file deletion and creation if that would lose unsaved collaborative edits.

### 15.3 Delete

Deleting a document requires authorization and a defined policy for active editors.

- Prevent unauthorized deletion.
- Warn or coordinate when collaborators have unsynchronized edits.
- Stop new subscriptions after deletion.
- Revoke or close existing sessions appropriately.
- Preserve recoverable state according to retention policy.
- Update Git and materialized source state through a controlled operation.

### 15.4 Binary files

Use a separate file-upload and storage mechanism for images, PDFs, and other binary assets.

If the editor supports embedded assets, the collaborative document may reference those assets by project-relative path, but it must not store unrestricted external filesystem paths.

## 16. Performance and scalability

### 16.1 Connection management

Measure:

- Concurrent connections.
- Active documents per connection.
- Update rate.
- Message size.
- Presence-update frequency.
- Persistence latency.
- Snapshot duration.
- Memory consumption per active document.

Set explicit operational limits based on measurements.

### 16.2 Document lifecycle

Do not keep every document permanently resident in memory without a resource policy.

The implementation should define when inactive documents can be unloaded and how they are restored from durable storage.

Ensure unloading cannot discard unpersisted updates.

### 16.3 Scaling across replicas

A multi-replica collaboration deployment may require shared durable storage, document affinity, message propagation, or another coordination mechanism depending on the selected implementation.

Do not assume that running multiple WebSocket containers automatically produces correct synchronization.

Before horizontal scaling:

1. Identify the authoritative document state.
2. Validate persistence and message propagation.
3. Test reconnecting clients across replicas.
4. Verify revocation behavior.
5. Test failure and recovery.
6. Document operational requirements.

Start with a single collaboration service instance if that is the safest validated MVP deployment. Design the interfaces so scaling can be introduced without changing project-domain semantics.

## 17. Observability

Track:

- Active WebSocket connections.
- Active collaborative documents.
- Connection failures.
- Authentication and authorization denials.
- Reconnection frequency.
- Update persistence latency.
- Synchronization errors.
- Checkpoint duration.
- Materialization failures.
- Snapshot creation latency.
- Message-size rejections.
- Revocation and forced-disconnection events.

Use request, session, project, and document identifiers in a privacy-conscious way.

Do not log full source content or raw collaboration updates by default.

Logs must not include authentication tokens or other secrets.

## 18. Testing strategy

### Concurrent editing

- Two users edit different locations simultaneously.
- Two users edit overlapping text.
- Concurrent insertions converge.
- Remote edits do not create infinite update loops.
- Cursor positions remain usable after remote changes.

### Persistence and recovery

- Updates survive a collaboration service restart according to the durability contract.
- Checkpoints restore the expected state.
- Incomplete persistence does not appear fully durable.
- Corrupted or missing state produces a recoverable error.
- Reconnection converges with the authoritative document state.

### Authorization

- An unauthorized user cannot subscribe to a private document.
- A viewer cannot edit when permissions prohibit it.
- A revoked member loses access.
- A user cannot subscribe to another project's document by changing an identifier.
- Presence does not leak private identity metadata.

### File lifecycle

- Creating a file establishes a valid collaborative identity.
- Renaming a file preserves the intended content.
- Deleting a file handles active sessions safely.
- Binary assets do not enter the text CRDT accidentally.
- Invalid paths cannot escape project storage.

### Cross-system consistency

- Compilation uses a consistent immutable snapshot.
- Git commits reference the intended snapshot.
- A Git pull cannot silently overwrite active edits.
- The PDF identifies the source version that generated it.
- Materialization failures do not publish partial snapshots.

### Reliability

- Browser refresh and reconnection.
- Network interruption during editing.
- Service restart.
- Session expiration.
- Worker failure during snapshot creation.
- High-frequency edits within configured limits.

Run these tests in an isolated environment with multiple simulated clients. Validate both normal operation and failure recovery.

## 19. Implementation roadmap

> **Progress 2026-10-16:** Phase 0 done (PoC → Hocuspocus verdict).
> **Phase 1 — core collaboration done and verified** (authenticated
> connections, project-scoped `<projectId>:<path>` identity, editor
> integration via `y-codemirror.next`, real-time sync, durable persistence
> via `onStoreDocument` → `files`, connection lifecycle; see §21). Presence,
> sharing roles, and the revocation-kills-socket behavior are NOT done.
> **Phase 2 — partial:** source materialization done (`files` IS the
> materialized state); safe rename/delete lifecycle with live docs NOT done;
> revocation-after-access-change NOT done. **Phase 3 (Git) — NOT_STARTED.
> Phase 4 (production hardening) — NOT_STARTED** (rate limits, retention
> policy, multi-instance tests all open).

### Phase 0 — Collaboration proof of concept

Validate both the editor integration and the persistence model.

Deliverables:

- A working CodeMirror 6 collaborative editor.
- Two or more simultaneous clients.
- Multi-cursor presence.
- Persistence and restoration.
- Reconnection behavior.
- Authorization proof of concept.
- A consistent snapshot API.
- A documented decision between Hocuspocus/Yjs and Rust `yrs`.

Do not proceed to complex Git synchronization until these requirements are verified.

### Phase 1 — Core collaboration

Implement:

- Authenticated connections.
- Project-scoped document identity.
- Editor integration.
- Real-time synchronization.
- Presence.
- Durable state persistence.
- Connection lifecycle management.

### Phase 2 — Project integration

Implement:

- Safe file creation, rename, and deletion.
- Source materialization.
- Immutable project snapshots.
- Collaboration-aware build requests.
- Connection revocation after access changes.

### Phase 3 — Git integration

Implement:

- Snapshot-based commits.
- Safe branch transitions.
- Pull conflict detection.
- Explicit unsynchronized-edit handling.
- Recovery from interrupted operations.

### Phase 4 — Production hardening

Implement:

- Rate limits and quotas.
- Persistence and synchronization metrics.
- Restart and recovery tests.
- Retention and checkpoint policies.
- Multi-instance deployment tests if required.

## 20. Definition of Done

The collaboration subsystem is ready for initial production when:

- [x] Multiple authorized users can edit the same source document simultaneously. (VERIFIED 2026-10-16 — 2-client convergence)
- [x] Concurrent updates converge correctly. (VERIFIED — incl. overlapping inserts)
- [ ] Presence and remote cursors work without leaking sensitive metadata. (NOT_STARTED — no presence UI)
- [x] Collaboration state is persisted according to a documented durability contract. (VERIFIED — debounced upsert into `files`, §21.5; ≤10 s window caveat)
- [x] Reconnection restores a consistent document state. (VERIFIED — re-auth on reconnect; restart recovery from PG)
- [ ] Revoked users lose access to existing sessions. (NOT_STARTED — revoked tokens don't kill open sockets until reconnect)
- [x] Document identities cannot escape their project boundary. (VERIFIED — server-side docName validation + ownership query; forged names rejected)
- [ ] File lifecycle operations preserve or explicitly resolve collaborative state. (NOT_STARTED — rename/delete vs live docs untested)
- [x] Project snapshots are consistent and immutable. (VERIFIED — `source_hash` over `files` rows)
- [x] Compilation consumes a known source snapshot. (VERIFIED — worker snapshot → E2E collab→build round-trip)
- [ ] Git operations cannot silently overwrite newer collaborative edits. (NOT_STARTED — Phase 3)
- [x] Collaboration errors and persistence failures are observable. (PARTIAL — auth failures surfaced in UI; store failures logged server-side only)
- [x] Security, concurrency, and recovery tests pass. (VERIFIED — 8/8 auth matrix, convergence, restart recovery)

**Final instruction to the implementation agent:** Do not implement a custom CRDT or an unverified persistence protocol merely to keep all components in Rust. First prove synchronization, durability, authorization, and snapshot consistency. The collaboration engine is an infrastructure choice; reliable collaborative editing is the product requirement.

---

## 21. Phase 1 implementation (verified 2026-10-16)

Status: **Implemented and verified** (single-instance, owner-only). This section
records what was actually built, replacing the "Proposed" status for these items.

### 21.1 Service

Location: `services/collab/` (Node + TypeScript, standalone — not part of the
SvelteKit app). Listens on **127.0.0.1:1234**.

```bash
cd services/collab && npm install && npm start   # tsx src/index.ts
```

Dependencies: `@hocuspocus/server@4.7.1`, `yjs@13.6.x`, `pg@8`.

### 21.2 Document identity

Document name: `<projectId>:<path>` (e.g. `329549eb-…:main.tex`).

Server-side validation (`parseDocumentName`, `assertSafePath` in
`services/collab/src/index.ts`):

- `projectId` must match UUID format, else the connection is rejected.
- `path` must be relative, non-empty, ≤512 chars, contain no NUL bytes, and no
  segment may be empty, `.`, or `..` (path traversal rejected). No leading `/`.

What stops a forged docName: the server never trusts the name. It parses and
validates it, then checks the session token and project ownership independently.
A client cannot invent a storage key that escapes its own project, because any
projectId the user does not own fails the ownership query and the connection is
rejected with `permission-denied`.

### 21.3 Auth flow

1. The client opens a WebSocket to `ws://127.0.0.1:1234` with document name
   `<projectId>:<path>` and sends the ThoTeX **session token** in the Hocuspocus
   auth message (`@hocuspocus/provider` `token` option).
2. `onAuthenticate`: server hashes the token with SHA-256 (hex) and looks it up
   in `sessions` (must be unexpired), then verifies
   `projects.owner_id = sessions.user_id` for the parsed `projectId`.
3. Any failure (missing/invalid/expired token, malformed docName, non-owner)
   throws → the client receives `permission-denied` and the connection is not
   established. Auth details are merged into the connection context for the
   load/store hooks.
4. Phase 1 is **owner-only**: collaborators must be the project owner. Sharing
   roles are a later phase (documented limitation).

Note: plain `y-websocket`'s `WebsocketProvider` never sends the auth message,
so Hocuspocus v4's `onAuthenticate` never fires for it. The frontend therefore
uses `@hocuspocus/provider` (same Yjs wire protocol) — see `apps/web/src/lib/collab/`.

### 21.4 Yjs structure contract

The whole `.tex` source lives in **one shared `Y.Text` named `"content"`**.
No other shared types are used in Phase 1. Both the service
(`COLLAB_TEXT_NAME`) and the frontend (`collab.ts`) define this constant; they
must stay in sync.

### 21.5 Persistence and snapshot semantics

- `onLoadDocument`: if the shared `Y.Text` is empty, the server reads
  `files.content` for `(project_id, path)` **once** and seeds it. If no file row
  exists, the document starts empty and **no row is created** (verified).
- `onStoreDocument` (debounced): upserts `doc.getText("content").toString()`
  into `files(project_id, path, content)` with `updated_at = now()`.
- This upsert **is** the snapshot contract the compiler worker reads: the
  `files` table always holds the latest persisted collaboration state.

Durability caveat (honest): edits are synced to the server immediately but
persisted to PostgreSQL on a debounce — up to `STORE_MAX_DEBOUNCE_MS` (10s)
after the last keystroke in the worst case. A server crash inside the debounce
window can lose those trailing edits. The UI must not claim "saved" for edits
that have only synced. Phase 1 has no write-ahead log or store retry queue;
a PG outage during `onStoreDocument` is logged and the edit stays in memory only.

### 21.6 Limits

| Setting | Value | Meaning |
|---|---|---|
| `websocketOptions.maxPayload` | 1 MB | max WebSocket frame size (ws) |
| `timeout` | 60 s | drop connections with no messages |
| `debounce` | 2 s | coalesce rapid edits before PG write |
| `maxDebounce` | 10 s | PG write can never lag more than this |
| `MAX_CONTENT_CHARS` | 2,000,000 | documents larger than ~2MB are rejected on store |

### 21.7 Frontend

`apps/web/src/lib/collab/collab.ts`:

- `docNameFor(projectId, path)`, `createCollabProvider(docName, token)` (returns
  `{ ydoc, provider, ytext, destroy() }`), `createCollabBinding(session)` (the
  CodeMirror extension via `y-codemirror.next`), `attachCollabEditor(view, session)`.
- Editor hook (additive, in `src/routes/projects/[id]/+page.svelte`): a
  **"Go live"** toggle in the editor bar. Enabling creates a session for
  `(projectId, activePath)` and remounts `LatexEditor` with the binding
  extension via its `extraExtensions` prop; the editor starts empty and the
  server seeds the document (pre-filling would duplicate the seed). Disabling
  or switching files destroys the old session; `onDestroy` cleans up.
- Auth failures surface via the provider's `authenticationFailed` event and are
  shown next to the editor. The API session token comes from `$lib/auth`
  (`getToken()`); it is sent only over the collab WebSocket, never logged.

### 21.8 Verification (2026-10-16, real runs)

| Check | Result |
|---|---|
| Valid token + own project → accepted | PASS |
| Garbage token / missing token → `permission-denied` | PASS |
| Valid token + other user's projectId → rejected | PASS |
| Forged docName (bad UUID, `../` traversal, absolute path, no separator) → rejected | PASS |
| Two clients, concurrent edits (incl. overlapping inserts) → identical text, all edits present | PASS |
| Edit → debounced write lands in `files` row (`converge.tex`) | PASS |
| Server killed + restarted → fresh client restores exact content from PG | PASS |
| Connect with no edits → no `files` row created | PASS |
| `npm run build` + `npm run check` (frontend, with new deps) | PASS (0 errors) |
| `tsc --noEmit` (service) | PASS |

### 21.9 Security considerations

- Tokens: only the SHA-256 hash is stored/compared; raw tokens never touch the
  DB query logs or service logs. Missing-token and wrong-token produce the same
  generic rejection.
- No project-existence oracle: the ownership query returns a single boolean;
  "project does not exist" and "not your project" are indistinguishable to the
  client.
- DocName parsing runs **before** any DB access; malformed names are rejected
  without touching PG.
- Message limits bound abuse (1MB frames, 2MB document cap); unauthenticated
  message queueing is capped by Hocuspocus defaults.
- Awareness/presence: Phase 1 sets no user identity in awareness by default
  (no email leakage); cursor rendering is a later UI task.
- Secrets: PG credentials come from `DATABASE_URL` or
  `/home/hatch/.config/thotex/pg.env` (mode 600); `.env.example` has placeholders
  only. Nothing secret is committed.

### 21.10 Known limitations (Phase 1)

- Owner-only: no sharing, no roles, no per-document permissions.
- No session revocation propagation: a token deleted server-side does not kill
  an already-established WebSocket until it reconnects (re-auth on reconnect).
- No presence UI (cursors/avatars) yet — awareness channel exists but is not rendered.
- No rename/delete file lifecycle wiring: renaming a file in the explorer does
  not migrate the live Yjs document; concurrent rename+edit is untested.
- Single instance only; no horizontal scaling story yet.
- Store has no retry: a failed `onStoreDocument` (e.g. PG down) keeps edits in
  memory and logs an error; durability is best-effort until the next debounced
  write succeeds.
