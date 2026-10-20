-- ThoTeX — per-project compile settings, set by the owner.
-- engine: TeX engine for builds; compile_timeout_secs: wall-clock limit per
-- build; max_active_builds: queued/running builds allowed per project.
-- Idempotent and additive.
alter table projects add column if not exists engine text not null default 'xelatex'
    check (engine in ('xelatex', 'pdflatex', 'lualatex'));
alter table projects add column if not exists compile_timeout_secs integer not null default 120
    check (compile_timeout_secs between 10 and 600);
alter table projects add column if not exists max_active_builds integer not null default 2
    check (max_active_builds between 1 and 5);
