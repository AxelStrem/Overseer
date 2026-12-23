# Overseer's server and its page, in one image, serving the documents on /data.
#
#     docker build -t overseer .
#     docker run -p 4747:4747 -v overseer-documents:/data -e OVERSEER_TOKEN=<a long secret> overseer
#
# It listens on every interface, since a container is reached from outside it, and so it refuses
# to start until it is told who may read the documents: OVERSEER_TOKEN for a token, or
# OVERSEER_OPEN=1 for a home network where anyone who can reach the port may. DEPLOYING.md has
# every setting.

# --- the server ---------------------------------------------------------------------------
# The dependencies are compiled in a layer of their own, which the build cache keeps from one
# release to the next: they are most of the compiling, and they rarely change. cargo-chef's
# recipe is the manifest and lock file with the crate's own version hidden, since every release
# raises it, and copying Cargo.toml itself would lose the cached layer on each one. A changed
# dependency, or a new Rust image, compiles them again.
FROM lukemathwalker/cargo-chef:0.1.79-rust-1.100.1-slim-trixie AS chef
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config libssl-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src/src-tauri

FROM chef AS planner
COPY src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/build.rs ./
COPY src-tauri/src ./src
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS server
COPY --from=planner /src/src-tauri/recipe.json recipe.json
# The `server` feature without `desktop` leaves Tauri out entirely - no webview, no GTK - which
# is what makes this build possible on a slim image and the result small. The dependencies are
# cooked with the same feature and binary as the build below, or it would compile them again.
RUN cargo chef cook --release --features server --bin overseer-server --recipe-path recipe.json
COPY src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/build.rs ./
COPY src-tauri/src ./src
# The guides `/mcp` hands to agents are built into the server, so it always serves its own.
COPY AGENTS.md API.md overseer_syntax_specification.md /src/
COPY .claude/skills/overseer-documents/reference.md /src/.claude/skills/overseer-documents/
RUN cargo build --release --features server --bin overseer-server

# --- the page -----------------------------------------------------------------------------
FROM node:24-slim AS frontend
WORKDIR /src
COPY package.json package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY index.html vite.config.js ./
COPY src ./src
# The commit the page says it was built from, under the drawer's status line: `.git` stays out of
# the build, so it is handed in (`--build-arg OVERSEER_COMMIT=...`). Without it the page shows its
# version alone.
ARG OVERSEER_COMMIT=""
ENV OVERSEER_COMMIT=$OVERSEER_COMMIT
RUN npm run build

# --- what runs ----------------------------------------------------------------------------
# The same Debian as the server was built on: a binary needs a glibc as new as its own.
FROM debian:trixie-slim
# gosu for the privilege drop in the entrypoint; ca-certificates and tzdata so that a document
# reading the date reads the one TZ names, rather than UTC. tzdata-legacy has the older names,
# such as US/Eastern, which Debian keeps apart.
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates gosu tzdata tzdata-legacy \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=server /src/src-tauri/target/release/overseer-server /usr/local/bin/overseer-server
COPY --from=frontend /src/dist /app/frontend
# The templates that ship with Overseer, which a document can inherit from wherever it is. The
# server finds them by this variable, since nothing about where its binary is says where they are.
COPY library /app/library
# The games the gallery makes copies of, read from the library as `library:examples/games/...`.
COPY examples/games /app/library/examples/games
COPY docker/entrypoint.sh /usr/local/bin/entrypoint.sh
# Stripped of carriage returns: a checkout on Windows can give the script CRLF endings, and a
# shebang ending in "\r" fails as a missing interpreter that looks like a broken image.
RUN sed -i 's/\r$//' /usr/local/bin/entrypoint.sh && chmod +x /usr/local/bin/entrypoint.sh

ENV OVERSEER_LIBRARY=/app/library \
    OVERSEER_FRONTEND=/app/frontend \
    OVERSEER_ROOT=/data \
    OVERSEER_BIND=0.0.0.0 \
    MALLOC_ARENA_MAX=2
# No OVERSEER_PORT: it would win over the PORT a host hands the container. Without either, the
# server listens on 4747.

# No VOLUME instruction: some hosts (Railway) reject it, since a volume there is attached to the
# service rather than asked for by the image. Mount one at /data - without it the documents live
# in the container and are lost on the next deploy.
RUN useradd --create-home --uid 10001 overseer && mkdir -p /data && chown overseer /data
ENV RUN_AS=overseer
EXPOSE 4747

ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
