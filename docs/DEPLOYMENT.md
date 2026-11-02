# ThoTeX — Deployment & Infrastructure Architecture

**File:** `docs/DEPLOYMENT.md`  
**Status:** Proposed — pending implementation validation  
**Deployment target:** Self-hosted Docker Compose  
**Frontend:** SvelteKit  
**Backend:** Rust + Axum  
**Database:** PostgreSQL  
**Collaboration:** Yjs-compatible service  
**Compiler:** TeX Live + XeLaTeX  
**Reverse proxy:** Nginx or Caddy  
**Optional edge access:** Cloudflare Tunnel

**Related documents:** `MASTER_SPECIFICATION.md`, `AGENTS.md`, `README.md`, `docs/API.md`, `docs/DATABASE.md`, `docs/SECURITY.md`, `docs/COMPILER_ARCHITECTURE.md`, `docs/COLLABORATION_ARCHITECTURE.md`, `docs/PACKAGE_MANAGER.md`

---

## 1. Purpose

This document defines how ThoTeX is built, deployed, configured, operated, backed up, and upgraded.

ThoTeX is a multi-user web application with several components that have different security and resource requirements. Deployment must preserve these boundaries rather than placing every service in a single unrestricted container.

The deployment architecture must support:

- Local development.
- Reproducible builds.
- Self-hosted single-server deployment.
- Real-time collaboration.
- Isolated LaTeX compilation.
- Controlled package installation.
- Persistent database and application data.
- HTTPS access.
- Database backup and recovery.
- Health checks and service restarts.
- Versioned application releases.
- Production security hardening.

The initial production target is a single Docker host using Docker Compose. The architecture should not require Kubernetes.

## 2. Deployment principles

1. Keep application services inside private Docker networks.
2. Publish only explicitly required ports.
3. Never expose PostgreSQL or Redis directly to the public internet.
4. Keep the compiler and package workers isolated from the public-facing API.
5. Do not mount the Docker socket into application or worker containers.
6. Persist data that must survive container replacement.
7. Keep secrets outside source control.
8. Pin production images to explicit versions or immutable digests.
9. Use health checks and controlled startup dependencies.
10. Back up data and test restoration.
11. Make upgrades reversible wherever practical.
12. Do not claim production readiness before security and recovery tests pass.

## 3. Deployment topology

The following topology is the proposed baseline. The exact service list depends on the technology decisions validated during Phase 0.

```mermaid
flowchart TB
    USER[Browser]
    EDGE[Cloudflare Tunnel or Public HTTPS]
    PROXY[Reverse Proxy]
    WEB[SvelteKit Frontend]
    API[Rust API]
    COLLAB[Collaboration Service]
    DB[(PostgreSQL)]
    REDIS[(Optional Redis)]
    QUEUE[Durable Job Queue]
    COMPILER[Compiler Worker]
    PACKAGE[Package Worker]
    STORAGE[(Persistent Artifact and Project Storage)]

    USER --> EDGE
    EDGE --> PROXY
    PROXY --> WEB
    PROXY --> API
    PROXY --> COLLAB

    API --> DB
    API --> QUEUE
    API --> STORAGE
    API --> COLLAB

    COLLAB --> DB
    COLLAB --> STORAGE

    QUEUE --> COMPILER
    QUEUE --> PACKAGE
    COMPILER --> STORAGE
    PACKAGE --> STORAGE
    COMPILER --> DB
    PACKAGE --> DB
```

This diagram is conceptual. A selected collaboration provider may have its own persistence model, and the queue implementation may differ.

### 3.1 Public-facing services

Only the following services should receive public HTTP or WebSocket traffic:

- Reverse proxy.
- Frontend, if directly served through the proxy.
- Rust API through the proxy.
- Collaboration service through a dedicated WebSocket route.

The frontend, API, and collaboration service should not all need independently exposed host ports.

### 3.2 Internal services

Keep the following internal by default:

- PostgreSQL.
- Redis, if selected.
- Job queue consumers.
- Compiler workers.
- Package workers.
- Internal storage services.

Workers generally require no public ingress.

### 3.3 Service separation

The compiler worker and package worker may share infrastructure libraries but must not automatically share the same runtime privileges.

The compiler processes untrusted project source. The package worker downloads and installs packages. Their network access, filesystem permissions, and allowed operations differ.

---

## 4. Container inventory

Suggested services:

| Service | Responsibility | Public port |
|---|---|---|
| `web` | Serve the SvelteKit application | No direct host port |
| `api` | Authentication, projects, APIs, orchestration | No direct host port |
| `collaboration` | Real-time document synchronization | No direct host port |
| `postgres` | Persistent application metadata | None |
| `redis` | Optional queue/cache coordination | None |
| `compiler-worker` | XeLaTeX builds | None |
| `package-worker` | Controlled package installation | None |
| `proxy` | HTTPS termination and routing | 80/443, if directly exposed |
| `backup` | Scheduled database and storage backups | None |

Do not create a separate service solely because a component appears in this list. Confirm that the selected implementation requires it.

For example, a durable database-backed queue may remove the need for Redis. Conversely, the chosen collaboration provider may require a separate service.

---

## 5. Repository deployment structure

Suggested layout:

```text
ThoTeX/
├── apps/
│   └── web/
├── crates/
│   ├── api/
│   ├── domain/
│   ├── auth/
│   ├── projects/
│   ├── storage/
│   ├── git_service/
│   ├── compiler/
│   ├── package_manager/
│   └── jobs/
├── workers/
│   ├── compiler-worker/
│   └── package-worker/
├── infra/
│   ├── docker/
│   │   ├── web.Dockerfile
│   │   ├── api.Dockerfile
│   │   ├── compiler-worker.Dockerfile
│   │   └── package-worker.Dockerfile
│   ├── proxy/
│   ├── compose/
│   │   ├── compose.yaml
│   │   ├── compose.dev.yaml
│   │   └── compose.prod.yaml
│   └── scripts/
├── migrations/
├── docs/
├── .env.example
├── .dockerignore
├── Cargo.toml
├── package.json
└── README.md
```

This is a target structure, not a requirement to create every Dockerfile before the relevant service exists.

Keep deployment-specific files under `infra/`. Keep application logic inside its own app, crate, or worker.

---

## 6. Docker image strategy

### 6.1 General requirements

Application images should:

- Use multi-stage builds where appropriate.
- Pin base images to maintained versions.
- Use non-root users when possible.
- Include only runtime dependencies in the final image.
- Exclude development secrets and local artifacts.
- Avoid embedding production credentials.
- Provide predictable startup behavior.
- Handle termination signals correctly.
- Include enough diagnostic tooling for operations without unnecessarily expanding the attack surface.

Do not use a development server as the production runtime unless that choice is explicitly justified and verified.

### 6.2 Frontend image

Build the SvelteKit application using the production adapter selected for the deployment model.

If using a Node-based server adapter:

- Build the frontend in a dedicated build stage.
- Run the production output using the supported Node runtime.
- Configure the server to listen on the expected internal interface.
- Avoid shipping development dependencies in the runtime image where feasible.

If using static output instead, verify how authentication, routing, and runtime configuration work with the selected architecture.

### 6.3 Rust API image

Build the Rust application in a build stage and copy the resulting executable and required runtime assets into the final image.

Requirements:

- Pin the Rust toolchain.
- Use a reproducible dependency lockfile.
- Apply database migrations through a controlled release step.
- Avoid running migrations independently in every API replica.
- Configure graceful shutdown.
- Log structured errors without exposing secrets.

### 6.4 Compiler image

The compiler image must contain the selected TeX Live release and required tools, including XeLaTeX and `latexmk` if that is the chosen build workflow.

The image should be versioned and identifiable.

Do not automatically run `tlmgr update --all` every time a worker starts. Package updates must be controlled and tested as environment changes.

### 6.5 Package-worker image

The package worker needs only the dependencies required to prepare, validate, and publish package environments.

Its privileges must match the selected environment strategy. Avoid giving it unrestricted access to the host filesystem.

### 6.6 Image lifecycle

For every production release, record:

- Application commit or release identifier.
- Image tag and digest.
- Rust toolchain version.
- Node.js version, if used.
- TeX Live release.
- Package-environment revision.
- Database migration version.

---

## 7. Docker Compose configuration

Docker Compose should describe service topology, networking, persistent volumes, health checks, and configuration.

It should not contain production secrets directly in the committed file.

The following is an illustrative skeleton. It must be adapted to the actual Dockerfiles, startup commands, and collaboration/queue choices before use.

```yaml
services:
  proxy:
    image: nginx:<PINNED_VERSION>
    restart: unless-stopped
    ports:
      - "80:80"
      - "443:443"
    depends_on:
      web:
        condition: service_healthy
      api:
        condition: service_healthy
    networks:
      - edge
      - app
    volumes:
      - ../proxy/nginx.conf:/etc/nginx/conf.d/default.conf:ro

  web:
    build:
      context: ../../
      dockerfile: infra/docker/web.Dockerfile
    restart: unless-stopped
    expose:
      - "3000"
    networks:
      - app
    healthcheck:
      test: ["CMD", "/app/healthcheck"]
      interval: 30s
      timeout: 5s
      retries: 3

  api:
    build:
      context: ../../
      dockerfile: infra/docker/api.Dockerfile
    restart: unless-stopped
    expose:
      - "8000"
    env_file:
      - .env.runtime
    networks:
      - app
      - data
    healthcheck:
      test: ["CMD", "/app/healthcheck"]
      interval: 30s
      timeout: 5s
      retries: 3

  postgres:
    image: postgres:<PINNED_VERSION>
    restart: unless-stopped
    environment:
      POSTGRES_DB: ${POSTGRES_DB}
      POSTGRES_USER: ${POSTGRES_USER}
      POSTGRES_PASSWORD: ${POSTGRES_PASSWORD}
    volumes:
      - postgres_data:/var/lib/postgresql/data
    networks:
      - data
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U \"$${POSTGRES_USER}\" -d \"$${POSTGRES_DB}\""]
      interval: 10s
      timeout: 5s
      retries: 5

  compiler-worker:
    build:
      context: ../../
      dockerfile: infra/docker/compiler-worker.Dockerfile
    restart: unless-stopped
    env_file:
      - .env.runtime
    networks:
      - worker
      - data
    # Add explicit resource limits and sandbox controls.
    # Do not mount the Docker socket.

volumes:
  postgres_data:

networks:
  edge:
  app:
    internal: true
  data:
    internal: true
  worker:
    internal: true
```

### 7.1 Important caveats

This skeleton is not a complete production configuration.

