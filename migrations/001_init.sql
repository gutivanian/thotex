-- ThoTeX Phase 0 — initial schema
-- Migrations are the source of truth for the schema (API scaffold agent must not drift from these).

create extension if not exists pgcrypto;

create table users (
    id uuid primary key default gen_random_uuid(),
    email text unique not null,
    password_hash text not null,
    created_at timestamptz not null default now()
);

create table sessions (
    id uuid primary key default gen_random_uuid(),
    user_id uuid not null references users(id) on delete cascade,
    token_hash text not null unique,
    expires_at timestamptz not null,
    created_at timestamptz not null default now()
);
create index sessions_token_hash_idx on sessions (token_hash);

create table projects (
    id uuid primary key default gen_random_uuid(),
    owner_id uuid not null references users(id) on delete cascade,
    name text not null,
    created_at timestamptz not null default now()
);

create table files (
    id uuid primary key default gen_random_uuid(),
    project_id uuid not null references projects(id) on delete cascade,
    path text not null,
    content text not null default '',
    updated_at timestamptz not null default now(),
    unique (project_id, path)
);
create index files_project_id_idx on files (project_id);
