# ThoTeX — Frontend Architecture

**File:** `docs/FRONTEND_ARCHITECTURE.md`  
**Status:** Partially implemented — routes, API client, editor, build workflow, PDF preview, and collab toggle verified in Phases 0–1 (see §24 progress); Git GUI, package manager, presence UI, tabs, resizable panels remain proposed  
**Framework:** SvelteKit + TypeScript  
**Editor:** CodeMirror 6  
**PDF rendering:** PDF.js  
**API:** Rust + Axum  
**Collaboration:** Hocuspocus/Yjs provider (ADR-013)  
**Related documents:** `MASTER_SPECIFICATION.md`, `AGENTS.md`, `README.md`, `docs/API.md`, `docs/COLLABORATION_ARCHITECTURE.md`, `docs/GIT_INTEGRATION.md`, `docs/COMPILER_ARCHITECTURE.md`, `docs/SECURITY.md`

---

## 1. Purpose

This document defines the frontend architecture for ThoTeX.

ThoTeX is a browser-based LaTeX editor with real-time collaboration, XeLaTeX compilation, PDF preview, Git integration, and a graphical package manager.

The frontend must remain understandable and maintainable as these features grow.

This architecture establishes:

- Application routes and layouts.
- Page-level and feature-level component boundaries.
- State-management rules.
- API communication patterns.
- CodeMirror integration.
- PDF.js integration.
- Real-time collaboration integration.
- Git and package-manager interfaces.
- Loading, error, and connection states.
- Accessibility and responsive behavior.
- Testing and implementation order.

The architecture is a proposed design. The implementation agent must inspect the existing repository and validate compatibility before introducing or upgrading dependencies.

## 2. Core principles

1. Use SvelteKit's routing and layout conventions.
2. Use TypeScript for application and API contracts.
3. Keep route components thin.
4. Separate domain state, server state, and temporary UI state.
5. Keep CodeMirror and PDF.js behind feature-specific components.
6. Treat the Rust API as the authoritative source for persisted application data.
7. Treat collaboration state as distinct from ordinary API query state.
8. Avoid unnecessary global state.
9. Do not place secrets in browser storage.
10. Ensure all editor-related resources are cleaned up when components are destroyed.
11. Support loading, empty, offline, error, and permission-denied states.
12. Prefer accessible, keyboard-friendly interactions.

## 3. Technology stack

| Concern | Proposed technology |
|---|---|
| Application framework | SvelteKit |
| Language | TypeScript |
| Styling | Tailwind CSS or the existing project styling system |
| Editor | CodeMirror 6 |
| PDF rendering | PDF.js |
| HTTP | Native `fetch` through a typed API client |
| Real-time editing | Selected Yjs-compatible provider |
| Schema validation | A lightweight schema-validation library where useful |
| Unit testing | Vitest |
| Component testing | Svelte-compatible testing tools |
| Browser testing | Playwright |

Do not introduce every proposed dependency at once. Use the minimum set required for the active implementation phase.

If the repository already contains a suitable dependency or established convention, preserve it unless there is a documented reason to change it.

## 4. Application structure

Suggested structure:

```text
apps/web/
├── src/
│   ├── app.html
│   ├── hooks.client.ts
│   ├── hooks.server.ts
│   ├── lib/
│   │   ├── api/
│   │   │   ├── client.ts
│   │   │   ├── errors.ts
│   │   │   ├── auth.ts
│   │   │   ├── projects.ts
│   │   │   ├── files.ts
│   │   │   ├── builds.ts
│   │   │   ├── git.ts
│   │   │   └── packages.ts
│   │   ├── components/
│   │   │   ├── layout/
│   │   │   ├── editor/
│   │   │   ├── pdf/
│   │   │   ├── collaboration/
│   │   │   ├── git/
│   │   │   └── packages/
│   │   │   └── shared/
│   │   ├── features/
│   │   │   ├── auth/
│   │   │   ├── projects/
│   │   │   ├── editor/
│   │   │   ├── compilation/
│   │   │   ├── collaboration/
│   │   │   ├── git/
│   │   │   └── package-manager/
│   │   ├── stores/
│   │   │   ├── app-ui.svelte.ts
│   │   │   └── notifications.svelte.ts
│   │   ├── types/
│   │   └── utils/
│   └── routes/
│       ├── +layout.svelte
│       ├── +error.svelte
│       ├── (public)/
│       │   ├── login/
│       │   └── register/
│       └── (app)/
│           ├── +layout.svelte
│           ├── dashboard/
│           ├── workspaces/
│           ├── projects/
│           │   └── [projectId]/
│           │       ├── +layout.svelte
│           │       ├── +page.svelte
│           │       ├── history/
│           │       └── settings/
│           └── account/
├── static/
├── package.json
├── svelte.config.js
├── tsconfig.json
└── vite.config.ts
```

