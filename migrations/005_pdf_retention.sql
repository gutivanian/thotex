-- ThoTeX — per-project PDF retention, set by the owner.
-- Number of most recent compiled PDFs the worker keeps; 0 = unlimited.
-- Idempotent and additive: existing projects get the default of 20.
alter table projects add column if not exists pdf_retention integer not null default 20
    check (pdf_retention >= 0);
