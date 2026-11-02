-- ThoTeX — the branch the project's files are the working copy of (switch
-- branch in Version control → Git). Idempotent.
alter table git_state add column if not exists branch text not null default 'main';
