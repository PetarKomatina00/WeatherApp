# Native local development

Run from the repository root, without Docker (Ubuntu/Debian):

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

## Automatic prerequisites (Ubuntu/Debian)

`start.sh` and `import-campsites.sh` first run `setup.sh --check`. Missing tools
are installed automatically before launch. The standard `${CARGO_HOME:-$HOME/.cargo}/bin`
is added to PATH, including when launching from an IDE terminal without Cargo on PATH.
Only missing system packages are passed to apt-get; package installation uses sudo
and may request your password in your terminal. Rust, its WASM target, Trunk
0.21.14 and Diesel CLI 2.2 are installed as your normal user, never with sudo.
The rustup installer is fetched over HTTPS only when Rust/Cargo is missing.
Existing toolchains and installed CLI versions are reused.

You can run installation separately, or inspect missing dependencies without writes:

```sh
./local-dev/setup.sh
./local-dev/setup.sh --check
```

The setup script is Ubuntu/Debian-specific. Other operating systems require manual
installation. It does not generate API/Auth0 credentials. If sudo or network access
is blocked, it stops with that command's error; launch again in your own terminal
with the required permissions. The launcher itself must not be run with sudo.

Equivalent manual installation on Ubuntu:

```sh
sudo apt update
sudo apt install postgresql postgresql-client redis-server libpq-dev \
  libssl-dev pkg-config build-essential python3 python3-venv
rustup target add wasm32-unknown-unknown
cargo install trunk --version 0.21.14 --locked
cargo install diesel_cli --version '~2.2' --no-default-features --features postgres --locked
```

Do not run the launcher with sudo. Only the setup step installs OS packages; the application does not modify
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
| Forecast maintenance | none | `.state/forecast-maintenance.log` |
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
rather than attach to or terminate another service. On child-process failure, Ctrl+C, SIGTERM or terminal hangup, managed process
groups are stopped, including descendants whose cargo/trunk parent already exited.
A shared grace period is followed by SIGKILL for remaining owned groups; repeated
Ctrl+C does not interrupt cleanup. Binding permission errors are reported separately
from occupied ports. On failure, inspect the indicated local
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

The real export dry-run was verified with all 127 source objects, including with
a restricted PATH lacking Cargo. The missing-package installer plan is tested
with controlled command doubles; check-only mode does not invoke sudo. Tests exercise
safe dotenv parsing, executable symlink handling and process cleanup. Full native
service startup and persistent import remain unverified: package installation is
blocked by sandbox sudo restrictions, and outside the sandbox sudo requires the
user password. Missing-prerequisite detection and the attempted installation were
checked; no successful package installation is claimed. These scripts do not alter the Docker database or deployment.

## Inspect a previously occupied application port

```sh
ss -ltnp 'sport = :8000'
```

Inspect the process name and PID in the output. If it is your old backend,
use `kill -TERM PID` (replace PID with that number), then run the ss command again.
Do not terminate an unrelated service just because it uses the same port.
The launcher never kills an arbitrary process by port number.

Port checks allow immediate restart after shutdown even while closed TCP
connections remain in TIME_WAIT. An active listener still blocks startup;
the launcher never terminates unrelated services by port number.

Campsite imports now synchronize the complete OSM snapshot. `start.sh` also
watches `tmp/serbia-campsites.json` every two seconds and transactionally applies
changes, including removals. Empty/invalid snapshots leave the committed catalog
intact. `import-campsites.sh` performs the same synchronization once and exits.
Restart an already running local session to enable the watcher.

Backend source and shared API types are watched during native development. A
change compiles the backend first, then replaces only its managed process; other
services remain running. A compilation failure keeps the previous server and
writes diagnostics to `local-dev/.state/backend.log`. Restart sessions launched
before this watcher was added once to enable automatic reload.

## Forecast snapshot maintenance

`start.sh` also starts one owned forecast maintenance worker after migrations.
It deletes forecast snapshots older than 48 hours on startup and every 15 minutes;
it does not delete campsite data. Ctrl+C stops it with other local services.
The worker writes sanitized UTC counts/errors to `.state/forecast-maintenance.log`.
Restart an existing session to activate this worker.

To preview or delete expired snapshots while **native local-dev is running**:

```sh
./local-dev/cleanup-forecasts.sh
./local-dev/cleanup-forecasts.sh --apply
```

The preview is read-only. This wrapper attaches to the private native database
using its password file; it never starts/stops PostgreSQL or uses the Docker
DATABASE_URL from backend/.env. A mismatched native port is rejected. For Docker,
run `docker compose exec forecast-maintenance ./forecast_cleanup` and add
`--apply` to delete. See [forecast retention](../docs/forecast-retention.md) for
scheduled behavior, settings and failure handling.