This structure is illustrative. SvelteKit route groups such as `(public)` and `(app)` organize layouts without adding those group names to public URLs.

Do not create empty folders for every future feature. Introduce feature modules when their responsibilities become concrete.

## 5. Routing and page responsibilities

### 5.1 Public routes

Public routes may include:

- `/login`
- `/register`
- Password recovery routes, if supported.
- Public landing page, if the product requires one.

Public routes must not accidentally load private project data.

### 5.2 Authenticated application routes

Suggested routes:

- `/dashboard`
- `/workspaces`
- `/workspaces/[workspaceId]`
- `/projects/[projectId]`
- `/projects/[projectId]/history`
- `/projects/[projectId]/settings`
- `/account`

The exact route structure may evolve, but it must provide stable navigation and deep links.

### 5.3 Project editor route

The project editor is the primary application surface.

It coordinates the following features:

- Project and file navigation.
- Code editor.
- Real-time collaboration.
- Compilation controls.
- PDF preview.
- Build diagnostics.
- Git panel.
- Package manager.
- Project settings.

The page component should orchestrate feature components rather than implement editor logic, Git commands, and collaboration protocols directly.

## 6. Editor workspace layout

The main editor should support a multi-panel workspace.

```text
┌───────────────────────────────────────────────────────────┐
│ ThoTeX │ Project │ Branch │ Collaborators │ Compile │ Menu│
├────────────┬──────────────────────────┬───────────────────┤
│            │                          │                   │
│ File       │ CodeMirror Editor        │ PDF Preview       │
│ Explorer   │                          │                   │
│            │                          │                   │
│            │                          │                   │
├────────────┴──────────────────────────┴───────────────────┤
│ Problems / Build Logs / Git / Package Manager              │
├───────────────────────────────────────────────────────────┤
│ Connection Status │ Build Status │ Cursor / Line / Column  │
└───────────────────────────────────────────────────────────┘
```

This is a logical layout, not a requirement to render every panel simultaneously.

### 6.1 Layout requirements

- Resizable panels.
- A collapsible file explorer.
- A resizable editor and PDF preview.
- A collapsible bottom panel.
- A visible compile action.

### 6.2 Implemented workspace (UI redesign, 2026-10-19)

The editor follows Overleaf's workspace model, styled with the Carmine
"studio" palette:

- **Top bar** — brand mark, `File / Edit / Insert / View / Format / Help`
  menubar, project title with save state, *Go live* (collaboration), Layout
  menu, account menu.
- **Icon rail** — File tree, Project search, Compile history; Shortcuts and
  Settings at the bottom.
- **Side panel** (resizable) — file tree with per-row menu (rename, duplicate,
  set as main document, delete) above the file outline; or project search; or
  compile history.
- **Editor pane** — open-file tabs, formatting toolbar, CodeMirror, status bar
  (line/column, path, live indicator).
- **PDF pane** (resizable) — Recompile split button (auto compile, stop, main
  document), logs toggle with error/warning badge, download, page navigation,
  zoom (fit width / fit page / fixed), dark-preview toggle. The logs view
  parses the XeLaTeX log into errors / warnings / info with jump-to-line.
- **Phones (< 900 px)** — one pane at a time via a bottom tab bar
  (Files / Editor / PDF); the menubar and rail are hidden and toolbar groups
  collapse with container queries.

