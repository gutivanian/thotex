# ThoTeX local stack (Docker)

Runs the whole application on one machine: PostgreSQL, the API (which also
serves the web UI), the XeLaTeX worker and the collaboration service.

```bash
docker compose -f deploy/dev/compose.yml up -d --build
# open http://localhost:3008
```

| Service  | What it does | Notes |
|----------|--------------|-------|
| `db`     | PostgreSQL 16 | Migrations in `/migrations` run automatically, **only on the first start of an empty volume**. |
| `api`    | `/api/v1`, `/collab` (WebSocket proxy) and the SPA | Published on `THOTEX_PORT` (default `3008`). |
| `worker` | XeLaTeX compiler (Debian TeX Live) | Drops to `nobody` via `setpriv`; reruns for cross-references (max 3 passes). |
| `collab` | Hocuspocus / Yjs real-time editing | Reached only through the API's `/collab` proxy. |

Configuration (all optional): `THOTEX_PORT`, `THOTEX_DB_PASSWORD` in a `.env`
next to `compose.yml` or in the environment. Never commit real secrets.

## Upgrading an existing database

Postgres runs init scripts only once. After pulling a new migration, apply it
to an existing volume by hand, for example:

```bash
docker compose -f deploy/dev/compose.yml exec -T db \
  psql -U thotex -d thotex -v ON_ERROR_STOP=1 < migrations/004_collaboration.sql
```

or start over with `docker compose -f deploy/dev/compose.yml down -v`
(**deletes all projects**).

## Windows / WSL notes

Docker here runs inside WSL2. The WSL VM needs enough memory for the Rust and
TeX Live image builds (the default 512 MB some setups use is not enough); in
`%USERPROFILE%\.wslconfig` something like `memory=6GB` works, and `swapFile=`
can move the swap file off a full system drive. The VM stops when no WSL
session is open, which stops the stack; containers restart automatically
(`restart: unless-stopped`) the next time Docker starts.

This stack is for development and self-use: the compiler sandbox is OS-user
level only (see `docs/SECURITY.md` for the production requirements).
