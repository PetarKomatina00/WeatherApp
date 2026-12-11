FROM rust:1.91-slim-bookworm AS base

RUN apt-get update && apt-get install -y libpq-dev libssl-dev pkg-config build-essential

WORKDIR /app

FROM base AS development

# Install the official static release without changing the application toolchain.
ARG TARGETARCH
RUN apt-get update && apt-get install -y --no-install-recommends curl xz-utils ca-certificates \
    && rm -rf /var/lib/apt/lists/*
RUN set -eu; \
    case "$TARGETARCH" in \
      amd64) watcher_arch=x86_64; watcher_sha=35ea667cbe4bc96c23ba2a1f46c94c46bc385b67165e3bf621c0e7e4959aa99b ;; \
      arm64) watcher_arch=aarch64; watcher_sha=3961878b21e3c1729279322f4007dd5bbf0032110fbcb5e7b983946a9ceb3bf6 ;; \
      *) echo "Unsupported development architecture: $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    watcher_release="watchexec-2.8.0-$watcher_arch-unknown-linux-musl"; \
    curl --fail --location --retry 3 "https://github.com/watchexec/watchexec/releases/download/v2.8.0/$watcher_release.tar.xz" -o /tmp/watchexec.tar.xz; \
    echo "$watcher_sha  /tmp/watchexec.tar.xz" | sha256sum --check -; \
    tar -xJf /tmp/watchexec.tar.xz -C /tmp; \
    install -m 0755 "/tmp/$watcher_release/watchexec" /usr/local/bin/watchexec; \
    rm -rf /tmp/watchexec.tar.xz "/tmp/$watcher_release"

COPY backend/ ./backend
COPY shared/ ./shared
COPY config/Rocket.production.toml ./backend/Rocket.toml

WORKDIR /app/backend

RUN cargo build 

# Polling also detects edits on bind mounts where native notifications are absent.
CMD ["watchexec", "--poll", "1s", "--restart", "--stop-signal", "SIGTERM", "--stop-timeout", "5s", "--watch", "/app/backend/src", "--watch", "/app/backend/Cargo.toml", "--watch", "/app/backend/Rocket.toml", "--watch", "/app/shared/src", "--watch", "/app/shared/Cargo.toml", "--shell", "none", "--", "cargo", "run"]

FROM base AS migrate

RUN cargo install diesel_cli --no-default-features --features postgres

COPY backend/ ./backend

WORKDIR /app/backend

CMD ["diesel", "migration", "run"]

FROM base AS builder

COPY backend/ ./backend
COPY shared/ ./shared

WORKDIR /app/backend

RUN cargo build --release

FROM debian:bookworm-slim AS production

RUN apt-get update && \
    apt-get install -y --no-install-recommends \
        libssl3 \
        libpq5 \
        ca-certificates && \
    rm -rf /var/lib/apt/lists/*

WORKDIR /app

COPY --from=builder /app/backend/target/release/backend /app/backend
COPY --from=builder /app/backend/target/release/import_campsites /app/import_campsites
COPY --from=builder /app/backend/target/release/forecast_cleanup /app/forecast_cleanup
COPY config/Rocket.production.toml /app/Rocket.toml

EXPOSE 8000

CMD ["./backend"] 
