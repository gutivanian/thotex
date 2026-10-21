-- ThoTeX — incremental builds, project main document, tracked changes,
-- GitHub sync. Idempotent and additive.

-- Builds: `clean` asks the worker to drop the project's compile cache first
-- ("Recompile from scratch"); `cached` records whether the previous run's
-- outputs (.aux, .toc, .bbl …) were reused.
alter table builds add column if not exists clean boolean not null default false;
alter table builds add column if not exists cached boolean;

-- Main document shared by every collaborator (NULL: the client picks
-- main.tex or the first .tex file). Set by ZIP/GitHub import and in settings.
alter table projects add column if not exists root_file text;

-- ---------------------------------------------------------------------------
-- Tracked changes (suggestions). While a file is open, the collaboration
-- service holds them in the live document (Y.Map "suggestions", anchored with
-- Yjs relative positions) and writes them here together with the text, as
-- offsets into files.content (UTF-16 code units, like Y.Text and CodeMirror).
--   insert: the text in [pos_from, pos_to) was added and awaits review;
--   delete: `text` was removed at pos_from (pos_to = pos_from).
-- Accepting an insert or rejecting a delete keeps the text as it stands;
-- rejecting an insert removes it, rejecting a delete puts `text` back.
-- ---------------------------------------------------------------------------
create table if not exists suggestions (
    id uuid primary key,
    project_id uuid not null references projects(id) on delete cascade,
    file_id uuid not null references files(id) on delete cascade,
    kind text not null check (kind in ('insert', 'delete')),
    pos_from integer not null check (pos_from >= 0),
    pos_to integer not null check (pos_to >= pos_from),
    text text not null,
    author_id uuid references users(id) on delete set null,
    created_at timestamptz not null default now()
);
create index if not exists suggestions_project_idx on suggestions (project_id);
create index if not exists suggestions_file_idx on suggestions (file_id);

-- ---------------------------------------------------------------------------
-- GitHub sync. One linked repository branch per project. `base_commit` is the
-- last commit both sides agree on; github_base_files holds the git blob SHA
-- of every file at that commit, so local changes are detected without
-- storing copies (a git blob SHA can be computed from the content).
-- The access token is never stored: the browser sends it with each request.
-- ---------------------------------------------------------------------------
create table if not exists github_links (
    project_id uuid primary key references projects(id) on delete cascade,
    repo text not null,
    branch text not null,
    base_commit text,
    linked_by uuid references users(id) on delete set null,
    synced_at timestamptz,
    created_at timestamptz not null default now()
);

create table if not exists github_base_files (
    project_id uuid not null references projects(id) on delete cascade,
    path text not null,
    blob_sha text not null,
    primary key (project_id, path)
);
