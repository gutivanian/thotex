# ThoTeX — Observability, Logging & Monitoring

**File:** `docs/OBSERVABILITY.md`  
**Status:** Proposed — pending implementation validation  
**Scope:** Frontend, Rust API, database, collaboration, compiler workers, package workers, Git operations, and deployment infrastructure.

**Related documents:** `MASTER_SPECIFICATION.md`, `AGENTS.md`, `docs/API.md`, `docs/DATABASE.md`, `docs/SECURITY.md`, `docs/COMPILER_ARCHITECTURE.md`, `docs/COLLABORATION_ARCHITECTURE.md`, `docs/PACKAGE_MANAGER.md`, `docs/DEPLOYMENT.md`, `docs/TESTING_STRATEGY.md`.

---

## 1. Purpose

This document defines how ThoTeX collects, correlates, and presents operational information.

ThoTeX consists of multiple components that cooperate to provide one user-facing workflow. A request may pass through the frontend, Rust API, database, job queue, compiler worker, artifact storage, and PDF viewer. Real-time editing may also involve a separate collaboration service.

When something fails, operators must be able to answer:

- Which operation failed?
- Which user-facing request initiated it?
- Which service encountered the failure?
- Was the failure transient or persistent?
- Did the operation partially modify data?
- Can the operation be retried safely?
- Did the failure affect one project or multiple users?
- Is the system approaching a resource limit?
- Is user data safe?

Observability must support troubleshooting without unnecessarily collecting private document content or credentials.

## 2. Core principles

1. Use structured logs rather than unstructured strings alone.
2. Correlate related operations across service boundaries.
3. Record meaningful state transitions.
4. Measure latency, failures, saturation, and queue backlog.
5. Separate operational telemetry from audit records.
6. Never log secrets or full private document content by default.
7. Keep health checks lightweight and reliable.
8. Make telemetry failure non-fatal for ordinary application behavior where safe.
9. Use bounded metric labels to prevent unbounded cardinality.
10. Set explicit retention and access policies.
11. Prefer actionable alerts over noisy notifications.
12. Document how to investigate common incidents.

## 3. Observability model

ThoTeX should use three primary forms of telemetry.

<box gap={3}>
  <row align=start gap={3}>
    <box background="surface-secondary" radius="lg" padding={3}>
      <icon name="file-text" size="xl" />
    </box>
    <box flex="1" gap={1}>
      **Logs**

      Explain discrete events and failures, such as a build timing out, a Git operation being rejected, or a database transaction failing.
    </box>
  </row>
  <divider color="subtle" />
  <row align=start gap={3}>
    <box background="surface-secondary" radius="lg" padding={3}>
      <icon name="chart-no-axes-combined" size="xl" />
    </box>
    <box flex="1" gap={1}>
      **Metrics**

      Show aggregate behavior over time: request latency, compilation failures, queue depth, CPU usage, memory consumption, and disk capacity.
    </box>
  </row>
  <divider color="subtle" />
  <row align=start gap={3}>
    <box background="surface-secondary" radius="lg" padding={3}>
      <icon name="route" size="xl" />
    </box>
    <box flex="1" gap={1}>
      **Traces**

      Connect related operations across services, helping operators identify where time was spent and where a request failed.
    </box>
  </row>
</box>

These signals complement one another. Logs provide details, metrics reveal patterns, and traces help connect a multi-service operation.

## 4. Proposed observability stack

Start with a small, self-hostable stack. Validate resource usage before enabling every component in a small deployment.

| Concern | Proposed technology | Purpose |
|---|---|---|
| Application logs | Structured JSON to stdout/stderr | Container-friendly logging |
| Metrics instrumentation | Prometheus-compatible metrics | Application and infrastructure metrics |
| Metrics storage | Prometheus | Time-series collection |
| Dashboards | Grafana | Operational dashboards |
| Distributed tracing | OpenTelemetry instrumentation | Cross-service request tracing |
| Trace storage | Jaeger or an OpenTelemetry-compatible backend | Trace search and inspection |
| Host/container metrics | Node Exporter and cAdvisor, where appropriate | Resource monitoring |
| Alerting | Prometheus Alertmanager or equivalent | Route actionable alerts |

These are proposed defaults, not mandatory dependencies. ThoTeX must keep application telemetry independent of any one dashboard or storage vendor.

