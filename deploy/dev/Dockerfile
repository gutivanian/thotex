# ThoTeX local development images (one Dockerfile, one target per service).
# Build context: the repository root. See deploy/dev/README.md.

# ---- Rust: API + worker ----
FROM rust:1-bookworm AS rust-build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release -p thotex-api -p thotex-worker \
 && cp target/release/thotex-api target/release/thotex-worker /usr/local/bin/

# ---- SvelteKit SPA (served by the API) ----
FROM node:22-bookworm-slim AS web-build
WORKDIR /web
COPY apps/web/package.json apps/web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY apps/web ./
RUN npm run build

# ---- API: serves /api/v1, /collab (proxied) and the SPA ----
FROM debian:bookworm-slim AS api
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/*
COPY --from=rust-build /usr/local/bin/thotex-api /usr/local/bin/thotex-api
COPY --from=web-build /web/build /app/web
ENV THOTEX_WEB_DIR=/app/web
CMD ["thotex-api"]

# ---- Worker: XeLaTeX compiler (drops to `nobody` via setpriv) ----
FROM debian:bookworm-slim AS worker
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      ca-certificates fontconfig \
      texlive-xetex texlive-latex-recommended texlive-latex-extra \
      texlive-fonts-recommended texlive-fonts-extra-links texlive-science \
      texlive-bibtex-extra texlive-lang-european lmodern fonts-lmodern \
 && rm -rf /var/lib/apt/lists/*
COPY --from=rust-build /usr/local/bin/thotex-worker /usr/local/bin/thotex-worker
ENV THOTEX_XELATEX=/usr/bin/xelatex
CMD ["thotex-worker"]

# ---- Collaboration service (Hocuspocus) ----
FROM node:22-bookworm-slim AS collab
WORKDIR /app
COPY services/collab/package.json services/collab/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY services/collab ./
ENV COLLAB_HOST=0.0.0.0 COLLAB_PORT=1234
CMD ["npx", "tsx", "src/index.ts"]