Before using it:

- Replace every placeholder image version with a verified pinned version.
- Implement the actual health-check executable or command.
- Validate which networks each service genuinely requires.
- Add the selected collaboration and queue services.
- Define secure runtime secret injection.
- Add artifact and project storage.
- Configure worker resource limits and sandboxing.
- Add production TLS or Cloudflare Tunnel configuration.
- Configure database initialization and migrations.
- Verify that the compiler's filesystem and network isolation cannot be bypassed by Compose defaults.

Do not copy this skeleton into production unchanged.

### 7.2 Health checks

A container being alive does not necessarily mean the service is ready.

Distinguish:

- **Liveness:** the process is running and not irrecoverably stuck.
- **Readiness:** the service can perform its required role.
- **Dependency health:** required services such as PostgreSQL are available.

Avoid readiness checks that fail permanently merely because an optional external integration is unavailable.

### 7.3 Restart policies

Use an appropriate restart policy for long-running services.

Restart policies do not replace:

- Durable job queues.
- Graceful shutdown.
- Idempotent operation processing.
- Recovery of abandoned worker leases.
- Alerting and health monitoring.

---

## 8. Network isolation

Define networks according to trust boundaries.

### 8.1 Edge network

The reverse proxy connects to public ingress and the internal services it must route to.

Do not give the proxy access to PostgreSQL unless an explicitly justified feature requires it.

### 8.2 Application network

The frontend and API communicate through internal service names.

Only expose the API routes that the frontend and other authorized services require.

### 8.3 Data network

Database and internal persistence connections should remain private.

Do not publish PostgreSQL port `5432` to all host interfaces.

### 8.4 Worker network

Workers receive only the connectivity they require.

The compiler worker should not receive unrestricted access to the API database or arbitrary internal services merely because it runs in the same Compose project.

Use narrow network access and explicit service permissions.

### 8.5 Outbound network access

Different services have different outbound requirements:

- API: database, queue, and necessary integrations.
- Collaboration service: its persistence dependencies.
- Compiler worker: ideally no unrestricted internet access during compilation.
- Package worker: approved package repositories.
- Backup service: designated backup destinations.

Where feasible, enforce these policies using host firewall rules, container networking, an outbound proxy, or stronger workload isolation.

A Docker network marked `internal` is useful, but it is not a complete security boundary against every host-level or container-runtime attack.

---

## 9. Reverse proxy and WebSocket routing

The reverse proxy must support:

- HTTPS.
- Frontend routing.
- API routing.
- WebSocket upgrades.
- Request-size limits.
- Suitable request timeouts.
- Forwarded-header handling.
- Secure response headers.

Suggested logical routing:

| Path | Destination |
|---|---|
| `/` | Frontend |
| `/api/` | Rust API |
| `/collaboration/` | Collaboration service |

The exact path structure must match `docs/API.md` and the selected collaboration provider.

### 9.1 WebSocket requirements

The proxy must preserve WebSocket upgrade headers and use timeouts suitable for long-lived connections.

Test:

- Initial connection.
- Reconnection after network interruption.
- Authentication failure.
- Expired session.
- Graceful service restart.
- Large numbers of idle connections.

Do not assume ordinary HTTP routing configuration automatically supports reliable WebSockets.

### 9.2 Forwarded headers

The backend must trust forwarded headers only from known proxy infrastructure.

Do not blindly trust client-supplied `X-Forwarded-For`, `X-Forwarded-Proto`, or equivalent headers.

Incorrect trust configuration can undermine IP-based rate limiting, secure-cookie behavior, and audit records.

---

## 10. HTTPS and Cloudflare Tunnel

Two deployment approaches are supported conceptually.

### 10.1 Direct public HTTPS

The host exposes the reverse proxy on ports `80` and `443`.

The proxy terminates TLS using a properly configured certificate-management process.

Requirements:

- Automatic renewal.
- Secure TLS configuration.
- Restricted administrative access.
- Firewall rules.
- Correct HTTPS redirects.
- HSTS only when the deployment's HTTPS behavior has been verified.

### 10.2 Cloudflare Tunnel

A Cloudflare Tunnel can provide public access without exposing an application port directly on the host.

In this model:

1. The tunnel establishes outbound connectivity to Cloudflare.
2. Cloudflare routes configured hostnames to the tunnel.
3. The tunnel forwards requests to the designated internal proxy or service.
4. The application still enforces authentication and authorization.

A tunnel is not a replacement for application security.

### 10.3 Tunnel requirements

- Keep the tunnel credential outside source control.
- Restrict the tunnel's target to the intended internal service.
- Do not expose database or worker endpoints through the tunnel.
- Verify WebSocket support and timeout behavior.
- Configure access policies for administrative endpoints where appropriate.
- Keep application authorization active even when Cloudflare Access is enabled.

### 10.4 TLS mode

Document the actual encryption path from the browser to the application origin.

Avoid assuming that a secure browser URL guarantees end-to-end encryption to the origin. Configure and verify the origin connection according to the selected proxy/tunnel model.

---

## 11. Environment variables and secrets

Commit `.env.example` with variable names and safe placeholder values.

Do not commit `.env`, runtime secrets, private keys, tunnel credentials, or production database passwords.

### 11.1 Configuration categories

**Application configuration**

- Application environment.
- Public application URL.
- API base URL.
- Log level.
- Session configuration.

**Database configuration**

