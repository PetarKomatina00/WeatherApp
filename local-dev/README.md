# Native local development

Run from the repository root, without Docker:

```sh
./local-dev/start.sh
```

This starts private PostgreSQL and Redis processes, applies pending migrations,
imports the original `tmp/serbia-campsites.json`, starts MCP and the Python AI API,
then starts the Rust backend and Trunk frontend. Open http://127.0.0.1:8001.
Ctrl+C or SIGTERM stops only processes started by this command. Local database
and Redis data remain on disk. Repeated startup reuses data and updates the same
OSM source identities. Possible OSM duplicate pairs remain separate.

For the map/catalog/weather UI without AI processes:

```sh
./local-dev/start.sh --no-ai
```

Chat requires the AI services; `--no-ai` does not disable the existing chat UI.
Weather requires the existing OpenWeather key. The discovery map/API itself needs
no weather or AI key. This setup runs a single backend without NGINX, HTTPS or
round robin; the distributed lab cannot demonstrate three distinct processes.

## One-time prerequisites (Ubuntu)

Rust/Cargo must already be installed. Install native dependencies yourself:

```sh
sudo apt update
sudo apt install postgresql postgresql-client redis-server libpq-dev \
  libssl-dev pkg-config build-essential python3 python3-venv
rustup target add wasm32-unknown-unknown
cargo install trunk --version 0.21.14 --locked
cargo install diesel_cli --no-default-features --features postgres --locked
```

Do not run the launcher with sudo. It does not install OS packages or modify
system-managed databases. PostgreSQL tools are located using `pg_config --bindir`;
set POSTGRES_BIN_DIR if multiple versions are installed. Python virtual environments
are created under this folder on first full startup. Requirements are installed
again only when their requirements files change. First startup needs network
access for missing Cargo crates, Trunk WASM helpers and Python dependencies.

## Configuration and credentials

Existing `backend/.env` and `python_claude/.env` supply provider/Auth0 values.
Existing shell exports override those files. Optional `local-dev/.env` overrides
both. Copy the example only if overrides are needed:

```sh
cp local-dev/.env.example local-dev/.env
chmod 600 local-dev/.env
```

Plain KEY=value, export KEY=value and quoted values are supported. Shell commands
and variable interpolation are not executed. Required backend values:
AUTH0_DOMAIN, CLIENT_ID, CLIENT_SECRET, AUDIENCE. Full AI startup also requires
ANTHROPIC_API_KEY. Use existing actual credentials, never commit them.
Auth0 must allow callback http://127.0.0.1:8000/backend/auth0/callback and the frontend
origin http://127.0.0.1:8001. The launcher reads no Docker configuration.

The launcher explicitly overrides Docker service URLs and production security
mode for its child processes; source .env files are not edited. Keep
frontend/config.json backend_url at http://127.0.0.1:8000/backend.
TRUNK_BIN and DIESEL_BIN may specify executable paths.

## Service ownership and persistence

| Service | Loopback port | Storage/log |
| --- | --- | --- |
| PostgreSQL | 55432 | `.state/postgres/`, `.state/postgres.log` |
| Redis | 56379 | `.state/appendonlydir/`, `.state/redis.log` |
| Rust backend | 8000 | `.state/backend.log` |
| Trunk frontend | 8001 | `.state/frontend.log` |
| Python AI | 8002 | `.state/ai.log` |
| MCP | 8003 | `.state/mcp.log` |

LOCAL_POSTGRES_PORT and LOCAL_REDIS_PORT may override storage-service ports.
The data directory belongs to the invoking OS user; a random database password is
stored privately in `.state/postgres-password`. The private Unix socket directory
uses local trust authentication with access restricted to its owner. TCP uses
SCRAM password authentication. `.state`, virtual environments and .env files are
Git-ignored. Local logs may contain application conversations; do not publish them.

This PostgreSQL cluster is **separate from the Docker database**. Importing the
same JSON reproduces campsite records, not Docker users/logs or their internal
UUIDs. Do not point it at Docker volumes. Never remove `.state/postgres` unless
intentionally deleting local data. Backup local data before PostgreSQL major-version
upgrades; the launcher does not upgrade or reset an existing cluster.

Occupied ports or a second concurrent local-dev command cause startup to stop
rather than attach to or terminate another service. On child-process failure,
remaining managed services are stopped. On failure, inspect the indicated local
log. Ctrl+C cleanup does not cover SIGKILL or a power loss; if PostgreSQL remains
running, stop this private cluster using the matching pg_ctl and its absolute
`.state/postgres` path before restarting. No system service is stopped automatically.

## Import independently

Stop the launcher first. Import starts only the private PostgreSQL cluster, applies
pending migrations, imports every valid source object from the original export,
and stops PostgreSQL afterward. Previously stored data is retained.

```sh
./local-dev/import-campsites.sh
./local-dev/import-campsites.sh --input /absolute/path/to/export.json
```

Missing names remain NULL. Complete OSM elements, including contact and price
fields not normalized into dedicated tables, are retained in raw_element. Source
attribution and license remain documented in docs/campsite-catalog.md.

Validation without services, migrations, database connection or writes:

```sh
./local-dev/import-campsites.sh --dry-run
```

## Verification

```sh
bash -n local-dev/start.sh local-dev/import-campsites.sh
python3 -m unittest discover -s local-dev -p 'test_*.py'
./local-dev/import-campsites.sh --dry-run
```

The real export dry-run was verified with all 127 source objects. Tests exercise
safe dotenv parsing, executable symlink handling and process cleanup. Full native
service startup and persistent import are not verified in the current environment:
PostgreSQL server binaries and redis-server are not installed. Missing-prerequisite
failure was checked. These scripts do not alter the Docker database or deployment.
