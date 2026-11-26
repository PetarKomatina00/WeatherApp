# Distributed weather requests

The weather route uses shared Redis to coordinate independent backend processes.
NGINX still chooses a backend using round robin; Redis independently chooses the
leader for each normalized city (trimmed and ASCII lowercase).

## Request flow

1. Read the shared weather cache and short-lived failure result.
2. On a miss, acquire `flight:weather:<city>` with atomic `SET NX PX` and a unique
   ownership token. The lease lasts 15 seconds.
3. The winner rechecks the cache, then calls OpenWeather with an 8-second limit.
4. Other requests poll Redis every 25 milliseconds plus 0–10 milliseconds of
   jitter. They never call the provider while another owner holds the lease.
5. A Lua script checks ownership, publishes the result, clears the opposite
   result, and removes the lease atomically. Success is cached for 600 seconds;
   failures are shared for 1 second to prevent immediate retry stampedes.
6. Followers return the published result. Different cities proceed independently.

All replicas must use the same Redis URL/database and provider configuration.
Redis connections are returned to the pool before waiting or calling HTTP.
The legacy local Notify module remains in the repository but is no longer used
by this route. Using one coordination mechanism simplifies correctness at the
cost of additional Redis polling traffic.

## Failure behavior and limits

Redis operations have a 1-second deadline; the entire weather operation has a
20-second deadline. Redis failures return an error without falling back to an
uncoordinated upstream call. A cancelled or crashed leader leaves a lease that
expires automatically. Followers may elect a replacement after expiration.
An old owner cannot delete a newer owner's lock or publish stale weather.

A lease is not an unconditional exactly-once guarantee. A process paused beyond
its lease, a network partition, or Redis failover can permit overlapping external
calls. The normal provider timeout is shorter than the lease; ownership checks
protect publication after ownership loss. There is no automatic lease renewal.
This implementation targets the project's single Redis server, not Redis Cluster
(the Lua script accesses multiple keys without Cluster hash tags).

The route returns JSON: 400 for an empty city, 504 for a coordination/provider
deadline, and 503 for other failures. Provider URLs, credentials, and bodies are
not included in errors. The HTTP adapter rejects non-200 responses and malformed
or oversized JSON instead of inventing weather data.

`WEATHER_API_KEY` is required for real requests. `WEATHER_API_URL` optionally
overrides the default `https://api.openweathermap.org/data/2.5/weather`; configure
it only as a trusted operator. Query parameters are added by the HTTP client.

## Reproduce the tests

Run from the repository root. Start Redis if it is not already running:

```sh
docker compose -f docker-compose-prod.yml up -d redis
```

Use a disposable test Redis database/service when possible. Each test uses unique
keys and removes only its own keys; no test runs FLUSHDB. The examples assume the
Compose Redis port is published on localhost:6379.

```sh
TEST_REDIS_URL=redis://127.0.0.1:6379/ cargo test --locked -p backend tests::redis_lease_test -- --include-ignored
TEST_REDIS_URL=redis://127.0.0.1:6379/ cargo test --locked -p backend tests::distributed_weather_test -- --include-ignored
```

Redis tests are marked ignored because they require an external service. Include
ignored tests explicitly. The subprocess worker test is a helper and exits when
invoked without worker environment variables.

For the strongest focused reproduction:

```sh
TEST_REDIS_URL=redis://127.0.0.1:6379/ cargo test --locked -p backend tests::distributed_weather_test::three_os_processes_share_one_http_provider_call -- --ignored --exact
```

This starts three independent test processes with independent pools, synchronizes
their start against a cold cache, and sends real HTTP to a counted local mock.
It asserts three successful results and exactly one HTTP provider call. It uses
no OpenWeather credentials or quota. Another test sends 30 concurrent requests
through three independent pools. Additional cases cover waiting, normalization,
different cities, errors, timeouts, cancellation, corrupt cache, Redis failure,
and stale owners. Lease tests verify acquisition, expiry, release, and validation.

## Full NGINX integration test

Run the complete isolated test from the repository root:

```sh
python3 scripts/check_distributed_weather.py
```

This builds the actual production backend target into the separate
`weatherapp-single-flight-test:local` image. It creates a uniquely named Compose
project using `tests/integration/single_flight/compose.yml`: NGINX with the
production upstream configuration, three Rocket backends, one shared Redis, one
PostgreSQL, and a delayed counted HTTP provider. It requires Docker Compose v2,
Python 3, and registry access on the initial build/pull. No Python packages are
required. A clean Rust release build can take several minutes.

The test uses dummy runtime credentials and an internal Docker network for
backends, storage, and provider. Only NGINX also joins an ingress bridge to
publish a random loopback-only port. It does not load the application's `.env` files,
contact Auth0/OpenWeather, modify the normal Compose stack, or use its Redis or
database. PostgreSQL starts empty: the anonymous weather route does not query
application tables, so migrations are unnecessary for this scenario. This is
not verification of authenticated routes or database migrations.
The mounted test Rocket configuration includes a public test-only cookie key
because the release profile requires one. Never reuse this key in production.

Acceptance criteria:

- All three backends become reachable through NGINX.
- A burst of 30 simultaneous requests for a fresh city returns HTTP 200, with
  distribution 10/10/10 according to `X-Backend-Instance`.
- Every response matches the complete controlled provider payload.
- The provider receives exactly one request, despite overlapping requests.
- A second burst of 30 requests returns the same cached weather and leaves the
  provider call count at one.

The provider waits 1.5 seconds to make contention observable. Its counter is read
directly inside its container, independently of the backend implementation.
The runner removes its own containers, networks, and volumes in `finally`, even
after an assertion fails. Built/pulled images remain cached. If the runner is
forcibly killed, find its `weather-flight-test-*` project with `docker compose ls`
and remove only that project's resources using the same Compose file.

For a repeat run against an unchanged, already built test image:

```sh
python3 scripts/check_distributed_weather.py --skip-build
```

Omit `--skip-build` after code changes. This test covers the successful
single-flight/cache path; leader termination is covered at the lower integration
level, not yet through Docker. The test does not benchmark throughput or latency.

Verified locally on November 26, 2026: the production release target built
successfully, and a fresh isolated run exited with status 0. Cold cache: 30 HTTP
200 responses, backend distribution 10/10/10, one provider call. Warm cache:
30 HTTP 200 responses, still one provider call. Test resources were removed.
No live OpenWeather request or authenticated browser flow was tested.

## Normal local deployment

To deploy the source change into the regular Compose setup:

```sh
docker compose -f docker-compose-prod.yml build backend-1
docker compose -f docker-compose-prod.yml up -d --no-deps --no-build backend-1 backend-2 backend-3
```

All three services share the same built image. Manual requests through NGINX use
the real provider unless a mock URL is explicitly configured on every replica.
Do not use historical benchmark timings as measurements of this implementation.

## Planned follow-up (requires separate approval)

The next proposed feature is a visualization page available only to registered
users: show three servers, choose a load-balancing algorithm (initially round
robin), and visualize requests moving to a selected backend. Decide explicitly
whether events represent real requests or a labeled simulation before designing
its API. Benchmarks follow that feature; neither is part of this integration test.
