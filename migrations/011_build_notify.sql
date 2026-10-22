-- ThoTeX — wake the worker as soon as a build is queued (LISTEN thotex_builds)
-- instead of waiting for its next poll. Idempotent.
create or replace function thotex_notify_build() returns trigger
language plpgsql as $$
begin
    perform pg_notify('thotex_builds', new.id::text);
    return new;
end;
$$;

drop trigger if exists builds_notify on builds;
create trigger builds_notify
    after insert on builds
    for each row execute function thotex_notify_build();