For a resource-constrained single-host deployment, begin with structured logs, essential metrics, and a small set of dashboards. Add distributed tracing once request correlation and service boundaries are established.

## 5. Request and operation correlation

### 5.1 Correlation identifiers

Use distinct identifiers for different concepts:

- `request_id`: identifies an HTTP request.
- `trace_id`: identifies a distributed trace.
- `span_id`: identifies an individual traced operation.
- `job_id`: identifies an asynchronous build or package operation.
- `project_id`: identifies the affected project where necessary.
- `operation_id`: identifies a multi-step Git or package operation when it has a lifecycle of its own.

Use existing domain identifiers wherever possible rather than inventing several overlapping identifiers.

### 5.2 Request lifecycle

For HTTP requests:

1. Accept a validated incoming trace context if supported.
2. Generate a request identifier when none is present.
3. Record the request method, route template, status code, and duration.
4. Propagate trace context to supported internal services.
5. Return a safe request identifier to the client when useful for support.
6. Record errors with the same correlation identifiers.

Do not trust a client-provided identifier as proof of user identity or authorization.

### 5.3 Asynchronous work

A build request may return before compilation begins. The compiler worker therefore cannot rely on the original HTTP request remaining active.

Persist the job ID and the relevant trace context or trace link when the job is created. When a worker processes the job, create a new trace or continue the supported trace context according to the tracing system's asynchronous-operation model.

Keep job correlation durable even when the tracing backend is unavailable.

### 5.4 WebSocket correlation

For collaboration connections, record:

- Connection establishment.
- Authenticated principal reference.
- Authorized project/document reference.
- Connection duration.
- Disconnect reason where known.
- Reconnection and protocol errors.
- Update processing latency.

Avoid creating a log entry for every cursor movement or keystroke. Use aggregate metrics and sampled diagnostic events for high-frequency activity.

---

## 6. Structured logging

### 6.1 Log format

Use JSON in production, with consistent field names across Rust services and workers.

Example:

```json
{
  "timestamp": "2026-10-16T12:00:00Z",
  "level": "ERROR",
  "service": "compiler-worker",
  "event": "build_failed",
  "request_id": "req_example",
  "trace_id": "trace_example",
  "job_id": "job_example",
  "project_id": "project_example",
  "error_code": "COMPILER_TIMEOUT",
  "duration_ms": 120000
}
```

This is an illustrative schema. IDs are placeholders, not actual production values.

### 6.2 Required fields

Where applicable, include:

- Timestamp in UTC.
- Severity.
- Service name.
- Service version or release identifier.
- Environment.
- Event name.
- Request or operation correlation identifier.
- Error code.
- Duration.
- Relevant domain identifier.

Avoid filling every log line with every possible field. Include fields appropriate to the event.

### 6.3 Severity levels

| Level | Use |
|---|---|
| `TRACE` | Very detailed diagnostics, normally disabled in production |
| `DEBUG` | Troubleshooting details |
| `INFO` | Meaningful lifecycle events |
| `WARN` | Recoverable problems or unusual conditions |
| `ERROR` | Operation failure requiring investigation |
| `FATAL` | Unrecoverable process-level failure, where supported |

Do not log every ordinary API request at `WARN` or `ERROR`.

### 6.4 Error codes

Use stable, machine-readable error codes shared with the API contract where applicable.

Examples:

- `AUTH_SESSION_EXPIRED`
- `PROJECT_ACCESS_DENIED`
- `PROJECT_FILE_CONFLICT`
- `BUILD_QUEUE_UNAVAILABLE`
- `COMPILER_TIMEOUT`
- `COMPILER_PROCESS_FAILED`
- `ARTIFACT_PUBLISH_FAILED`
- `GIT_REMOTE_REJECTED`
- `PACKAGE_INSTALL_FAILED`
- `COLLABORATION_CONNECTION_FAILED`

Error codes should identify the category of failure, not embed private content or arbitrary exception messages.

### 6.5 Logging rules

- Do not log passwords, cookies, access tokens, or private keys.
- Redact secrets in URLs and connection strings.
- Do not log full LaTeX source by default.
- Do not log full Git credentials or credential-bearing remote URLs.
- Do not record entire environment variable sets.
- Avoid logging request bodies for file-editing endpoints.
- Sanitize control characters when displaying untrusted log content.
- Limit repetitive error logging during an outage.

