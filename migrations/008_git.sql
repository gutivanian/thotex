-- ThoTeX — git clone/push over HTTPS and branches. Idempotent and additive.

-- Personal access tokens for git over HTTPS (HTTP Basic password). Only a
-- SHA-256 hash is stored; the token is shown once when created.
create table if not exists git_tokens (
    id uuid primary key default gen_random_uuid(),
    user_id uuid not null references users(id) on delete cascade,
    token_hash text not null unique,
    label text not null default '',
    created_at timestamptz not null default now(),
    last_used_at timestamptz
);
create index if not exists git_tokens_user_idx on git_tokens (user_id);

-- Per project: the commit of `main` that matches the project files as of
-- the last export or import. A push to `main` is merged into the project
-- three-way against it.
create table if not exists git_state (
    project_id uuid primary key references projects(id) on delete cascade,
    synced_commit text,
    updated_at timestamptz not null default now()
);
