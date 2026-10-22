-- ThoTeX — server settings created from the UI (the GitHub App made with
-- GitHub's manifest flow: id, slug, client id/secret, private key). Idempotent.
create table if not exists app_settings (
    key text primary key,
    value jsonb not null,
    updated_at timestamptz not null default now()
);