A compiler log may contain source excerpts or file paths. Apply project authorization and retention rules before exposing it to users or operators.

---

## 7. Metrics design

### 7.1 Metric naming

Use stable names and units.

Examples:

```text
http_server_requests_total
http_server_request_duration_seconds
db_pool_connections
collaboration_connections_active
collaboration_update_duration_seconds
build_jobs_total
build_queue_depth
build_queue_wait_duration_seconds
build_duration_seconds
build_failures_total
package_operations_total
package_operation_duration_seconds
git_operations_total
artifact_storage_bytes
```

Names are illustrative. Follow the chosen instrumentation library's conventions.

### 7.2 Cardinality control

Never use unbounded identifiers as metric labels.

Avoid labels such as:

- `user_id`
- `project_id`
- `document_id`
- `request_id`
- Full file path
- Arbitrary exception text

Use bounded labels such as:

- `service`
- `route_template`
- `method`
- `status_class`
- `engine`
- `operation_type`
- `result`
- `error_code` from a controlled enumeration

Use logs and traces for individual request investigation.

### 7.3 Request metrics

Measure:

- Request count.
- Request duration.
- Error rate.
- Active requests where useful.
- Rate-limit events.

Break down by route template and bounded status labels, not raw URLs containing IDs.

### 7.4 Database metrics

Monitor:

- Connection pool utilization.
- Acquisition wait time.
- Query duration where instrumentation permits.
- Connection errors.
- Transaction failures.
- Database availability.
- Storage growth.

Avoid enabling expensive query-level logging globally without evaluating the overhead and privacy implications.

### 7.5 Collaboration metrics

Monitor:

- Active connections.
- Connection failures.
- Reconnection rate.
- Update-processing latency.
- Persistence latency.
- Authentication and authorization failures.
- Document synchronization errors.

If document size is measured, use aggregate histograms or buckets rather than document IDs as labels.

### 7.6 Compiler metrics

Monitor:

- Submitted builds.
- Completed builds.
- Failed builds.
- Cancelled builds.
- Timed-out builds.
- Queue depth.
- Queue wait duration.
- Compilation duration.
- Worker utilization.
- CPU and memory consumption.
- Temporary disk usage.
- Artifact publication failures.

Separate queue wait time from actual compilation time. Otherwise, a congested queue may look like a slow compiler.

### 7.7 Package-manager metrics

Monitor:

- Package search request volume.
- Environment preparation duration.
- Package operation outcomes.
- Repository fetch failures.
- Environment validation failures.
- Publication failures.
- Storage consumed by environment revisions.

Do not use arbitrary package names as metric labels if this creates uncontrolled cardinality.

### 7.8 Git metrics

Monitor:

- Operation counts by type.
- Operation duration.
- Failure counts by stable error category.
- Timeout counts.
- Repository size buckets where useful.
- Remote operation failures.

Never include credential-bearing remote URLs in metric labels.

---

## 8. Distributed tracing

### 8.1 Scope

Trace the workflows that cross service boundaries:

- Authentication and project access.
- Project file operations.
- Collaboration persistence.
- Build submission and scheduling.
- Compiler execution and artifact publication.
- Package installation and environment publication.
- Git operations.
- Backup and restoration jobs where instrumentation is practical.

### 8.2 Trace structure

A compilation trace may conceptually contain:

```text
POST /api/v1/projects/{project_id}/builds
  ├── authorize_project
  ├── create_source_snapshot
  ├── persist_build_job
  └── enqueue_job

compiler-worker
  ├── acquire_job_lease
  ├── prepare_workspace
  ├── execute_xelatex
  ├── validate_artifacts
  └── publish_artifacts
```

Asynchronous operations may form separate traces linked to the initiating request rather than one continuously open trace.

### 8.3 Span attributes

Use bounded, non-sensitive attributes:

- Service name.
- Operation type.
- Compiler engine.
- Build result.
- Environment revision identifier where appropriate.
- Retry count.
- Duration.

Avoid putting full document content, user secrets, or arbitrary file paths into trace attributes.

### 8.4 Sampling

Sampling should preserve enough information for routine troubleshooting without creating excessive cost.

A reasonable policy is to:

- Record metrics for all requests.
- Retain errors and slow traces at a higher priority where supported.
- Sample ordinary successful traces.
- Avoid sampling policies that expose sensitive request data.
- Adjust sampling under high load.

Tail-based sampling is optional and should be introduced only if its additional infrastructure is justified.

---

## 9. Health and readiness

Use health endpoints and process checks appropriate to each service.

### 9.1 Liveness

Answers: “Is the process running and capable of continuing?”

A liveness check should not fail merely because a dependency is temporarily unavailable, unless the process is genuinely unable to recover.

### 9.2 Readiness

Answers: “Can this service accept its intended workload?”

Examples:

- API readiness may depend on required database connectivity.
- Collaboration readiness may depend on required persistence.
- A compiler worker may be healthy but temporarily unavailable for new jobs because it reached its configured concurrency limit.

### 9.3 Dependency checks

Keep dependency diagnostics separate from public liveness endpoints.

Do not expose database credentials, internal hostnames, raw exception details, or internal network topology through public health responses.

### 9.4 Alert on sustained conditions

A single failed probe may be transient. Use thresholds, durations, and supporting signals to avoid noisy alerts.

---

## 10. Dashboards

Create a small number of purpose-driven dashboards.

### 10.1 Platform overview

Show:

- Service availability.
- HTTP traffic and latency.
- Error rates.
- CPU and memory.
- Disk capacity.
- Database health.
- Active collaboration connections.
- Queue depth.

### 10.2 Compiler operations

Show:

- Build submissions.
- Queue wait time.
- Build duration.
- Success/failure/timeout rates.
- Active workers.
- Worker resource consumption.
- Artifact publication failures.

### 10.3 Collaboration

Show:

- Active connections.
- Connection failures.
- Reconnection rate.
- Update latency.
- Persistence latency.
- Synchronization errors.

### 10.4 Database

Show:

- Connection pool utilization.
- Connection failures.
- Query latency.
- Database storage growth.
- Backup success and freshness.

### 10.5 Package manager

Show:

- Operation outcomes.
- Environment preparation duration.
- Repository availability.
- Validation and publication failures.
- Environment storage usage.

Dashboards must answer operational questions, not simply display every available metric.

---

## 11. Alerting

Alert on conditions that require investigation or action.

Suggested initial alerts:

| Alert | Example trigger | Response |
|---|---|---|
| API unavailable | Readiness fails persistently | Inspect process, proxy, and database |
| Elevated API errors | Error rate exceeds baseline | Inspect correlated logs and traces |
| Database unavailable | Connectivity fails persistently | Inspect database health and storage |
| Build queue backlog | Queue depth or wait time remains high | Inspect worker capacity and failure rates |
| Compiler timeouts elevated | Timeout ratio rises above baseline | Inspect resource usage and project characteristics |
| Collaboration degradation | Connection or update failures rise | Inspect service, proxy, and persistence |
| Disk pressure | Free space approaches critical threshold | Inspect artifacts, logs, and environment revisions |
| Backup stale | No successful backup within the defined window | Investigate backup pipeline |
| Package publication failures | Repeated environment publication errors | Inspect worker and storage consistency |

Thresholds and evaluation windows must be configured using observed workloads and operational objectives.

Do not treat illustrative alert conditions as verified production thresholds.

### 11.1 Alert severity

Use a documented severity scheme, for example:

- **Critical:** significant user-facing outage or imminent data-loss risk.
- **High:** major feature degradation or sustained failure.
- **Warning:** rising resource pressure or recoverable degradation.
- **Informational:** expected operational event.

### 11.2 Alert quality

Every alert should document:

- What it detects.
- Why it matters.
- The evaluation window.
- The owner or response channel.
- Initial diagnostic steps.
- Conditions for resolution.

Avoid alerts that cannot lead to a meaningful action.

---

## 12. Audit logs versus operational logs

Audit events and operational logs serve different purposes.

**Operational logs** help diagnose technical behavior. They may be short-lived and verbose.

**Audit events** record security- or governance-relevant actions, such as:

- Login and logout events where required.
- Workspace membership changes.
- Permission changes.
- Project deletion.
- Git remote configuration changes.
- Credential configuration changes.
- Package environment publication.
- Administrative actions.

Audit records must follow the audit requirements in `docs/SECURITY.md` and `docs/DATABASE.md`.