Design tokens live in `src/app.css` as `--c-*` custom properties (light by
default, dark via `data-theme="dark"` or the OS preference when the theme is
"system"). Components never use colour literals. Type: Fraunces (display),
Geist (UI), Geist Mono (code), self-hosted through `@fontsource-variable`.

Per-viewer preferences (theme, editor settings, layout, panel sizes) are
stored in `localStorage` (`src/lib/prefs.svelte.ts`); they are UI state, not
project data.

Collaboration features (added the same day, backed by migration 003):

- **Share** (top bar) — invite by email as editor/viewer, link sharing,
  leave/remove. Viewers get a read-only editor and file tree.
- **Review** (rail) — comment threads on selected text, highlighted in the
  editor; reply, resolve/reopen, delete.
- **Chat** (rail) — project chat, polled every 4 s while open (20 s otherwise,
  for the unread badge).
- **History** (rail) — versions per file or project; diff against the current
  file or the previous version; labels; restore.
- **Binary files** — images/PDFs upload as bytes, preview in the editor pane,
  and are copied into every compile.
- **Live by default for shared projects** — projects with more than one member
  open in real-time (Yjs) mode; outside live mode, saves carry the file's
  `updated_at` and a collaborator's newer save produces a conflict dialog
  instead of being overwritten.

- Current project and branch indicators.
- Collaboration connection status.
- Build status and error access.
- Keyboard navigation.
- Sensible defaults for smaller screens.

Panel dimensions and visibility are UI preferences, not authoritative project data.

### 6.2 Responsive behavior

On smaller screens:

- Prefer a single primary panel at a time.
- Make the file explorer and bottom panel collapsible.
- Provide an explicit switch between source and PDF preview.
- Avoid forcing a three-column desktop layout into a narrow viewport.
- Preserve access to compilation and collaboration status.

The initial MVP should prioritize a good desktop experience while retaining usable mobile navigation and status visibility.

## 7. Component boundaries

### 7.1 Layout components

Examples:

- `AppShell`
- `TopBar`
- `ProjectSidebar`
- `WorkspaceLayout`
- `ResizablePanel`
- `BottomPanel`
- `StatusBar`
- `CommandMenu`
- `ModalHost`
- `ToastContainer`

These components provide shared layout and interaction patterns.

They must not own project-specific business rules.

### 7.2 Editor components

Suggested responsibilities:

**`CodeEditor.svelte`**

- Mount and destroy CodeMirror.
- Configure editor extensions.
- Report editor-level events.
- Integrate with the collaboration adapter.

**`EditorToolbar.svelte`**

- Display document-level actions.
- Trigger supported editor commands.

**`FileExplorer.svelte`**

- Display the project file tree.
- Support selection and permitted file operations.
- Request confirmation for destructive actions.

**`EditorStatusBar.svelte`**

- Show line, column, selection, and document-related status.

Keep the editor's text model inside the CodeMirror and collaboration integration. Do not continuously copy the entire document into a global Svelte store for each keystroke.

### 7.3 PDF components

Suggested components:

- `PdfViewer.svelte`
- `PdfToolbar.svelte`
- `PdfPage.svelte`
- `PdfSearch.svelte`
- `PdfNavigation.svelte`
- `PdfLoadingState.svelte`

The PDF viewer must handle:

- Loading and rendering.
- Page navigation.
- Zoom.
- Search where supported.
- Download.
- Rendering errors.
- Outdated preview status.
- Source-to-PDF navigation where SyncTeX is available.

### 7.4 Git components

Follow `docs/GIT_INTEGRATION.md`.

The frontend must not execute Git directly. It calls typed Rust API operations and displays the resulting repository state.

### 7.5 Package-manager components

Suggested components:

- `PackageManagerPanel.svelte`
- `PackageSearch.svelte`
- `PackageDetails.svelte`
- `PackageEnvironmentSelector.svelte`
- `PackageOperationStatus.svelte`

Package installation must be presented as an asynchronous operation with explicit success, failure, and environment information.

Do not imply that installing a package globally or in a project environment has the same effect unless the backend actually implements that behavior.

## 8. State management

