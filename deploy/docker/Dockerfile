# ThoTeX container images: one Dockerfile, one target per service.
# Build context: the repository root (see deploy/docker/README.md).
#
#   api     — REST API, SPA, git over HTTPS, code check (chktex)
#   worker  — compiler; the container is its sandbox (see compose.yml)
#   collab  — real-time editing (Hocuspocus / Yjs)

# ---- Rust: API + worker ----
FROM rust:1-bookworm AS rust-build
# Commit shown by /health (the build context has no .git).
ARG THOTEX_BUILD_SHA=unknown
ENV THOTEX_BUILD_SHA=$THOTEX_BUILD_SHA
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p thotex-api -p thotex-worker \
 && cp target/release/thotex-api target/release/thotex-worker /usr/local/bin/

# ---- SvelteKit SPA (served by the API) ----
FROM node:22-bookworm-slim AS web-build
WORKDIR /web
COPY apps/web/package.json apps/web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY apps/web ./
RUN npm run build

# ---- TeX Live and the TeX tools (shared by api and worker) ----
FROM debian:bookworm-slim AS tex
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      ca-certificates curl fontconfig git perl zip \
      texlive-xetex texlive-luatex texlive-latex-recommended texlive-latex-extra \
      texlive-pictures texlive-science texlive-fonts-recommended texlive-fonts-extra-links \
      texlive-bibtex-extra texlive-lang-european texlive-plain-generic texlive-extra-utils \
      biber chktex latexdiff dvisvgm tex4ht lmodern fonts-lmodern fonts-hosny-amiri tex-gyre fonts-texgyre \
 && rm -rf /var/lib/apt/lists/*

# ---- API: /api/v1, /collab (proxied), git, the SPA ----
FROM tex AS api
RUN groupadd --system --gid 10001 thotex \
 && useradd --system --uid 10001 --gid 10001 --home-dir /data thotex \
 && mkdir -p /data/git /data/artifacts \
 && chown thotex:thotex /data/git
COPY --from=rust-build /usr/local/bin/thotex-api /usr/local/bin/thotex-api
COPY --from=web-build /web/build /app/web
COPY migrations /app/migrations
ENV THOTEX_BIND=0.0.0.0:3000 \
    THOTEX_WEB_DIR=/app/web \
    THOTEX_MIGRATIONS_DIR=/app/migrations \
    THOTEX_TEXBIN=/usr/bin \
    THOTEX_GIT_ROOT=/data/git \
    THOTEX_ARTIFACTS_DIR=/data/artifacts
USER thotex
EXPOSE 3000
HEALTHCHECK --interval=15s --timeout=5s --retries=5 CMD curl -fsS http://127.0.0.1:3000/ready || exit 1
CMD ["thotex-api"]

# ---- Worker: compiles as `nobody` (setpriv), limited by setrlimit ----
# Runs as root inside the container only to hand job directories to the
# compiler user; compose.yml drops every other capability.
FROM tex AS worker
RUN mkdir -p /data/work /data/artifacts && chmod 755 /data /data/work /data/artifacts
COPY --from=rust-build /usr/local/bin/thotex-worker /usr/local/bin/thotex-worker
ENV THOTEX_XELATEX=/usr/bin/xelatex \
    THOTEX_WORK_ROOT=/data/work \
    THOTEX_ARTIFACTS_DIR=/data/artifacts \
    THOTEX_SANDBOX=container \
    THOTEX_ARTIFACTS_GID=10001
CMD ["thotex-worker"]

# ---- Collaboration service (Hocuspocus) ----
FROM node:22-bookworm-slim AS collab
WORKDIR /app
COPY services/collab/package.json services/collab/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY services/collab ./
ENV COLLAB_HOST=0.0.0.0 COLLAB_PORT=1234
USER node
CMD ["npx", "tsx", "src/index.ts"]
