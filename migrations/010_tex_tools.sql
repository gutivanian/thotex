-- ThoTeX — TeX tool jobs: change-marked PDFs (latexdiff), exports (HTML,
-- ODT, arXiv package) and snippet previews run through the build queue.
-- Idempotent and additive.

-- What a build produces. 'pdf' is an ordinary compile; the others are listed
-- apart from the compile history.
alter table builds add column if not exists kind text not null default 'pdf';
alter table builds add column if not exists options jsonb not null default '{}'::jsonb;
do $$
begin
    alter table builds add constraint builds_kind_check
        check (kind in ('pdf', 'diff', 'html', 'odt', 'arxiv', 'preview'));
exception when duplicate_object then null;
end $$;
create index if not exists builds_project_kind_idx on builds (project_id, kind, created_at desc);

-- The older side of a latexdiff build: the project files as they were at a
-- point in history or on a branch, captured when the build is requested.
-- Removed with the build (and by the worker once the build has run).
create table if not exists build_old_files (
    build_id uuid not null references builds(id) on delete cascade,
    path text not null,
    content bytea not null,
    primary key (build_id, path)
);
