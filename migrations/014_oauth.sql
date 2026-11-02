-- ThoTeX — OAuth 2.1 for the MCP endpoint (remote MCP clients such as
-- Claude.ai connectors): registered clients (dynamic registration), one-time
-- authorization codes (PKCE) and access / refresh tokens. Codes and tokens
-- are stored as SHA-256 hashes only. Idempotent.
create table if not exists oauth_clients (
    client_id text primary key,
    client_name text,
    redirect_uris text[] not null,
    created_at timestamptz not null default now()
);

create table if not exists oauth_codes (
    code_hash text primary key,
    client_id text not null references oauth_clients(client_id) on delete cascade,
    user_id uuid not null references users(id) on delete cascade,
    redirect_uri text not null,
    code_challenge text not null,
    scope text,
    expires_at timestamptz not null
);

create table if not exists oauth_tokens (
    token_hash text primary key,
    kind text not null check (kind in ('access', 'refresh')),
    client_id text not null references oauth_clients(client_id) on delete cascade,
    user_id uuid not null references users(id) on delete cascade,
    scope text,
    expires_at timestamptz not null,
    created_at timestamptz not null default now()
);

create index if not exists oauth_tokens_user_idx on oauth_tokens (user_id, client_id);
