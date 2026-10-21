-- ThoTeX — draft builds, per-user tags / archive / trash, linked files.
-- Idempotent and additive.

-- Draft mode: graphics replaced by boxes for a faster compile.
alter table builds add column if not exists draft boolean not null default false;

-- Tags are personal: each user organizes the projects they can see.
create table if not exists tags (
    id uuid primary key default gen_random_uuid(),
    user_id uuid not null references users(id) on delete cascade,
    name text not null,
    color text not null default '',
    created_at timestamptz not null default now(),
    unique (user_id, name)
);
create table if not exists project_tags (
    tag_id uuid not null references tags(id) on delete cascade,
    project_id uuid not null references projects(id) on delete cascade,
    primary key (tag_id, project_id)
);
create index if not exists project_tags_project_idx on project_tags (project_id);

-- Archive and trash are personal too (as in Overleaf): a collaborator
-- archiving or trashing a shared project only hides it for themselves.
create table if not exists user_project_state (
    user_id uuid not null references users(id) on delete cascade,
    project_id uuid not null references projects(id) on delete cascade,
    archived boolean not null default false,
    trashed_at timestamptz,
    primary key (user_id, project_id)
);

-- Linked files: a project file whose content comes from a URL or from a file
-- (or the compiled PDF) of another project, refreshed on demand.
create table if not exists linked_files (
    project_id uuid not null references projects(id) on delete cascade,
    path text not null,
    source_kind text not null check (source_kind in ('url', 'project_file', 'project_output')),
    source_url text,
    source_project uuid references projects(id) on delete set null,
    source_path text,
    created_by uuid references users(id) on delete set null,
    refreshed_at timestamptz,
    primary key (project_id, path)
);
