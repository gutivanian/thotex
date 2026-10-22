-- ThoTeX — fingerprint of the project files at the last git export, so a
-- git request whose project is unchanged skips reading every file. Idempotent.
alter table git_state add column if not exists files_fp text;
