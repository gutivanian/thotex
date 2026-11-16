-- ThoTeX — Claude panel in the editor: each user's own Anthropic API key
-- (AES-256-GCM, see crates/api/src/secret.rs) and one conversation per user
-- per project (the Messages API history, replayed as is). Idempotent.
create table if not exists user_ai_keys (
    user_id uuid primary key references users(id) on delete cascade,
    key_enc bytea not null,
    key_hint text not null,
    updated_at timestamptz not null default now()
);

create table if not exists agent_chats (
    project_id uuid not null references projects(id) on delete cascade,
    user_id uuid not null references users(id) on delete cascade,
    model text not null,
    messages text not null default '[]',
    updated_at timestamptz not null default now(),
    primary key (project_id, user_id)
);