ThoTeX has several different categories of state. They should not all be stored in one global object.

### 8.1 State categories

| State | Recommended owner |
|---|---|
| Authenticated user and session status | Auth feature/server session |
| Workspace and project metadata | API-backed feature state |
| File tree | Project/file feature |
| Active file selection | Editor workspace |
| Live source text | CodeMirror + CRDT document |
| Remote cursors and presence | Collaboration provider |
| Build job status | Compilation feature |
| PDF document/render state | PDF viewer |
| Git status and history | Git feature/API |
| Package operation state | Package-manager feature |
| Panel sizes and visibility | UI preference state |
| Toasts and temporary dialogs | UI state |

### 8.2 State ownership rules

- Persisted application data comes from the backend.
- The CRDT is authoritative for collaborative text synchronization.
- CodeMirror is responsible for interactive editor behavior.
- The Git service is authoritative for Git state.
- Build records are authoritative for compilation status.
- The PDF viewer owns its rendering lifecycle.
- Temporary UI state should remain local when possible.

Avoid creating multiple writable sources of truth for the same data.

### 8.3 Svelte reactivity

Use the reactivity conventions appropriate to the installed Svelte version.

If the project uses Svelte 5 runes, follow a consistent pattern for `$state`, `$derived`, and component props. If the repository uses an earlier supported version, do not mix incompatible patterns.

Keep shared state narrowly scoped. Prefer a feature-level controller or context over an application-wide store for data used by only one project editor.

### 8.4 Avoid overengineering

Do not introduce a global state-management library merely because the application has many features.

Use the smallest approach that supports clear ownership, testability, and lifecycle management.

## 9. API client

All frontend HTTP calls should pass through a typed API client.

Suggested interface:

```ts
export interface ApiError {
  code: string;
  message: string;
  requestId?: string;
  details?: unknown;
}

export class ApiClient {
  // Implementation depends on the project's
  // authentication and error-handling strategy.
}
```

This is an illustrative type definition, not a complete implementation.

### 9.1 API client responsibilities

- Resolve the configured API base URL.
- Attach authentication through the selected session mechanism.
- Serialize requests and parse responses.
- Handle JSON and binary responses correctly.
- Normalize error responses.
- Support cancellation through `AbortSignal`.
- Preserve request IDs when available.
- Avoid leaking secrets in logs.
- Handle expired sessions consistently.

### 9.2 Error handling

Map backend errors to meaningful UI behavior.

Examples:

- `401`: prompt for authentication or renew the session if supported.
- `403`: explain that access is denied.
- `404`: show a missing resource state.
- `409`: explain a state or concurrency conflict.
- `429`: communicate rate limiting.
- `5xx`: display a recoverable server error.

Do not expose stack traces or internal server details.

### 9.3 API contract source

Use `docs/API.md` as the initial contract.

When endpoint shapes change:

1. Update the API specification.
2. Update TypeScript types.
3. Update Rust response schemas.
4. Update tests.
5. Update frontend error handling.

If API schema generation is introduced, use it consistently instead of maintaining incompatible hand-written copies.

## 10. Authentication and session handling

The frontend must follow the session model defined in `docs/SECURITY.md`.

Prefer secure, HttpOnly cookies for browser sessions where compatible with the selected deployment and authentication architecture.

If cookie-based authentication is used:

- Apply CSRF protection to state-changing requests.
- Configure cookie attributes appropriately.
- Validate request origins where required.
- Do not expose session cookies to JavaScript.
- Handle logout and session expiration consistently.

Do not store long-lived authentication secrets in `localStorage`.

The frontend must not decide that a user has permission merely because a button is visible. The backend must authorize every protected request.

Hide or disable unauthorized actions for usability, but treat server-side authorization as mandatory.

## 11. CodeMirror integration

CodeMirror is the core editing surface.

### 11.1 Responsibilities

The editor integration must support:

- LaTeX syntax highlighting.
- Line numbers.
- Bracket matching where appropriate.
- Search and replace.
- Keyboard shortcuts.
- Selection and cursor tracking.
- Diagnostics and error markers.
- Collaboration-aware editing.
- Efficient large-document rendering.

