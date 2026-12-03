# Development with three backend replicas

`docker-compose.yml` is the development setup. NGINX exposes port 8000 and
uses the same round-robin upstream configuration as production. Three independent
Rocket processes (`backend-1`, `backend-2`, `backend-3`) share Redis and PostgreSQL.
Only NGINX publishes the backend port; replicas do not compete for host port 8000.
Trunk serves the frontend on port 8001.

## First start or Docker/toolchain changes

The existing local `.env` files are still required. Do not commit credentials.
All three backends need the same `ROCKET_SECRET_KEY` for private login cookies.
Do not run the production stack on the same host ports at the same time.

```sh
# Stop the previously running production configuration when switching modes.
# This preserves database volumes.
docker compose -f docker-compose-prod.yml stop

docker compose build backend-1 frontend
# First setup also builds/runs the migration service when necessary.
docker compose up -d --remove-orphans
```

All three replicas share `weatherapp-backend-dev:latest`, built once through
`backend-1`. The frontend uses a separate `weatherapp-frontend-dev:latest` image
so switching modes does not overwrite the production frontend image. Subsequent source edits do not require `docker compose build`.
Builds are still needed for Dockerfile, Rust toolchain, system-library, or watcher
version changes. New Cargo dependencies are downloaded/compiled inside the
container when the watched manifest changes.

## Editing source

Backend `src`, `Cargo.toml`, and `Rocket.toml` are bind-mounted read-only under
`/app/backend`; the shared crate is mounted at `/app/shared`. Edit on the host;
read-only container mounts still receive those edits. The backend Cargo lockfile
stays inside the image/container so initial startup matches its prebuilt cache.
[Watchexec](https://github.com/watchexec/watchexec) 2.8.0 (official static release,
pinned SHA-256 checksums for amd64/arm64 archives) polls the source,
manifests, and Rocket configuration every second, stops the prior process, and
runs `cargo run` again. This is automatic recompilation/restart, not an in-memory
code replacement. Compilation errors leave that backend unavailable until fixed;
all replicas can briefly restart together after a shared edit.

Each replica has its own persistent `target` volume to avoid Cargo artifact-lock
contention. Cargo registry/Git downloads are cached in shared development volumes.
Named volumes also isolate frontend `target` and `dist` from host build output.
The initial image build and first volume initialization can take several minutes
and use additional disk space. Container restarts retain the caches.

The frontend and shared source are bind-mounted too. Trunk watches both folders
with polling enabled, recompiles WASM, and reloads the browser. Rust compilation
still takes time; only CSS/asset changes are typically immediate. Source changes
are visible without copying files manually or recreating containers.

`.env` changes require recreating the relevant services because Compose loads
`env_file` when containers are created. Migration files are bind-mounted into the migration service but are not executed
by the watcher; run `docker compose run --rm migrate` explicitly after schema
changes. NGINX configuration
changes require a proxy reload/restart. Runtime `.env` files are excluded from
Docker build layers and supplied only at runtime.

```sh
docker compose logs -f backend-1 backend-2 backend-3 frontend
# Apply updated environment variables:
docker compose up -d --force-recreate backend-1 backend-2 backend-3
# Stop without deleting database/build caches:
docker compose down
```

Avoid `down --volumes` on the regular stack unless deliberately deleting its
PostgreSQL data and development caches.

## Verification

```sh
docker compose config --quiet
python3 scripts/check_round_robin.py
python3 scripts/check_development_reload.py
```

The last check uses a separate Docker project, the actual development backend
mounts, dummy credentials, isolated Redis/PostgreSQL, and a counted mock provider.
It requires the development image already built. It verifies three Rocket
identities through NGINX, then touches `backend/src/main.rs` mtime and waits for
all three backend process IDs to change while container IDs remain unchanged.
The source contents are untouched and the original mtime is restored. Test
containers/networks/volumes are removed; normal application services are untouched.
It does not verify live Auth0, OpenWeather, frontend browser auto-reload, or
application migrations.

Verified on November 27, 2026: both Compose configurations validated; the amd64
development image built successfully; the isolated reload check passed for all
three replicas without rebuilding images or recreating containers. Frontend WASM
checking, a release asset build, and Chromium fixture tests passed for algorithm
selection, the unimplemented guard, and event-driven leader highlighting/reset.
Browser tests use mocked Lab responses; live Auth0/OpenWeather and frontend
automatic browser reload were not exercised by these checks.
