# ThoTeX

**A collaborative, browser-based LaTeX writing platform.**

ThoTeX is an open-source-oriented project to build a modern LaTeX writing environment using SvelteKit and Rust. It aims to combine a powerful source editor, real-time collaboration, XeLaTeX compilation, PDF preview, graphical Git workflows, and graphical LaTeX package management in one self-hostable platform.

> **Development status:** Initial specification and architecture planning. Feature availability must be verified against the current implementation.

---

## Table of Contents

- [Vision](#vision)
- [Planned Features](#planned-features)
- [Technology Stack](#technology-stack)
- [Architecture Overview](#architecture-overview)
- [Repository Structure](#repository-structure)
- [Prerequisites](#prerequisites)
- [Getting Started](#getting-started)
- [Development Workflow](#development-workflow)
- [Configuration](#configuration)
- [Testing](#testing)
- [Deployment](#deployment)
- [Security](#security)
- [Documentation](#documentation)
- [Roadmap](#roadmap)
- [Contributing](#contributing)
- [License](#license)

## Vision

LaTeX is widely used for academic papers, theses, dissertations, technical reports, and scientific documents. However, configuring a local TeX environment, collaborating with others, managing Git repositories, and installing packages can be difficult for users who primarily want to focus on writing.

ThoTeX aims to make these workflows accessible through a browser while preserving the power and portability of standard LaTeX source files.

### Design principles

- **Writing first:** Keep the document editing experience at the center of the interface.
- **Collaboration by design:** Support concurrent editing from the beginning.
- **Reproducible compilation:** Make compilation environments identifiable and predictable.
- **Git accessibility:** Expose useful Git operations through a graphical interface.
- **Self-hosting:** Support deployment on infrastructure controlled by the operator.
- **Security by default:** Isolate compilation and validate access to every project resource.
- **Portable projects:** Preserve ordinary LaTeX files and standard Git repositories wherever possible.

## Planned Features

The following describes the intended product scope. It does not imply that every feature is already implemented.

| Feature | Purpose |
|---|---|
| LaTeX editor | Edit `.tex`, bibliography, and supporting project files |
| Real-time collaboration | Edit a document concurrently with other authorized users |
| XeLaTeX compiler | Compile documents into PDFs |
| PDF preview | Read generated documents inside the browser |
| Build diagnostics | Inspect compilation errors and warnings |
| Project explorer | Manage project files and folders |
| Graphical Git | Stage, commit, branch, inspect diffs, and synchronize with remotes |
| Package manager | Discover and manage permitted LaTeX packages through a GUI |
| User management | Authenticate users and enforce project permissions |
| Docker Compose | Deploy the platform in a self-hosted environment |

## Technology Stack

The intended primary stack is:

| Layer | Technology |
|---|---|
| Frontend framework | SvelteKit |
| Frontend language | TypeScript |
| Editor | CodeMirror 6 |
| PDF rendering | PDF.js |
| Backend language | Rust |
| HTTP API | Axum |
| Async runtime | Tokio |
| Database access | SQLx |
| Relational database | PostgreSQL |
| Collaboration | A validated Yjs-compatible implementation |
| LaTeX distribution | TeX Live |
| Initial LaTeX engine | XeLaTeX |
| Build orchestration | `latexmk`, where appropriate |
| Deployment | Docker Compose |
| Optional coordination | Redis, when justified |

The collaboration implementation and background-job mechanism must be selected and verified during the initial proof of concept. Consult `MASTER_SPECIFICATION.md` for the full requirements.

## Architecture Overview

ThoTeX is designed around independently testable components with explicit responsibilities.

```text
Browser
  |
  +-- SvelteKit Web Application
  |     +-- CodeMirror Editor
  |     +-- Collaboration Client
  |     +-- PDF.js Preview
  |     +-- Git and Package Interfaces
  |
  +-- Rust API
  |     +-- Authentication and Authorization
  |     +-- Workspace and Project Management
  |     +-- File Operations
  |     +-- Build Job Management
  |     +-- Git Orchestration
  |
  +-- Collaboration Service
  |     +-- Document Synchronization
  |     +-- Presence
  |     +-- Persistent Recovery State
  |
  +-- Compiler Worker
        +-- Isolated TeX Live Environment
        +-- XeLaTeX Compilation
        +-- Logs and PDF Artifacts

Shared Infrastructure
  +-- PostgreSQL
  +-- Persistent Project and Artifact Storage
  +-- Optional Redis
```

The diagram represents the intended architecture. Actual service boundaries may be refined after the proof of concept, provided that the security and product requirements remain satisfied.

Compilation must run outside the main API process and must not receive unrestricted access to host resources or application secrets.

## Repository Structure

The planned repository structure is:

```text
thotex/
├── MASTER_SPECIFICATION.md
├── AGENTS.md
├── README.md
├── Cargo.toml
├── Cargo.lock
├── apps/
│   └── web/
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
└── docs/
```

This is a target structure, not a requirement to create every directory immediately. Follow the actual repository state and introduce modules as their responsibilities become clear.

## Prerequisites

Exact versions should be recorded and validated during Phase 0.

Expected development tools include:

- Git.
- Rust stable and Cargo.
- Node.js in a version supported by the selected SvelteKit release.
- pnpm, if selected as the frontend package manager.
- Docker Engine.
- Docker Compose.
- A supported browser.

For local development, PostgreSQL and the collaboration service may run through Docker Compose.

A local TeX Live installation is not required if compilation is performed entirely through the dedicated compiler container.

## Getting Started

The project is currently in its initial specification and architecture-planning stage. The following steps are preparation instructions; exact commands depend on the repository files that have actually been implemented.

### 1. Clone the repository

```bash
git clone <repository-url>
cd thotex
```

Replace `<repository-url>` with the actual repository URL.

### 2. Inspect the project

Read these files first:

1. `MASTER_SPECIFICATION.md`
2. `AGENTS.md`
3. `README.md`

Check the current repository state:

```bash
git status
git log -5 --oneline
```

Inspect available development scripts, Rust workspace members, Docker Compose files, and database migrations before attempting to start services.

### 3. Configure environment variables

When an `.env.example` exists, copy it to the appropriate local environment file and fill in the required development values.

Do not commit `.env` files containing secrets.

The exact configuration requirements must be documented as the implementation progresses.

### 4. Start development services

Use the actual Compose configuration available in the repository.

For example, after a valid development Compose file has been implemented:

```bash
docker compose -f infra/compose/compose.yaml up --build
```

Do not assume this command is usable until the referenced file and required configuration exist.

### 5. Run the applications

Use the scripts and commands documented by the current implementation. Do not assume that the frontend, API, or worker is ready to run until its setup and dependencies have been verified.

## Development Workflow

Follow this workflow for meaningful changes:

1. Inspect the existing implementation and Git status.
2. Read the relevant requirements and architecture documentation.
3. Identify the smallest safe implementation.
4. Implement the change.
5. Format and lint affected code.
6. Run relevant tests.
7. Build affected applications and services.
8. Review security, data integrity, and regression risks.
9. Update documentation.
10. Report what was implemented and what was actually verified.

### Rust

Use the commands supported by the current workspace:

```bash
cargo fmt --check
cargo clippy --workspace --all-targets
cargo test --workspace
cargo build --workspace
```

Run these commands when the corresponding workspace and targets exist. If a command fails, investigate and report the reason instead of suppressing the failure.

### Frontend

Use the package manager and scripts defined by the actual frontend configuration. Typical checks may include:

```bash
pnpm install --frozen-lockfile
pnpm check
pnpm lint
pnpm test
pnpm build
```

These are examples, not a guarantee that every script is already configured. Inspect `package.json` before running them.

## Configuration

Configuration must be validated and documented as the services are implemented.

Potential configuration categories include:

| Category | Examples |
|---|---|
| Database | PostgreSQL connection URL |
| Authentication | Session settings and cryptographic secrets |
| Collaboration | Service URL, authentication, persistence configuration |
| Compilation | Worker concurrency, timeout, memory and output limits |
| Storage | Project and artifact storage locations |
| Git | Allowed remote protocols and operation limits |
| Network | Public origin, reverse proxy, trusted origins |
| Operations | Logging, retention, quotas and health checks |

The exact environment variable names must be defined by the implementation and documented in `docs/DEPLOYMENT.md`.

Never place server-side secrets in variables exposed to the browser.

## Testing

ThoTeX requires unit, integration, end-to-end, and security testing.

Important acceptance scenarios include:

- Users can access only authorized projects.
- Two browser sessions can edit the same document concurrently.
- Collaborative changes survive supported disconnect and restart scenarios.
- Valid documents compile with XeLaTeX.
- Invalid documents produce useful diagnostics.
- PDF artifacts are accessible only to authorized users.
- Compiler workloads respect configured resource limits.
- Git operations do not silently destroy active collaborative changes.
- Uploaded archives cannot escape the authorized project directory.
- Database and durable project data can be restored from backup.

See `docs/TESTING.md` when available.

## Deployment

Docker Compose is the initial deployment target.

A deployment should include only the services required by the selected architecture. PostgreSQL, Redis, and internal compiler services should not be exposed publicly without a specific, justified requirement.

Production deployment documentation must cover:

- Environment configuration.
- TLS and reverse-proxy configuration.
- Database migrations.
- Persistent volumes.
- Container security.
- Health checks.
- Logging.
- Backups and restoration.
- Upgrade and rollback procedures.

See `docs/DEPLOYMENT.md` when available.

## Security

Security is a foundational requirement.

The project must account for:

- Authentication and project-level authorization.
- Isolation of untrusted LaTeX compilation.
- Safe filesystem operations.
- Archive extraction security.
- Git remote and SSRF risks.
- WebSocket authorization.
- Session and secret protection.
- Resource exhaustion.
- Artifact access control.
- Database integrity.
- Dependency and container security.

Report security limitations explicitly. Do not describe the application as production-ready until the required security checks have been completed.

See `docs/SECURITY.md` when available.

## Documentation

| Document | Responsibility |
|---|---|
| `MASTER_SPECIFICATION.md` | Product requirements and acceptance criteria |
| `AGENTS.md` | AI coding agent working rules |
| `README.md` | Project overview and development entry point |
| `docs/ARCHITECTURE.md` | Verified architecture and technical decisions |
| `docs/IMPLEMENTATION_PLAN.md` | Progress, tasks, blockers and next steps |
| `docs/API.md` | API contracts and authorization |
| `docs/DATABASE.md` | Schema and migrations |
| `docs/SECURITY.md` | Threat model and security controls |
| `docs/TESTING.md` | Test strategy and verification commands |
| `docs/DEPLOYMENT.md` | Deployment and operations |

Create detailed technical documents when there is sufficient implementation evidence. Keep planned behavior separate from verified functionality.

## Roadmap

The initial roadmap is:

1. Repository audit and technical proof of concept.
2. Authentication, workspaces, projects, and file operations.
3. Collaborative editor.
4. Isolated XeLaTeX compilation and PDF preview.
5. Graphical Git integration.
6. Graphical package management.
7. Multi-user security and operational hardening.
8. Deployment, recovery, and release verification.

The full scope and exit criteria are defined in `MASTER_SPECIFICATION.md`.

## Contributing

Contributions should follow the project's engineering and security requirements.

Before submitting a change:

- Keep the change focused.
- Add or update tests.
- Run relevant quality checks.
- Update affected documentation.
- Review the Git diff.
- Disclose known limitations.

Never include credentials, private user documents, or other sensitive data in commits, test fixtures, or issue reports.

## License

**License: To be determined.**

The repository owner must select and document the project's license before publishing a release. Review dependencies and any bundled TeX Live components as part of the licensing process.

Do not assume that ThoTeX's license is the same as the license of any project that inspired it.