Extensions should be added incrementally based on product requirements.

### 11.2 Lifecycle

The editor controller must:

1. Create the editor after the target DOM element exists.
2. Configure extensions.
3. Attach collaboration bindings when needed.
4. Apply external configuration changes safely.
5. Dispose of subscriptions and bindings.
6. Destroy the editor when the component is removed.

Do not create a new editor instance for every reactive state update.

### 11.3 Collaboration integration

Follow `docs/COLLABORATION_ARCHITECTURE.md`.

The editor must not independently implement its own synchronization protocol.

Use the selected CRDT and editor-binding strategy. Ensure remote transactions do not become duplicate local edits.

### 11.4 Editor performance

- Avoid full-document replacement for ordinary incremental updates.
- Avoid copying document text into global state on every transaction.
- Debounce expensive derived computations.
- Keep syntax extensions scoped to the active editor.
- Test with representative large LaTeX documents.
- Avoid blocking the UI during compilation or Git operations.

## 12. PDF.js integration

PDF.js should render the PDF generated by the compiler service.

### 12.1 Data source

The frontend must retrieve a build artifact using an authorized API endpoint or another explicitly configured secure delivery mechanism.

Do not assume that a PDF URL is public.

### 12.2 Viewer lifecycle

The PDF viewer must:

- Load a selected artifact.
- Render pages on demand when appropriate.
- Cancel obsolete render tasks.
- Release resources when the artifact changes.
- Handle invalid or incomplete PDFs.
- Support page navigation and zoom.
- Display the source snapshot or build version where available.

### 12.3 Outdated previews

If the source has changed since the last successful build, indicate that the PDF represents an earlier snapshot.

Do not automatically claim that the preview matches the current editor state.

### 12.4 Resource management

PDF rendering can be memory-intensive.

Avoid rendering every page at full resolution simultaneously for large documents. Use virtualization or on-demand rendering where appropriate.

## 13. Collaboration connection management

The frontend must have a dedicated collaboration adapter rather than embedding provider-specific logic throughout the editor.

Suggested conceptual interface:

```ts
interface CollaborationController {
  connect(): Promise<void>;
  disconnect(): Promise<void>;
  getStatus(): CollaborationStatus;
  subscribeStatus(
    listener: (status: CollaborationStatus) => void
  ): () => void;
}
```

The actual API must be compatible with the selected provider and its lifecycle.

### 13.1 Required UI states

- Connecting.
- Connected.
- Reconnecting.
- Offline.
- Permission denied.
- Synchronization failure.

### 13.2 Resource cleanup

When the user changes projects, closes a document, or leaves the editor:

- Stop obsolete subscriptions.
- Disconnect document providers when appropriate.
- Remove event listeners.
- Clear transient presence state.
- Cancel stale requests.
- Prevent updates from an old project from affecting the current editor.

### 13.3 Multiple tabs

Define the expected behavior when the same user opens the same project in multiple tabs.

Each connection must remain independently authenticated and correctly synchronized. Presence should not be confused with unique account count.

## 14. Compilation workflow

Follow `docs/COMPILER_ARCHITECTURE.md`.

The frontend should:

1. Request compilation.
2. Receive a build or operation ID.
3. Display queue and execution status.
4. Fetch build logs and diagnostics.
5. Load the resulting PDF when available.
6. Associate the PDF with the correct source snapshot.
7. Allow users to inspect errors and warnings.

### 14.1 Build states

Use the backend's defined build states rather than inventing an unrelated frontend state machine.

The frontend may map backend states to presentation labels, but it must preserve the distinction between queued, running, succeeded, failed, cancelled, and timed-out operations.

### 14.2 Cancellation

Provide a cancellation control only when the backend supports it.

Explain that cancellation may be best-effort and does not necessarily mean that no resource was consumed or no intermediate artifact was produced.

### 14.3 Build logs

- Render logs as text.
- Escape source content.
- Avoid interpreting compiler output as HTML.
- Support long log output without blocking the UI.
- Make errors navigable to source locations where diagnostics provide reliable coordinates.