- Database hostname.
- Database name.
- Database username.
- Database password.
- Connection pool settings.

**Collaboration configuration**

- Collaboration service URL.
- Internal authentication secret, if the provider requires one.
- Persistence settings.

**Compiler configuration**

- TeX Live release.
- Worker concurrency.
- CPU and memory limits.
- Build timeout.
- Artifact retention.
- Environment revision.

**Package-manager configuration**

- Approved repository.
- Catalog refresh policy.
- Environment preparation limits.
- Package-operation timeout.

**Deployment configuration**

- Hostname.
- TLS mode.
- Backup destination.
- Monitoring configuration.

### 11.2 Secret injection

Use a suitable secret-management approach for the deployment environment.

Possible approaches include:

- Docker Compose secrets where the chosen application supports file-based secret loading.
- Protected runtime environment files with restrictive permissions.
- An external secret manager.

Verify the actual security semantics of the chosen mechanism. A Compose secret does not automatically make an application safe if it subsequently logs or exposes the secret.

### 11.3 Secret rotation

Document how to rotate:

- Database credentials.
- Session signing or encryption keys.
- Collaboration service secrets.
- Tunnel credentials.
- External integration credentials.

Where rotation invalidates active sessions or collaboration connections, communicate and test the expected behavior.

---

## 12. Persistent storage

Not all data belongs in PostgreSQL.

### 12.1 Storage categories

| Data | Recommended storage |
|---|---|
| Users, sessions, project metadata | PostgreSQL |
| Membership and permissions | PostgreSQL |
| Build records | PostgreSQL |
| Project source files | Durable project storage and/or Git repository |
| Git history | Git repository storage |
| Live collaboration updates | Selected collaboration persistence layer |
| Build PDFs and logs | Artifact storage |
| TeX Live environments | Versioned environment storage or images |
| Backups | Separate backup destination |

The final design must follow `docs/DATABASE.md` and `docs/COLLABORATION_ARCHITECTURE.md`.

### 12.2 Storage requirements

- Use explicit mount points.
- Avoid writing important data only to a container's writable layer.
- Apply appropriate ownership and permissions.
- Separate user-writable project content from trusted application code.
- Protect artifacts using project-level authorization.
- Define retention policies.
- Monitor disk consumption.
- Test backup and restoration.

### 12.3 Filesystem durability

If using a host filesystem for project files and artifacts, confirm its backup, locking, and consistency behavior.

If moving to object storage later, preserve the logical storage interface so the application does not need to be rewritten around a particular storage provider.

### 12.4 Disk capacity

TeX Live images, package environments, Git repositories, PDFs, and build intermediates can consume substantial storage.

Set quotas or retention limits for:

- Project files.
- Build artifacts.
- Compiler logs.
- Environment revisions.
- Git repositories.
- Temporary build directories.

Cleanup must not delete data referenced by active builds or retained history.

---

## 13. Database initialization and migrations

Use versioned SQL migrations through SQLx or the chosen migration mechanism.

### 13.1 Deployment sequence

1. Back up the current database.
2. Verify application and database compatibility.
3. Run the migration release step.
4. Verify migration success.
5. Deploy compatible application images.
6. Run health and smoke tests.
7. Retain the previous release for rollback.

The precise sequence depends on whether the release uses backward-compatible expand-and-contract migrations.

### 13.2 Single migration owner

Do not allow every API container to independently race to apply schema migrations during startup.

Use a dedicated release command or controlled migration step.

### 13.3 Schema compatibility

For releases requiring database changes:

- Prefer additive migrations first.
- Deploy code compatible with both schema versions where possible.
- Migrate or backfill data.
- Remove obsolete schema elements only after dependent code has been retired.

Database rollback is not always equivalent to running a reverse migration. Maintain tested backup and recovery procedures.

---

## 14. Background workers and job durability

Compiler and package jobs must survive ordinary application restarts.

### 14.1 Job requirements

- Persist job state before acknowledging a request.
- Use unique job IDs.
- Make retry behavior explicit.
- Use worker leases or equivalent ownership tracking.
- Recover abandoned jobs after worker crashes.
- Prevent concurrent processing of the same non-idempotent operation.
- Enforce job deadlines.
- Record final outcomes.

### 14.2 Worker concurrency

Set conservative default concurrency for resource-intensive compilation.

The maximum should depend on actual CPU, memory, and storage performance.

Do not derive worker concurrency solely from the host's logical CPU count.

### 14.3 Compiler isolation

Each compilation must have an isolated workspace with:

- Explicit source snapshot.
- Explicit environment revision.
- Temporary output directory.
- CPU and memory limits.
- Process-count limits.
- Wall-clock timeout.
- Restricted filesystem access.
- Restricted network access.
- Reliable process-tree termination.

A normal Docker container is not automatically a complete sandbox. Review the required isolation level against the threat model in `docs/SECURITY.md`.

### 14.4 Package worker isolation

Package workers must use approved package sources and must not be able to overwrite a currently active immutable environment.

Publish new environment revisions only after validation.

---

## 15. Logging and monitoring

Use structured logs with consistent fields such as:

- Timestamp.
- Service name.
- Severity.
- Request ID.
- Job ID.
- Project ID where appropriate.
- Operation type.
- Error code.
- Duration.

Avoid logging:

- Passwords.
- Session cookies.
- Access tokens.
- Private keys.
- Database connection strings containing credentials.
- Full source documents unless explicitly necessary and authorized.