They should be protected from unauthorized modification and retained according to a documented policy.

Do not use ordinary application logs as the sole authoritative record for security-sensitive changes.

---

## 13. Privacy and access control

Telemetry can reveal project names, file paths, usage patterns, and potentially source content.

Requirements:

- Restrict dashboards and log search to authorized operators.
- Avoid collecting private source text unless explicitly required.
- Redact secrets before export.
- Define retention periods.
- Protect telemetry in transit and at rest where supported.
- Review third-party telemetry destinations before enabling them.
- Ensure user-facing error reports do not expose internal stack traces.
- Apply project authorization when showing build logs and artifacts to users.

If a hosted telemetry service is introduced later, document what data leaves the self-hosted environment and obtain any required consent.

---

## 14. Retention and storage management

Define separate retention policies for:

- Application logs.
- Security audit records.
- Metrics.
- Distributed traces.
- Compiler logs.
- Build artifacts.
- Package-operation logs.

Retention depends on storage capacity, debugging requirements, privacy commitments, and applicable obligations.

Implement log rotation or a bounded log backend. Docker's default logging behavior must not be allowed to consume the entire host disk.

For metrics and traces, monitor storage growth and configure retention deliberately.

Deleting telemetry must not accidentally delete project source files, Git history, or build artifacts that remain within their own retention requirements.

---

## 15. Failure behavior

Telemetry infrastructure must not become a new source of application outages.

### 15.1 Logging failure

If log forwarding is temporarily unavailable, the application should continue when safe, using the configured local output and bounded buffering behavior.

Do not allow unlimited in-memory log queues.

### 15.2 Metrics failure

A metrics endpoint or collector outage should not prevent normal editing, compilation, or package operations.

### 15.3 Tracing failure

Trace export should use bounded buffers and timeouts. Export failures should not indefinitely block user requests.

### 15.4 Alerting failure

Monitor the monitoring system itself where feasible. Document how operators discover incidents when the primary alerting path is unavailable.

---

## 16. Rust implementation guidance

Use a consistent logging and tracing approach across Rust crates and workers.

A likely stack is:

- `tracing` for spans and events.
- `tracing-subscriber` for subscriber configuration and structured output.
- An OpenTelemetry integration if distributed tracing is enabled.
- Prometheus-compatible instrumentation where appropriate.

Validate library versions and compatibility before adding dependencies.

### 16.1 Instrumentation boundaries

Instrument meaningful operations:

- HTTP request handling.
- Database transaction boundaries.
- Job submission and processing.
- Compiler process lifecycle.
- Git subprocess lifecycle.
- Package installation and publication.
- Artifact storage operations.

Avoid creating a span for every tiny helper function.

### 16.2 Error handling

Record errors at the boundary where useful context becomes available.

Avoid logging the same error at every layer, producing many duplicate stack traces for one failure.

Keep internal diagnostics separate from safe client-facing error messages.

### 16.3 Async tasks

Ensure background tasks have enough correlation context to be diagnosed independently from the request that initiated them.

---

## 17. Frontend observability

The frontend should capture enough information to diagnose UI and network failures without recording document content.

Potential events:

- Application initialization failure.
- API request failure.
- WebSocket connection failure.
- Collaboration reconnection.
- Build submission failure.
- PDF rendering failure.
- Unexpected application exception.

Requirements:

- Do not record every keystroke.
- Do not capture full editor buffers.
- Do not capture authentication tokens or cookies.
- Avoid transmitting sensitive URL query parameters.
- Make diagnostic reporting resilient to offline operation.
- Provide a request or operation identifier when support needs to correlate a user report.

Browser error reporting should be configurable, and external collection must be documented.

---

## 18. Incident response workflow

When an incident occurs:

1. Identify the affected feature and approximate time window.
2. Check platform and service dashboards.
3. Find relevant request IDs, trace IDs, or job IDs.
4. Inspect correlated logs and state transitions.
5. Identify whether the issue is caused by application logic, infrastructure, resource exhaustion, or a dependency.
6. Protect user data before attempting recovery.
7. Apply a reversible mitigation where possible.
8. Verify recovery through health checks and a representative user workflow.
9. Record the root cause and corrective actions.

Do not repeatedly retry a non-idempotent operation merely because its outcome is unclear.

For build or package operations, inspect durable operation state before retrying.