## 15. Git GUI integration

Follow `docs/GIT_INTEGRATION.md`.

The frontend must call typed Git API operations and display authoritative backend state.

### 15.1 Required views

- Repository initialization state.
- Working-tree status.
- Staged and unstaged changes.
- Diff viewer.
- Commit dialog.
- Commit history.
- Branch selector.
- Remote configuration.
- Operation progress.
- Conflict-resolution UI when supported.

### 15.2 Operation state

Disable conflicting actions while a repository mutation is running.

After an operation finishes:

- Refresh the affected views.
- Preserve valid selections.
- Display structured error messages.
- Do not optimistically claim success before the server confirms it.

### 15.3 Collaboration warnings

Before operations that may affect live source state, show relevant collaboration warnings and rely on the backend's safety checks.

Frontend confirmation dialogs are not substitutes for server-side locking, snapshots, or authorization.

## 16. Package-manager integration

The package manager allows users to discover and install LaTeX packages without manually operating `tlmgr`.

Its UI must accurately reflect the backend's environment model.

### 16.1 Package discovery

Display supported package metadata such as:

- Package name.
- Description.
- Installation status.
- Target environment.
- Version, if available.
- Operation status.

Do not invent metadata that the package source does not provide.

### 16.2 Installation flow

1. Search for the package.
2. Select the target environment.
3. Inspect package details.
4. Confirm installation.
5. Submit the operation.
6. Display progress.
7. Refresh environment state.
8. Explain when a rebuild or environment restart is required.

### 16.3 Environment distinction

The UI must distinguish global, shared, and project-specific environments if those modes are implemented.

Do not display a package as available to a project before the backend confirms that the relevant environment contains it.

## 17. File explorer and project operations

The file explorer should display the project-relative file tree and support the file operations authorized by the backend.

Potential actions:

- Open a file.
- Create a text file.
- Create a folder.
- Rename.
- Delete.
- Upload assets.
- Download or export project content.

### 17.1 Safety

- Validate names before submission for usability.
- Treat server validation as authoritative.
- Confirm destructive operations.
- Handle duplicate names.
- Handle active collaborative documents.
- Refresh the tree after confirmed mutations.
- Avoid assuming that a file operation succeeded because the request was sent.

### 17.2 Binary files

Use appropriate previews or download behavior for binary assets.

Do not attempt to load arbitrary binary content into CodeMirror as UTF-8 text.

## 18. UI preferences

Examples of preferences include:

- Editor font size.
- Editor theme.
- Panel visibility.
- Panel widths.
- PDF zoom.
- Word wrap.
- Keyboard shortcut preferences.

Keep preferences separate from project content and collaboration state.

Choose a persistence mechanism deliberately. Non-sensitive local preferences may be stored locally, while synchronized user preferences may use a backend profile endpoint.

Do not store authentication credentials in preference storage.

## 19. Notifications and errors

Use a consistent notification system for temporary events.

Examples:

- Build completed.
- Build failed.
- Git push rejected.
- Package installation completed.
- Collaboration connection restored.
- Permission denied.
- File upload failed.

Notifications should be concise and actionable.

For persistent problems, show an inline error state instead of relying only on a toast that disappears.

Avoid duplicate notifications when an error is already clearly represented in the relevant panel.

## 20. Accessibility

The editor experience should be usable through keyboard navigation wherever feasible.

Requirements:

- Visible focus indicators.
- Accessible names for icon-only controls.
- Keyboard-accessible dialogs.
- Correct focus management.
- Accessible status announcements for important state changes.
- Sufficient contrast.
- No color-only meaning.
- Resizable panels with keyboard-accessible controls where practical.
- Accessible descriptions for collaborator presence.
- Reduced-motion support where relevant.

Do not assume that an editor-heavy application can ignore accessibility because its primary audience writes code.

## 21. Performance

### 21.1 Initial loading

- Avoid loading Git history and package catalogs on the initial editor render unless needed.
- Lazy-load expensive panels where practical.
- Avoid unnecessarily bundling large PDF.js components into unrelated routes.
- Keep public pages separate from heavy editor dependencies.

