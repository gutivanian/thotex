-- ThoTeX — sharing, history, comments, chat, binary files.
--
-- Additive only: existing rows keep working unchanged. Apply after 003.

-- Display names shown in chat, comments and history.
alter table users add column if not exists display_name text;

-- ---------------------------------------------------------------------------
-- Sharing: per-user membership plus an optional link-sharing token.
-- The owner stays in projects.owner_id; members never include the owner.
-- ---------------------------------------------------------------------------
alter table projects add column if not exists share_token text unique;
alter table projects add column if not exists share_role text
    check (share_role in ('viewer', 'editor'));

create table if not exists project_members (
    project_id uuid not null references projects(id) on delete cascade,
    user_id uuid not null references users(id) on delete cascade,
    role text not null check (role in ('viewer', 'editor')),
    created_at timestamptz not null default now(),
    primary key (project_id, user_id)
);
create index if not exists project_members_user_idx on project_members (user_id);

-- ---------------------------------------------------------------------------
-- Binary files (images, PDFs used by \includegraphics). When content_bytes is
-- set the row is binary and `content` is ''. Text files leave it NULL.
-- ---------------------------------------------------------------------------
alter table files add column if not exists content_bytes bytea;
alter table files add column if not exists mime text;

-- ---------------------------------------------------------------------------
-- History: a trigger snapshots every write to `files`, from the API and the
-- collaboration service alike. Consecutive writes by the same user within five
-- minutes are folded into one version (an editing session), unless that
-- version was labelled. The writer is read from the transaction-local setting
-- `thotex.user_id` (NULL when a writer does not set it).
-- ---------------------------------------------------------------------------
create table if not exists file_versions (
    id uuid primary key default gen_random_uuid(),
    project_id uuid not null references projects(id) on delete cascade,
    path text not null,
    op text not null default 'edit' check (op in ('edit', 'delete')),
    content text not null default '',
    content_bytes bytea,
    user_id uuid references users(id) on delete set null,
    label text,
    created_at timestamptz not null default now(),
    updated_at timestamptz not null default now()
);
create index if not exists file_versions_project_idx
    on file_versions (project_id, updated_at desc);
create index if not exists file_versions_path_idx
    on file_versions (project_id, path, updated_at desc);

create or replace function thotex_record_file_version() returns trigger
language plpgsql as $$
declare
    writer uuid := nullif(current_setting('thotex.user_id', true), '')::uuid;
    last_v record;
begin
    if tg_op = 'DELETE' then
        -- Cascading from a project delete: the project row is already gone,
        -- and its history goes with it.
        if not exists (select 1 from projects where id = old.project_id) then
            return old;
        end if;
        insert into file_versions (project_id, path, op, content, content_bytes, user_id)
        values (old.project_id, old.path, 'delete', old.content, old.content_bytes, writer);
        return old;
    end if;

    -- Renames and no-op saves do not create versions.
    if tg_op = 'UPDATE'
       and new.content is not distinct from old.content
       and new.content_bytes is not distinct from old.content_bytes then
        return new;
    end if;

    select id, user_id, label, op, updated_at into last_v
    from file_versions
    where project_id = new.project_id and path = new.path
    order by updated_at desc
    limit 1;

    if found
       and last_v.op = 'edit'
       and last_v.label is null
       and last_v.user_id is not distinct from writer
       and last_v.updated_at > now() - interval '5 minutes' then
        update file_versions
        set content = new.content, content_bytes = new.content_bytes, updated_at = now()
        where id = last_v.id;
    else
        insert into file_versions (project_id, path, content, content_bytes, user_id)
        values (new.project_id, new.path, new.content, new.content_bytes, writer);
    end if;
    return new;
end;
$$;

drop trigger if exists files_record_version on files;
create trigger files_record_version
    after insert or update or delete on files
    for each row execute function thotex_record_file_version();

-- ---------------------------------------------------------------------------
-- Review comments. A thread root has thread_id NULL; replies point at it.
-- Anchors are the quoted text plus its offsets when the comment was made;
-- clients re-locate the quote in the current text.
-- ---------------------------------------------------------------------------
create table if not exists comments (
    id uuid primary key default gen_random_uuid(),
    project_id uuid not null references projects(id) on delete cascade,
    thread_id uuid references comments(id) on delete cascade,
    path text not null,
    quote text not null default '',
    anchor_from integer not null default 0,
    anchor_to integer not null default 0,
    body text not null,
    user_id uuid references users(id) on delete set null,
    resolved boolean not null default false,
    created_at timestamptz not null default now(),
    updated_at timestamptz not null default now()
);
create index if not exists comments_project_idx on comments (project_id, path, created_at);

-- ---------------------------------------------------------------------------
-- Project chat.
-- ---------------------------------------------------------------------------
create table if not exists chat_messages (
    id uuid primary key default gen_random_uuid(),
    project_id uuid not null references projects(id) on delete cascade,
    user_id uuid references users(id) on delete set null,
    body text not null,
    created_at timestamptz not null default now()
);
create index if not exists chat_messages_project_idx on chat_messages (project_id, created_at);