### 15.1 Health endpoints

Provide distinct endpoints or equivalent checks for:

- Application liveness.
- API readiness.
- Database connectivity.
- Worker availability.
- Collaboration readiness.

Health endpoints should not expose sensitive internal configuration or infrastructure details to unauthenticated public users.

### 15.2 Minimum operational metrics

Monitor:

- HTTP request rates and latency.
- API error rates.
- Database connection pool saturation.
- Collaboration connection count and disconnect rate.
- Job queue depth.
- Compilation duration and failure rate.
- Package-operation failures.
- Worker memory and CPU.
- Disk usage.
- Backup age and success status.

### 15.3 Alerts

At minimum, alert on:

- Repeated application crashes.
- Database unavailability.
- Persistent job queue growth.
- Compiler worker exhaustion.
- Disk capacity nearing critical levels.
- Failed scheduled backups.
- TLS certificate expiration where applicable.
- Repeated failed environment publication.

---

## 16. Backup and disaster recovery

A backup is not verified until restoration has been tested.

### 16.1 Required backup targets

Back up the data required to restore:

- PostgreSQL.
- Project source files not recoverable from Git.
- Git repositories and references.
- Collaboration persistence and required checkpoints.
- Build artifacts according to the retention policy.
- Environment manifests and relevant package metadata.
- Deployment configuration, excluding secrets from unsafe storage.

The exact scope depends on the authoritative storage location for each data category.

### 16.2 Backup strategy

A possible baseline:

- Regular database logical backups.
- Periodic storage snapshots or file-level backups.
- Backups to a destination separate from the primary host.
- Encryption in transit and at rest where supported.
- Documented retention.
- Integrity checks.
- Periodic restoration exercises.

Choose backup frequency based on acceptable data-loss windows, operational cost, and actual workload.

### 16.3 Recovery targets

Define:

- **RPO:** maximum acceptable data loss measured in time.
- **RTO:** target time to restore service.

Do not invent guaranteed RPO or RTO values without testing the deployment and backup infrastructure.

### 16.4 Restore procedure

The documented recovery procedure must cover:

1. Provision a clean host or recovery environment.
2. Restore required secrets through the approved secret process.
3. Restore PostgreSQL.
4. Restore project, Git, and collaboration data.
5. Restore or recreate compiler environments.
6. Deploy compatible application images.
7. Validate permissions and ownership.
8. Run health checks.
9. Test project editing and compilation.
10. Verify collaboration reconnect and recovery.
11. Document discrepancies.

### 16.5 Backup isolation

A compromised production host should not automatically grant unrestricted access to every backup.

Use a separate backup destination and appropriate access controls.

---

## 17. CI/CD and release management

CI/CD should build, test, publish, and deploy identifiable artifacts.

### 17.1 Continuous integration

For every relevant change:

- Run Rust formatting checks.
- Run Rust linting.
- Run Rust tests.
- Run frontend linting and type checking.
- Run frontend tests.
- Build production frontend assets.
- Build application images.
- Validate migrations.
- Run security and dependency checks appropriate to the project.
- Run integration tests for affected services.

Compiler and package-manager changes should include TeX Live integration tests where feasible.

### 17.2 Image publishing

Use explicit release identifiers.

For production, prefer immutable image digests or release tags that cannot silently move to different content.

Do not deploy an unreviewed `latest` tag as the sole source of truth.

### 17.3 Deployment workflow

A typical deployment sequence:

1. Create a release from a tested commit.
2. Build and publish images.
3. Back up the current state when required.
4. Pull the intended image versions.
5. Apply compatible migrations.
6. Recreate the required services.
7. Wait for readiness.
8. Run smoke tests.
9. Verify compilation and collaboration.
10. Record the deployed release identifier.

### 17.4 Rollback

Rollback must consider more than container images.

Check:

- Database schema compatibility.
- Data migrations.
- Collaboration data format compatibility.
- Package environment revisions.
- Artifact format compatibility.
- Configuration changes.

If a migration is destructive or irreversible, define the recovery path before deployment.

---

## 18. Production configuration checklist

Before production deployment:

- [ ] All images use verified pinned versions.
- [ ] No production secret is committed to Git.
- [ ] Database ports are not publicly exposed.
- [ ] Internal services have no unnecessary published ports.
- [ ] The reverse proxy routes HTTP and WebSockets correctly.
- [ ] HTTPS and origin encryption are verified.
- [ ] Session and CSRF settings are correct.
- [ ] CORS and trusted-proxy configuration are restrictive.
- [ ] Compiler workers run with appropriate isolation and quotas.
- [ ] Package workers use approved repositories.
- [ ] Database migrations run through a controlled release step.
- [ ] Persistent volumes are configured and documented.
- [ ] Backups run successfully.
- [ ] Restoration has been tested.
- [ ] Logs avoid credentials and private content.
- [ ] Health checks reflect actual service readiness.
- [ ] Disk and resource monitoring are active.
- [ ] Rate limits and job limits are configured.
- [ ] The deployment can recover from a worker crash.
- [ ] The rollback procedure has been reviewed.

---

## 19. Current dev-VM public serving (2026-10-16, VERIFIED)

This section describes the setup actually running on the dev VM — not the
Docker Compose target above. No Docker exists on this VM (operator-accepted).