### 21.2 Project switching

When switching projects:

- Cancel stale requests.
- Release editor and PDF resources.
- Disconnect obsolete collaboration sessions.
- Clear project-scoped transient state.
- Prevent old operation results from overwriting new project state.

### 21.3 Large projects

Test projects containing:

- Many source files.
- Large bibliography files.
- Large PDFs.
- Numerous Git commits.
- Large diffs.
- Many collaborators.

Use pagination, virtualization, and incremental loading where appropriate.

Do not optimize prematurely based solely on theoretical concerns. Measure actual bottlenecks.

## 22. Security requirements

- Do not render untrusted content as raw HTML.
- Do not store long-lived credentials in browser storage.
- Avoid exposing secrets in logs and URLs.
- Use HTTPS in production.
- Apply the chosen CSRF and session strategy.
- Validate API responses at important boundaries.
- Enforce project authorization on the server.
- Treat compiler logs, filenames, LaTeX source, and Git output as untrusted content.
- Prevent cross-project state leakage.
- Apply an appropriate Content Security Policy.
- Restrict access to build artifacts and PDFs.

See `docs/SECURITY.md` for the authoritative security design.

## 23. Testing strategy

### Unit tests

Test:

- API client error mapping.
- Response parsing.
- Build-state presentation.
- Git-status rendering logic.
- Collaboration-state mapping.
- File path presentation.
- Package installation status.

### Component tests

Test:

- Editor lifecycle.
- File selection.
- Modal and confirmation behavior.
- PDF loading and errors.
- Git stage/unstage interactions.
- Build progress updates.
- Collaboration reconnect status.
- Package installation workflows.

### Browser integration tests

Use a test environment to validate:

1. Login.
2. Open a project.
3. Edit a LaTeX file.
4. Observe collaborative changes from a second browser context.
5. Compile the project.
6. View the resulting PDF.
7. Inspect Git status and create a commit.
8. Navigate history.
9. Handle a failed operation.
10. Verify that unauthorized project access is rejected.

### Accessibility tests

Validate keyboard navigation, dialog focus, status announcements, and automated accessibility checks. Automated checks should supplement, not replace, manual keyboard testing.

## 24. Implementation roadmap

> **Progress 2026-10-16:** **Phase 0 done** (SvelteKit setup, typed API
> client, CodeMirror 6 lifecycle, PDF.js wiring). **Phase 1 done and
> verified** (editor route + `FileTree`, `LatexEditor` with Ctrl+S + dirty
> indicator, `PdfViewer` via blob URL, compile pane with 2 s polling +
> cancel, diagnostics panel, build history). **Phase 2 partial** (collab
> wiring via `@hocuspocus/provider` + additive "Go live" toggle done;
> presence/connection-status UI NOT done). **Phase 3 partial** (build
> controls + PDF.js + snapshot association done; SyncTeX NOT done).
> **Phases 4–6 NOT_STARTED.** `svelte-check` 0 errors, `npm run build` ✅.

### Phase 0 — Frontend foundation

- Inspect existing SvelteKit setup.
- Validate the installed Svelte version.
- Establish TypeScript and linting conventions.
- Create the API client.
- Implement authentication and route protection.
- Build shared layout components.

### Phase 1 — Editor workspace

- Create the editor route.
- Implement file explorer.
- Integrate CodeMirror.
- Add project and file state.
- Establish editor lifecycle management.

### Phase 2 — Collaboration

- Integrate the selected provider.
- Support multiple collaborators.
- Add presence and connection status.
- Validate reconnect and cleanup behavior.

### Phase 3 — Compilation and PDF

- Implement build controls.
- Display job status and diagnostics.
- Integrate PDF.js.
- Associate artifacts with source snapshots.

### Phase 4 — Git GUI

- Implement status and diff.
- Add staging and commits.
- Add history and branches.
- Integrate remote operations after the local workflow is safe.

### Phase 5 — Package manager

- Implement package discovery.
- Add environment selection.
- Implement installation progress and errors.

### Phase 6 — Hardening

