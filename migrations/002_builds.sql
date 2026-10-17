-- ThoTeX Phase 1 — builds table (compiler job queue).
-- The worker claims QUEUED rows with SELECT ... FOR UPDATE SKIP LOCKED.
-- `attempts` supports crash recovery: a job stuck in PREPARING/RUNNING when the
-- worker restarts is requeued once (attempts 0 -> 1); a second crash marks it
-- FAILED with error_code 'WORKER_CRASH'.

create table builds (
    id uuid primary key default gen_random_uuid(),
    project_id uuid not null references projects(id) on delete cascade,
    status text not null default 'QUEUED'
        check (status in (
            'QUEUED', 'PREPARING', 'RUNNING',
            'SUCCEEDED', 'FAILED',
            'TIMED_OUT', 'CANCEL_REQUESTED', 'CANCELLED'
        )),
    engine text not null default 'xelatex',
    root_file text not null default 'main.tex',
    log text not null default '',
    error_code text,
    artifact_path text,
    source_hash text,
    attempts integer not null default 0,
    created_at timestamptz not null default now(),
    started_at timestamptz,
    completed_at timestamptz
);

-- Build history per project (newest first).
create index builds_project_created_idx on builds (project_id, created_at desc);

-- Worker poll: find the oldest QUEUED job.
create index builds_status_created_idx on builds (status, created_at);