**Public hostname:** `https://thotex.gutivanian.id/` → Cloudflare tunnel
(dashboard-managed, added by the operator) → `localhost:3001`.

**Single-origin design:** `thotex-api` serves everything on 127.0.0.1:3001:

| Path | Served by |
|---|---|
| `/` and any SPA route (`/login`, `/projects`, …) | Static SvelteKit build (`apps/web/build`, `index.html` fallback, HTTP 200) |
| `/health`, `/ready` | API handlers |
| `/api/v1/*` | API handlers |
| `/collab`, `/collab/*` | WebSocket reverse proxy → `127.0.0.1:1234` (Hocuspocus) |

The frontend production build uses same-origin defaults: API base = `''`
(relative URLs) and collab URL = `wss://<host>/collab` unless
`VITE_API_URL` / `VITE_COLLAB_URL` are set at build time. Local dev is
unchanged: `vite dev` on 5173 talks to `http://127.0.0.1:3001` and
`ws://127.0.0.1:1234`.

**Static serving:** `crates/api` mounts `tower_http::ServeDir` as the router
fallback (API routes always win). Directory from `THOTEX_WEB_DIR`, default
`/home/hatch/workspace/thotex/apps/web/build`. If the dir has no
`index.html` at startup, the API logs a warning and keeps serving API-only
(a frontend build problem can never take the API down).

**WS proxy:** `crates/api/src/ws_proxy.rs` — minimal bidirectional relay
(axum `WebSocketUpgrade` ↔ `tokio-tungstenite` client). Forwards path and
query unchanged; performs no auth itself (the collab server authenticates
every connection). Upstream from `COLLAB_UPSTREAM`, default
`127.0.0.1:1234`. Verified: valid token → authenticated, garbage token →
rejected, both through `wss://thotex.gutivanian.id/collab`.

**CORS:** allowed origins are `http://127.0.0.1:5173` (local dev) and
`https://thotex.gutivanian.id`.

**Processes (all manual, NOT supervised — they die on VM reboot):**

| Process | Port | Pidfile | Log | Start |
|---|---|---|---|---|
| PostgreSQL 16 | 5432 | — | `/home/hatch/pgsql-thotex/pg.log` | per `/home/hatch/pgsql-thotex/RESTART.txt` (reinstall `postgresql-16` via apt first after a reboot, data dir survives) |
| thotex-api | 3001 | `/home/hatch/workspace/thotex/.api.pid` | `.api.log` | `cd /home/hatch/workspace/thotex && ./target/debug/thotex-api` |
| thotex-worker | — | `/home/hatch/workspace/thotex/.worker.pid` | `.worker.log` | `./target/debug/thotex-worker` (same dir) |
| thotex-collab | 1234 | `services/collab/.collab.pid` | `services/collab/.collab.log` | `cd services/collab && ./node_modules/.bin/tsx src/index.ts` |

Both Rust binaries and the collab service read
`/home/hatch/.config/thotex/pg.env` (mode 600) as the `DATABASE_URL`
fallback.

**Rebuild & redeploy frontend:** `cd apps/web && npm run build`
(adapter-static, `ssr: false`, `fallback: 'index.html'`), then restart
`thotex-api` so it picks up the new `build/` dir (it is read at request
time, so a restart is only needed if the API itself changed).

**Verified 2026-10-16 (public):** `/` → app HTML 200; `/login`,
`/projects`, `/projects/abc` → 200 (SPA fallback); `/health` → ok;
register → login → create project → PUT main.tex → build → SUCCEEDED →
artifact downloads as valid PDF; `wss://…/collab` valid token accepted,
garbage token rejected.

**Known gaps vs the Compose target:** no containers, no reverse-proxy
service (the API itself is the origin), no artifact retention policy, no
process supervision, collab persistence debounce ≤10s.

## 20. Implementation roadmap

### Phase 0 — Deployment proof of concept

Validate:

1. SvelteKit production build.
2. Rust API image.
3. PostgreSQL persistence.
4. Migration execution.
5. WebSocket proxying.
6. TeX Live and XeLaTeX image.
7. Compiler worker isolation.
8. Package-worker environment creation.
9. Artifact storage and access.
10. Restart and recovery behavior.

Record unresolved assumptions and choose the simplest architecture that satisfies the security and durability requirements.

### Phase 1 — Local development

Provide a documented developer setup with:

- Compose services.
- Local configuration example.
- Database migrations.
- Seed data or development account creation.
- Frontend and backend test commands.
- Local compiler test.

Development conveniences must not silently weaken production security.

### Phase 2 — Production containerization

Create:

- Production frontend image.
- Production Rust API image.
- Compiler-worker image.
- Package-worker image.
- Collaboration deployment.
- Persistent storage configuration.
- Health checks.

### Phase 3 — Secure networking

Configure:

- Reverse proxy.
- HTTPS or Cloudflare Tunnel.
- WebSocket routing.
- Private service networks.
- Firewall rules.
- Secure headers.

### Phase 4 — Persistence and recovery

Implement:

- Durable queues.
- Database backups.
- Project and artifact backups.
- Retention policies.
- Restoration procedures.
- Recovery tests.

### Phase 5 — CI/CD and observability

Implement:

- Automated test pipeline.
- Immutable image publishing.
- Controlled deployment.
- Smoke tests.
- Logs and metrics.
- Alerts.
- Rollback documentation.