- Test large projects.
- Test permission failures.
- Test reconnects and stale requests.
- Improve accessibility.
- Validate production configuration and security headers.

## 24.1 Phase 1 implementation (verified 2026-10-16)

Actual structure (deviates from the §4 sketch where noted — the sketch is
aspirational, this is what runs):

```text
apps/web/src/
├── lib/
│   ├── api.ts          # typed API client (single module, not api/ dir)
│   ├── auth.ts         # getToken()/auth state (localStorage)
│   ├── types.ts
│   ├── paths.ts
│   ├── collab/
│   │   └── collab.ts   # docNameFor, createCollabProvider, createCollabBinding (y-codemirror.next)
│   └── components/
│       ├── FileTree.svelte
│       ├── LatexEditor.svelte   # Ctrl+S, dirty indicator, extraExtensions, onViewReady collab hook
│       ├── NewFileDialog.svelte
│       └── PdfViewer.svelte     # blob URL from authorized artifact endpoint
└── routes/
    ├── +page.svelte
    ├── login/+page.svelte        # login + register, token → localStorage
    └── projects/
        ├── +page.svelte          # project list + create
        └── [id]/+page.svelte     # IDE: file tree, editor, compile pane (2 s polling + cancel),
                                  # diagnostics panel (error_code + log), PdfViewer, build history,
                                  # additive "Go live" collab toggle
```

Notes:

- No `(public)`/`(app)` route groups, no `features/` or `stores/` dirs yet —
  introduced only when responsibilities demand them (§2, §8.4).
- Session token in `localStorage` (accepted for this dev phase; HttpOnly-cookie
  migration is a Phase 2 hardening item — `docs/PHASE1_REPORT.md` §5).
- API response envelope is `{"data": …}`; the single known inconsistency
  (`POST /projects` returns the DTO directly) is handled explicitly in the
  client and recorded in `docs/PHASE1_REPORT.md` §3.
- Collab is additive: the editor works fully without "Go live"; enabling it
  remounts `LatexEditor` with the Yjs binding extension. The editor starts
  empty in live mode and the server seeds the document (pre-filling would
  duplicate the seed).

## 25. Definition of Done

The frontend foundation is ready when:

- [x] Routes and layouts follow a consistent SvelteKit structure. (VERIFIED — `/login`, `/projects`, `/projects/[id]`)
- [x] The API client uses typed request and response contracts. (VERIFIED — `lib/api.ts`)
- [ ] Authentication and session handling follow the security design. (PARTIAL — Bearer token works; localStorage storage accepted for dev, cookie migration is Phase 2)
- [x] CodeMirror lifecycle and cleanup are reliable. (VERIFIED — mount/destroy; collab session destroyed on toggle-off/file-switch)
- [x] Collaborative edits are not duplicated or overwritten by frontend state. (VERIFIED — `y-codemirror.next` binding; server seeds once)
- [x] PDF preview is linked to a known build artifact. (VERIFIED — blob URL from `/builds/{id}/artifact`; last-good PDF preserved)
- [x] Build and Git operations show accurate server-confirmed states. (VERIFIED for builds; Git NOT_STARTED)
- [ ] Package installation displays the correct target environment. (NOT_STARTED — Phase 5)
- [x] Project switching cleans up stale subscriptions and resources. (VERIFIED — collab session destroyed on file switch; stale build polls keyed by build ID)
- [x] Loading, empty, offline, permission-denied, and error states are handled. (VERIFIED — incl. 404/501 handling and collab `authenticationFailed`)
- [ ] Keyboard navigation and accessibility basics are tested. (NOT_STARTED)
- [ ] Unit and browser integration tests pass. (PARTIAL — `svelte-check` 0 errors, `npm run build` ✅; no component/browser test suite yet)
- [x] The implementation does not create unnecessary competing sources of truth. (VERIFIED — single Y.Text per doc; build state keyed by build ID)

**Final instruction to the implementation agent:** Build the frontend around clear feature boundaries and explicit state ownership. Do not implement every panel at once. Start with a working project route, typed API client, and CodeMirror lifecycle; then integrate collaboration, compilation, Git, and package management through their documented service boundaries.
