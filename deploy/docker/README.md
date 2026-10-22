# ThoTeX in containers

Two ways to run ThoTeX, same code:

| | Bare host (dev VM) | Containers (this folder) |
|---|---|---|
| Processes | `thotex-api`, `thotex-worker`, collab on the host | `api`, `worker`, `collab`, `db` |
| Compile sandbox | bubblewrap (own mount, PID, IPC, network namespaces) + `setpriv nobody` | the `worker` container: internal network (no internet), read-only root, `cap_drop: ALL` + the few needed, `no-new-privileges`, memory / CPU / PID limits, + `setpriv nobody` |
| Per-process limits | setrlimit: memory, file size, processes | the same |
| TeX Live | TeX Live 2026 (install-tl), tools via `deploy/dev/install-tex-tools.sh` | Debian packages (TeX Live 2022) incl. the tools |
| Selected by | `THOTEX_SANDBOX=auto` (default) or `bwrap` | `THOTEX_SANDBOX=container` (set in the image) |

`THOTEX_SANDBOX`: `auto` uses bubblewrap when it works and, inside a
container without it, relies on the container; `bwrap` refuses to start
without bubblewrap; `container` skips bubblewrap; `off` is for development.
The build log names the sandbox and the limits on its first line.

## Run

```bash
cp deploy/docker/.env.example deploy/docker/.env    # set THOTEX_DB_PASSWORD
THOTEX_BUILD_SHA=$(git rev-parse --short=7 HEAD) \
  docker compose -f deploy/docker/compose.yml up -d --build
curl localhost:8080/ready                            # {"status":"ready"}
```

Open http://localhost:8080. Migrations run when the API starts.

## Data

Named volumes: `db` (Postgres), `artifacts` (PDFs and exports), `work`
(compile caches, safe to delete), `git` (repositories for git clone/push).

Back up the database and the git volume, for example:

```bash
docker compose -f deploy/docker/compose.yml exec -T db pg_dump -U thotex thotex > thotex.sql
docker run --rm -v thotex_git:/g -v "$PWD":/b debian:bookworm-slim tar czf /b/thotex-git.tgz -C /g .
```

## Notes

- The first build installs TeX Live (a few GB) and compiles Rust; later
  builds reuse the layers.
- PDFs stay on the `artifacts` volume (no CDN); the worker has no internet.
- Missing LaTeX package: add it to the `tex` stage of the Dockerfile and
  rebuild.