### Phase 6 — Release readiness

Run the production checklist and verify the entire workflow using a real test project and multiple users.

---

## 21. Definition of Done

Deployment is ready for the initial production release when:

- [ ] The application builds into reproducible, identifiable images.
- [ ] Public access is restricted to intended ingress services.
- [ ] PostgreSQL and workers are not publicly exposed.
- [ ] Persistent data survives ordinary container replacement.
- [ ] Real-time collaboration works through the production proxy.
- [ ] XeLaTeX compilation runs in the intended isolated environment.
- [ ] Package operations preserve immutable environment semantics.
- [ ] Background jobs recover safely from worker restarts.
- [ ] Migrations are controlled and documented.
- [ ] HTTPS and session security have been verified.
- [ ] Backup and restore procedures have been tested.
- [ ] Health checks and monitoring are operational.
- [ ] Production secrets are handled securely.
- [ ] A documented release and rollback process exists.
- [ ] The complete deployment passes smoke and security tests.

**Final instruction to the implementation agent:** Start with the smallest working Compose environment and validate each service boundary. Do not treat a container starting successfully as proof that the deployment is secure, persistent, or recoverable. Verify the complete workflow—including collaborative editing, compilation, package installation, storage, and restoration—before declaring production readiness.

---

## 22. Live dev-VM deployment (2026-10-16, verified; DB moved to Aiven 2026-10-19)

Single-hostname setup on the dev VM (no Docker — operator-accepted). All services bind
`127.0.0.1`; only the API port is exposed through the Cloudflare tunnel.

| Component | Bind | Notes |
|---|---|---|
| `thotex-api` | `127.0.0.1:3001` | Serves the static frontend at `/`, API at `/api/*`, WS proxy at `/collab` |
| `thotex-worker` | — (polls PG) | Serial compiler worker; uploads PDFs to Cloudinary CDN |
| `services/collab` (Hocuspocus) | `127.0.0.1:1234` | Reached publicly only via the API's `/collab` WS proxy |
| Aiven Postgres (managed) | via `127.0.0.1:15433` | `thotex-pg-forwarder` tunnels to Aiven through the egress proxy |
| `thotex-supervisor` | — (daemon) | Refreshes egress-proxy password, supervises the pg-forwarder |
| Frontend | served by API | `apps/web/build` (adapter-static), `THOTEX_WEB_DIR` override |

Database: Aiven Postgres `thotex-thotex.d.aivencloud.com:17640/defaultdb` (since
2026-10-19; previously local PG 16 on :5432). Services read `DATABASE_URL` from
`/home/hatch/.config/thotex/aiven.env` (mode 600); the forwarder listens on
`127.0.0.1:15433`. TLS is `sslmode=require` (encrypted end-to-end; hostname
verification impossible through the local forwarder).
Connections: the plan caps them for every service together, so the pools stay
small — API 8 (`THOTEX_DB_MAX_CONNECTIONS`), worker 3 plus one LISTEN
connection, collab 5.

Artifacts: worker keeps the local copy under `artifacts/<build_id>/output.pdf` and
(best-effort) uploads to Cloudinary (`CLOUDINARY_URL` in
`/home/hatch/.config/thotex/cloudinary.env`, mode 600); `builds.artifact_url`
holds the CDN `secure_url`. The API's `GET /builds/{id}/artifact` redirects (302)
to the CDN URL when present, else serves the local file.

Public ingress: `https://thotex.gutivanian.id` → Cloudflare tunnel (dashboard-managed
public hostname) → `localhost:3001`. Verified 2026-10-16: `/` returns the app HTML,
`/health` ok, and `wss://thotex.gutivanian.id/collab` authenticates valid session
tokens while rejecting garbage tokens.

Manual process management (NOT supervised — dies on VM reboot; restart in this order):
```bash
# 1. Supervisor (starts pg-forwarder on :15433)
/home/hatch/bin/thotex-supervisor > /dev/null 2>&1 & echo $! > /home/hatch/workspace/thotex/.supervisor.pid
# 2. API + worker (need DATABASE_URL; worker also needs CLOUDINARY_URL)
cd /home/hatch/workspace/thotex
set -a; . /home/hatch/.config/thotex/aiven.env; set +a
./target/debug/thotex-api > .api.log 2>&1 & echo $! > .api.pid
set -a; . /home/hatch/.config/thotex/cloudinary.env; set +a
./target/debug/thotex-worker > .worker.log 2>&1 & echo $! > .worker.pid
# 3. collab service (needs DATABASE_URL)
cd services/collab && ./node_modules/.bin/tsx src/index.ts > .collab.log 2>&1 & echo $! > .collab.pid
```
CORS allows `http://127.0.0.1:5173` (local dev) and `https://thotex.gutivanian.id`.
The frontend uses same-origin API/WS URLs in production builds (`VITE_API_URL` /
`VITE_COLLAB_URL` unset) and localhost defaults under `vite dev`.

Auto-recovery: `/home/hatch/bin/thotex-recover` (cron `@reboot` + `*/5`) ensures the
supervisor, API, worker, and collab are running; idempotent, flock-guarded.

### 22.1 Reboot recovery notes (learned 2026-10-17)

Only `/home` survives a VM reboot/replacement. After a reboot, in order:

