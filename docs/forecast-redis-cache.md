# Redis cache of campsite forecasts

The authenticated campsite forecast endpoint checks the catalogue location in
PostgreSQL first, then looks for a normalized forecast snapshot in Redis. This
avoids snapshot SELECTs on a cache hit, not every database access. Searching the
campsite catalogue remains a PostgreSQL operation.

Keys use `camping:forecast:snapshot:v1:<camp-uuid>:<coordinate-sha256>` and contain
the camp identity, original fetch timestamp and complete normalized slots. They
contain no user, stay dates, search radius or provider credentials. Date coverage
and configured application warnings are computed separately for each response.

Redis uses an absolute expiry of `fetched_at + 15 minutes`. Reading a PostgreSQL
snapshot fetched ten minutes ago therefore gives it only five more minutes in
Redis. Reads do not extend expiry. A Lua compare-and-publish script prevents a
slow older publisher replacing a newer snapshot. Cache reads/writes have a
one-second timeout and are best effort; invalid/oversized entries are misses.
The timestamp, identity, original location, freshness and slot values are checked
again before serving a cache value.

On a Redis miss, a fresh PostgreSQL snapshot fills Redis. Provider responses
must be persisted successfully to PostgreSQL before Redis publication. Existing
distributed leases and account budgets remain separate keys and retain fail-closed
behaviour on a cold provider request. Waiting replicas poll Redis and check
PostgreSQL at most once per second while waiting. After acquiring the lease,
they always recheck durable storage on a cache miss before reserving provider
quota, allowing recovery without duplicate calls if cache publication fails.
A fresh PostgreSQL response remains usable when Redis is unavailable.

New durable snapshots include the original requested coordinates. Legacy rows
without that metadata are not safe to use after a campsite relocation: they are
refreshed once and cannot supply a stale fallback. New snapshots are used only
when their coordinates match the current catalogue record. A 15–60-minute old
verified durable snapshot can still be returned as an explicitly stale fallback;
it is never cached as fresh. Older snapshots are not served.

## Verification

`cargo test -p backend camping_forecast` checks normalisation, coverage, warnings,
authentication, fallback and location validation (mock HTTP tests use loopback).

`cargo test -p backend forecast -- --include-ignored` additionally needs isolated
`TEST_FORECAST_DATABASE_URL` and `TEST_FORECAST_REDIS_URL`. Redis tests cover
original five-minute remaining TTL, camp/location isolation, corrupt/oversized
values and monotonic publication. The authenticated HTTP test persists a provider
response, temporarily removes its durable snapshot and proves a Redis-only warm
response still works, before verifying the original durable stale fallback.
