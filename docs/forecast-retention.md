# Forecast snapshot retention

`forecast_cleanup` deletes only `public.campsite_forecast_snapshots` rows whose
`fetched_at` is strictly older than 48 hours, using the database transaction clock.
It does not delete campsites, contacts, prices, users or current forecasts. A
15-minute freshness limit and a 60-minute fallback limit do not delete records;
retention is a separate storage policy. Native PostgreSQL reuses deleted space;
deletion does not guarantee that disk files immediately shrink.

## Scheduled execution

Both Compose environments run one `forecast-maintenance` container, after healthy
PostgreSQL and successful migrations. It runs once on startup and then waits
900 seconds after each completed attempt. This is a small scheduled worker, not
an HTTP backend replica or an installed system cron. It exposes no ports.
`init: true` forwards shutdown signals and `restart: unless-stopped` restarts an
unexpectedly exited container while Docker is running. Docker itself must be
running; a stopped deployment does not perform maintenance. The first pass after
restart catches up on old records. Rebuild the image to install the new binary:

```sh
docker compose up -d --build forecast-maintenance
docker compose logs --tail 20 forecast-maintenance
```

For production use the usual runtime environment file and
`-f docker-compose-prod.yml` with the corresponding commands.

Native `local-dev/start.sh` starts the same worker after migrations, records logs
in `local-dev/.state/forecast-maintenance.log`, and stops its process group on
Ctrl+C/SIGTERM together with other owned services. Restart an existing local
session to activate the worker. No system cron or host service is installed.

## Manual execution

Preview is the default and performs no deletion. For the **running native private
database**, independently of a running local-dev session:

```sh
./local-dev/cleanup-forecasts.sh
./local-dev/cleanup-forecasts.sh --apply
```

The wrapper reads the native cluster's private password file, checks that cluster
is running, and connects to its configured native port. It neither starts nor
stops the cluster and does not reuse a Docker DATABASE_URL from backend/.env.

For the **Docker database**, using the existing maintenance container:

```sh
docker compose exec forecast-maintenance ./forecast_cleanup
docker compose exec forecast-maintenance ./forecast_cleanup --apply
```

For an explicitly selected test/database environment, export its DATABASE_URL in
your shell without committing it or putting credentials in a shared command log:

```sh
cargo run --locked -p backend --bin forecast_cleanup --
cargo run --locked -p backend --bin forecast_cleanup -- --apply
cargo run --locked -p backend --bin forecast_cleanup -- --apply --watch
```

`--retention-hours N` accepts 2..87600 hours, preserving the one-hour fallback.
`--interval-seconds N` accepts 1..86400 seconds (default 900); short intervals are
for isolated integration tests. Production/native managed startup uses defaults.
`--watch` requires `--apply` to avoid accidentally scheduling a preview loop.

## Concurrency and failure behavior

Each pass opens a bounded connection (3-second connect timeout), then takes a
nonblocking transaction advisory lock shared by manual and scheduled executions.
If another pass owns the lock, it logs a skip. Commit, rollback or process exit
releases the lock automatically. Count/delete share one transaction clock cutoff.
Statement timeout is 5 seconds and lock timeout is 1 second, set locally in each
transaction. Existing URI parameters retain libpq percent encoding, including
literal plus signs; only connect_timeout is overridden. Timed-out deletion
rolls back completely; a large backlog may need a separately reviewed batched
cleanup rather than increasing production timeouts blindly. A global fetched_at
index supports this retention query.

One-shot failures return nonzero. Watch mode logs a sanitized error and retries
after the interval; it does not restart continuously on temporary database
failure. Logs include UTC time and deletion/preview counts, never connection
URLs, credentials or raw database errors. Shutdown during bounded database work
can wait for that work to finish; SQL changes remain transactional.

Run destructive integration checks only against a disposable database. Verify
old/current/boundary snapshots, surviving campsites, preview immutability,
advisory-lock exclusion, repeated worker passes and clean process termination.

The self-contained integration check creates a labelled disposable PostgreSQL,
applies migrations and removes it afterward:

```sh
cargo build --locked -p backend --bin forecast_cleanup
python3 scripts/check_forecast_retention.py
```

It also verifies the real native launcher's process-group shutdown without
starting/stopping the application's native database. Test logs and temporary
credentials never replace the project's runtime configuration.