1. **`/home/hatch` traverse bit**: the reboot resets `/home/hatch` to `rwxrws---`,
   which locks out the `postgres` user (data dir) and the `nobody` compiler user.
   Restore world-traverse (pre-reboot state):
   `chmod o+x /home/hatch`  →  `drwxrwx--x`. No read access is granted.
2. **PostgreSQL binaries**: apt packages live outside `/home`; reinstall if missing:
   `apt-get update && apt-get install -y postgresql-16`, then start per
   `/home/hatch/pgsql-thotex/RESTART.txt`
   (`su -s /bin/bash postgres -c '/usr/lib/postgresql/16/bin/pg_ctl -D /home/hatch/pgsql-thotex/data -l /home/hatch/pgsql-thotex/pg.log start'`).
3. **Python helpers**: `psycopg2-binary` installed via `pip --break-system-packages`
   is also wiped; reinstall when needed.
4. **Tunnel**: `/home/hatch/bin/vm-heal` is idempotent — it restores crontab,
   starts cron + sshd, and ensures the tunnel-keeper (which then brings up
   cloudflared itself). Verify edge `CONNECT region1.v2.argotunnel.com:7844`
   returns 200 from your session before touching tunnel components.
5. Then start the ThoTeX stack per §22 (PG → API → worker → collab).

### 22.2 Second-reboot lessons (2026-10-17 ~01:54, two reboots in ~90 min)

- **Fresh apt install = new postgres uid.** The reinstall created `postgres` as
  uid 103 while the data dir was owned by uid 104 (previous install). Fix:
  `chown -R postgres:postgres /home/hatch/pgsql-thotex/data /home/hatch/pgsql-thotex/pg.log`
  and delete the stale `postmaster.pid` before starting.
- **Platform os-intent replay holds the apt lock after boot** (reinstalls
  recorded packages; its `apt-get update` can hang for 5+ min on
  `mirror.cogentco.com`). It is fail-open — safe to kill the stuck child, but
  NEVER `pkill -f` with a pattern that matches your own command line (use
  `[b]racket` patterns). Run `dpkg --configure -a` after killing.
- **Mirror path differs per host**: `mirror.cogentco.com/pub/linux/ubuntu`
  becomes `archive.ubuntu.com/ubuntu` (no `/pub/linux` prefix) — replacing
  only the host produces a 404 repo. Fix both parts with sed.

### 22.3 TeX tools (2026-10-21)

The code check, version comparison, exports, SVG figures and snippet
previews use TeX Live programs that scheme-small does not include. Install
them once with `deploy/dev/install-tex-tools.sh` (tlmgr into
/home/hatch/texlive, so they survive reboots). ODT export also needs `zip`
from apt, which a reboot removes. `GET /api/v1/tex/tools` shows what the API
finds; the API reads TeX Live from `THOTEX_TEXBIN` (default
`/home/hatch/texlive/2026/bin/x86_64-linux`).

### 22.3a Sign in with GitHub (2026-10-22)

Each user connects their own GitHub account ("Continue with GitHub") and
picks their own repositories ("Choose repositories"), like Vercel. Behind it
is the platform's GitHub App, registered once by the operator:

- **One click (recommended):** sign in as the operator → account menu →
  **Settings** → **Set up GitHub App**. GitHub shows a prefilled "Create GitHub App" form
  (permissions: Contents and Administration read/write, Metadata read;
  callback, setup and redirect URLs on `THOTEX_PUBLIC_URL`); after Create,
  ThoTeX receives the app's credentials (manifest flow) and stores them in
  `app_settings` (key `github_app`), then GitHub asks where to install it
  and returns to Settings. Other users never see this button.
  The operator is the first account on the server (accounts on reserved
  test domains such as `.test` / `.local` skipped), or anyone listed in
  `THOTEX_ADMIN_EMAILS` (comma-separated).
- **Or by hand:** `THOTEX_GITHUB_CLIENT_ID`, `THOTEX_GITHUB_CLIENT_SECRET`
  (and `THOTEX_GITHUB_APP_SLUG` for the install link) in the API's
  environment. These win over `app_settings`. An OAuth app works too
  (no slug, scope `repo`, access to all of the user's repositories).

The app's user tokens last 8 hours; the browser renews them through
`POST /api/v1/github/oauth/refresh` (the client secret stays on the server).
Tokens stay in the user's browser; the server stores none. To remove the
app: delete it on GitHub and `DELETE FROM app_settings WHERE key='github_app'`.

### 22.4 Two deployments, one code base (2026-10-22)

ThoTeX runs either on a host (this dev VM) or in containers
(`deploy/docker/`, see its README). The worker's `THOTEX_SANDBOX` selects
the compile isolation:

| Value | Isolation |
|---|---|
| `auto` (default) | bubblewrap when it works; inside a container without it, the container |
| `bwrap` | bubblewrap, or the worker refuses to start |
| `container` | the container (internal network, read-only root, minimal capabilities, memory / CPU / PID limits) |
| `off` | none (development only) |

Every mode keeps the drop to `nobody` and per-process setrlimit limits
(`THOTEX_COMPILE_MEMORY_MB` default 3072, `THOTEX_COMPILE_FILE_MB` 512,
`THOTEX_COMPILE_PROCESSES` 512). The first line of every build log names the
sandbox and the limits. The API reads TeX Live from `THOTEX_TEXBIN` and
`THOTEX_TEXMF` (colon-separated trees; defaults cover an install-tl tree and
the Debian packaged layout).