---

## 19. Troubleshooting playbooks

### 19.1 Build remains queued

Check:

- Queue depth.
- Worker readiness.
- Worker lease acquisition.
- Database connectivity.
- Resource limits.
- Queue consumer errors.

Do not immediately increase concurrency; first determine why existing workers are not progressing.

### 19.2 Build starts but never completes

Check:

- Job state transitions.
- Worker heartbeat or lease.
- Compiler process status.
- Timeout enforcement.
- Child process cleanup.
- Worker memory and CPU.
- Temporary disk capacity.

Confirm that a worker crash cannot leave the job permanently stuck in `RUNNING`.

### 19.3 Build succeeds but PDF is unavailable

Check:

- Artifact validation.
- Artifact publication.
- Storage permissions.
- Database artifact metadata.
- Download authorization.
- Reverse proxy routing.
- Client-side PDF rendering errors.

### 19.4 Collaboration repeatedly disconnects

Check:

- Reverse proxy WebSocket settings.
- Session expiry.
- Service restarts.
- Network timeouts.
- Connection limits.
- Collaboration persistence latency.
- Browser reconnect behavior.

### 19.5 Edits appear to disappear

Check:

- Client synchronization state.
- Acknowledged update persistence.
- Reconnection and replay.
- Snapshot creation.
- Source-file materialization.
- Concurrent write handling.
- Collaboration service logs.

Do not overwrite the current state with an older file until the durable collaboration state and available recovery points have been investigated.

### 19.6 Package installation fails

Check:

- Approved repository availability.
- Package metadata.
- Dependency resolution.
- Worker resource usage.
- Environment validation.
- Atomic publication state.
- Existing environment revision.

Ensure the previous working environment remains usable after a failed update.

### 19.7 Disk usage increases unexpectedly

Check:

- Compiler temporary directories.
- Build artifact retention.
- Package environment revisions.
- Git repository growth.
- Container logs.
- Docker image cache.

Only remove data that is known to be safe to delete under the relevant retention policy.

---

## 20. Implementation roadmap

### Phase 0 — Logging foundation

- Standardize log field names.
- Add service names and release identifiers.
- Define safe error codes.
- Establish request and job correlation.
- Verify that secrets and source content are not logged.

### Phase 1 — Core metrics

- HTTP request count and latency.
- API error rates.
- Database connection pool.
- Build queue depth and outcomes.
- Compiler duration and failures.
- Disk and memory monitoring.

### Phase 2 — Collaboration and package operations

- Connection and synchronization metrics.
- Package-operation lifecycle metrics.
- Git operation metrics.
- Worker health and recovery indicators.

### Phase 3 — Dashboards and alerting

- Platform overview.
- Compiler operations.
- Collaboration health.
- Database and storage health.
- Backup freshness.
- Actionable alert rules.

### Phase 4 — Distributed tracing

- Instrument API boundaries.
- Propagate trace context where supported.
- Correlate asynchronous jobs.
- Instrument worker operations.
- Establish sampling and retention policies.

### Phase 5 — Operational verification

- Simulate a compiler timeout.
- Restart a worker during a disposable job.
- Interrupt collaboration connectivity.
- Simulate database unavailability.
- Verify disk-pressure alerts.
- Test the incident playbooks.

---

## 21. Definition of Done

Observability is ready for initial production use when:

- [ ] All major services emit structured logs.
- [ ] Request and job correlation works across asynchronous boundaries.
- [ ] Secrets and private source content are excluded by default.
- [ ] Core API, database, collaboration, compiler, and package metrics are available.
- [ ] Dashboards show service health and resource saturation.
- [ ] Alerts cover important user-facing failures and data-loss risks.
- [ ] Health checks distinguish liveness from readiness.
- [ ] Log and telemetry retention are bounded.
- [ ] Telemetry failure does not unnecessarily block core application workflows.
- [ ] Operators can investigate a failed build from its job ID.
- [ ] Operators can investigate collaboration failures without capturing every edit.
- [ ] Incident playbooks have been exercised in a test environment.

**Final instruction to the implementation agent:** Start with consistent structured logs, request/job correlation, and a small set of actionable metrics. Add dashboards, alerting, and tracing incrementally. Observability must improve diagnosis without leaking user documents, credentials, or other sensitive information.
