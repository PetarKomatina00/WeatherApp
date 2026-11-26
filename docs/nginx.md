# NGINX round robin across three backend instances

## Goal and request flow

NGINX distributes HTTP requests across three equally weighted backend instances.
This stage demonstrates round robin and identifies the process behind each
response. Distributed single-flight, algorithm comparisons, TLS, and host-level
high availability remain later steps.

```text
Browser -> localhost:8001 -> frontend NGINX:80 (static files)
Browser -> localhost:8000 -> proxy NGINX:80 -> backend-1:8000
                                        -> backend-2:8000
                                        -> backend-3:8000
All backends -> shared PostgreSQL and Redis
```

The frontend image already uses NGINX to serve its compiled files. The separate
`nginx` Compose service proxies API requests. These are two distinct roles.
`frontend/config.json` continues to point to `http://127.0.0.1:8000/backend`;
the external API URL and existing OAuth callback address stay the same.

## 1. Review the Compose wiring

In `docker-compose-prod.yml`, only the proxy publishes host port 8000. The
three backends listen on their own container port 8000 and remain accessible on
the Compose network as `backend-1`, `backend-2`, and `backend-3`. Removing
`ports` does not disable internal network access; `expose` is not required.

The production frontend listens on container port 80, so its mapping is
`8001:80`. Development still uses Trunk on container port 8001.

The `x-backend` YAML extension and anchors keep the image, build, environment
file, and startup dependencies identical. All three services use
`weatherapp-backend:latest`; building `backend-1` builds the image used by all.
The only service-specific setting is `INSTANCE_ID`. Source bind mounts are not
needed by the compiled production binary.

All replicas share the same `backend/.env`, including `ROCKET_SECRET_KEY`. Never
generate a different cookie encryption key for each replica. Explicit database
and Redis URLs use Docker service names instead of host loopback. Each Rocket
database pool is limited to 8 connections (24 pooled connections across three
replicas). The existing audit logger opens additional connections separately, so
24 is not an overall application connection limit.

A single migration service runs before all three backends. The backends also
wait for Redis to start. The proxy waits for all backend containers to start,
but `service_started` does not prove readiness. Requests can fail until startup
finishes; dependency readiness is not a background health check.

## 2. Read the upstream configuration

`nginx/backend.conf` is mounted read-only into `/etc/nginx/conf.d/default.conf`.
The official image includes this file inside its `http` block, so the file does
not need its own `events` or `http` blocks.

`weather_backend` contains the three backend service names. Equal default
weights and the absence of an alternate policy select round robin. There is no
`round_robin` directive to add. Each request takes a turn; this is not sticky
session routing. Concurrent responses can finish out of order. `zone` shares
upstream state between workers. `resolve` uses Docker DNS at `127.0.0.11` to
refresh addresses after container recreation.
The selected NGINX 1.28 image supports open-source upstream DNS resolution.

`keepalive 16` caches up to 16 idle upstream connections per worker. It does not
limit the number of simultaneous requests to 16.

## 3. Read the forwarding rules

`proxy_pass` has no URI suffix, preserving `/backend/...` and query parameters.
Methods, bodies, cookies, and backend statuses pass through the proxy. The Host
header retains the public port, and forwarding headers are set by this single
edge proxy instead of accepting client-supplied forwarding chains.

The connection timeout is two seconds. Read and send timeouts are 60-second
inactivity intervals between operations, not a 60-second total request deadline.
Automatic upstream retries remain disabled for a predictable baseline. Proxy
response caching is not enabled; the application's Redis cache remains independent.

Access logs record method, path, status, upstream address, and timing. They omit
query strings, request bodies, cookies, and authorization headers. The proxy's
error log is restricted to critical messages because ordinary upstream errors
can include complete OAuth callback URLs. Diagnose upstream failures using the
sanitized access log. Review the application's separate OAuth logging before
using real credentials: the existing callback prints sensitive values.

## 4. Validate without starting services

Run commands from the repository root. Avoid printing the full rendered Compose
configuration because `env_file` values can contain credentials.

```bash
docker compose -f docker-compose-prod.yml config --quiet
docker compose -f docker-compose-prod.yml run --rm --no-deps nginx nginx -t
```

The syntax check uses dynamic DNS resolution, so it does not need running
backends. Pulling the NGINX image requires network access.

## 5. Start and inspect the application

Production and development share published ports and, by default, the same
Compose project name. Inspect existing containers before switching between
files. Do not run both stacks on these ports or remove database volumes.
The following command can build images and runs the existing migration service.

The previous inspection found a standalone `postgres` publishing port 5432.
The current preflight found no running containers, so that conflict is no longer
present. Inspect again before startup: an independently started database can
occupy 5432. Do not stop or reconfigure another database without checking its use.

Backend startup still needs its existing environment, including the production
Rocket secret key, OAuth configuration, PostgreSQL, and Redis. Container clients
must use service names such as `postgres` and `redis`, rather than host loopback.
Secrets must not be copied into this guide or printed in logs.

```bash
docker ps --format '{{.Names}} {{.Ports}}'
docker compose -f docker-compose-prod.yml ps
docker compose -f docker-compose-prod.yml build backend-1
docker compose -f docker-compose-prod.yml up -d postgres redis backend-1 backend-2 backend-3 nginx
# Optional, after the API-only experiment:
docker compose -f docker-compose-prod.yml up -d --build frontend
docker compose -f docker-compose-prod.yml ps
docker compose -f docker-compose-prod.yml logs --tail=30 nginx
```

After starting the optional frontend, open `http://127.0.0.1:8001`. Exercise
the weather and routing forms and inspect requests in browser developer tools.
API calls should reach port 8000.
The production frontend currently has no custom SPA fallback configuration;
deep-link refresh behavior is outside this step.

## 6. Check acceptance criteria

```bash
curl -i http://127.0.0.1:8000/api-docs/openapi.json
curl -i http://127.0.0.1:8000/backend/does-not-exist
docker compose -f docker-compose-prod.yml port nginx 80
docker compose -f docker-compose-prod.yml port backend-1 8000
```

The API document should return 200 and an unknown backend route should retain
404. The proxy publishes port 8000; the backend port lookup should report no
published mapping. Check a POST through the routing form as well as the GET.
Verify login/logout separately with the real Auth0 environment; passing proxy
checks does not establish that live login works.

After editing the proxy configuration, validate it before reloading:

```bash
docker compose -f docker-compose-prod.yml exec nginx nginx -t
docker compose -f docker-compose-prod.yml exec nginx nginx -s reload
```

If the backend is unavailable, expect a gateway error. If it stalls after
connecting, expect a timeout response after the configured inactivity interval.
With retries disabled, a request already assigned to a failed backend can
return a gateway error. Passive failure detection can exclude that backend from
subsequent selections. Failure experiments are separate from the all-healthy
round-robin test; they do not promise lossless failover.

## Instance identity and the round-robin experiment

`backend/src/instance.rs` implements a Rocket response fairing that adds
`X-Backend-Instance` to success and error responses without changing their body.
`INSTANCE_ID` accepts 1-64 ASCII letters, digits, hyphens, or underscores. An
invalid value fails startup; a missing value defaults to `backend-local` for the
existing single-process development setup. CORS exposes this header to browser
JavaScript. A proxy-generated error has no backend identity header.

With all three backends ready, stop other API clients and run:

```bash
python3 scripts/check_round_robin.py
```

The script needs only Python's standard library. It sends requests to the
existing `/api-docs/openapi.json` endpoint, avoiding provider calls, cache writes,
and authentication. It requires HTTP 200 and a recognized instance header.
Thirty sequential requests must yield 10 responses from each instance; 90
concurrent requests with 6 workers must yield 30 each. The first nine sequential
identities are printed to show the rotation. The first identity is not fixed.
After counting distribution, three additional requests check GET 200/404, an
invalid routing POST returning 400, and browser exposure of the instance header.
No valid coordinates are sent and no provider request is made by those checks.

All requests, including other clients and failed probes, consume turns. Exact
counts assume no other API traffic and all replicas healthy. This experiment
checks routing correctness; it is not a throughput or latency benchmark.

```bash
python3 scripts/check_round_robin.py --base-url http://127.0.0.1:8000
cargo test --locked -p backend instance::tests
cargo test --locked -p backend repositories::api_logs_repository::tests
```

## Unnamed route logging fix

The real HTTP experiment found a pre-existing panic in `ApiLogger`: Swagger's
OpenAPI route has no route name, and the logger unwrapped that missing value.
Although the handler produced HTTP 200, the response fairing panicked and the
proxy received no response, producing 502. The logger now uses `unknown` for
unnamed routes. A local Rocket HTTP regression test exercises the actual Swagger
route and the logger without requiring a database.

## Previous single-instance verification

On November 26, 2026:

- `docker compose -f docker-compose-prod.yml config --quiet` passed.
- `nginx -t` passed in the selected image (NGINX 1.28.3).
- An isolated Docker HTTP experiment using the then-current proxy configuration and a
  fake NGINX upstream passed: GET path/query preservation, POST method/path
  preservation, public Host and cookie forwarding, replacement of an untrusted
  forwarding header, and preservation of upstream 201 and 404 statuses.
- The experiment's access log showed paths without the probe query string.
- `git diff --check` passed for tracked changes.

The fake-upstream experiment did not exercise the Rust backend, request body
contents, real OAuth, database, Redis, timeout behavior, or DNS recovery after
recreation. Full application build/startup and live Auth0 login were not run.
The pre-existing PostgreSQL container was left running; no migrations ran.
Temporary HTTP experiment containers and their network were removed afterwards.

The image entrypoint reports that its IPv6 script cannot modify the mounted
default configuration. This is expected for the read-only mount; `nginx -t`
still succeeds.

At the end of that earlier step, full application startup and user code review
remained outstanding. The current verification is recorded separately below.

## Current verification and handoff

Implementation: three backend services share one production image, environment
and migration dependency. NGINX uses equal-weight round robin; each backend
identifies its responses. The previous uncommitted routing changes are preserved.
Verified on November 26, 2026:

- Production backend image built successfully after the logger fix. All three
  running containers use the same image digest. Existing compiler warnings remain.
- Compose validation and contract checks passed: one image and shared cookie key,
  three distinct identities, no published backend ports, one migration dependency.
- `nginx -t` passed.
- Two instance identity tests and the unnamed-route logger regression test passed.
- Against the actual production Rust containers through NGINX, 30 sequential
  requests returned exactly 10 responses from each backend. The first nine
  responses rotated `backend-1`, `backend-2`, `backend-3` three times.
- Ninety concurrent requests with six workers returned exactly 30 responses from
  each backend. Every response in both batches was HTTP 200.
- Additional live checks passed: GET 200, unknown route 404, invalid routing POST
  400, and CORS exposure of the instance identity header.
- `git diff --check` passed.

These are actual proxy/application HTTP checks with PostgreSQL startup and the
existing migration service. They do not verify browser interaction, live Auth0
login, a real weather provider, real OSRM routing, or replica-failure behavior.
The frontend and AI services were not started for the isolated API experiment.
NGINX, three backends, PostgreSQL, and Redis remain running for user review.
No commit or push was made. The user has not yet accepted the change.

The first startup attempt also found that an old PostgreSQL container had no
network attachment. Recreating PostgreSQL and the migration container restored
Docker DNS while retaining the named data volume. Migrations subsequently
completed successfully. The orphaned legacy single-backend container was not
removed. Temporary detailed logging on one backend was reverted before the final
HTTP experiment.

## Next step: distributed single-flight

The round-robin result is ready for review. A controlled follow-up experiment
used the existing local weather mock and a unique, initially uncached test city:
30 simultaneous requests returned HTTP 200, distributed 10/10/10. Logs counted
exactly one mock provider call in each process, three calls in total. The probe
cache key was removed afterwards. No real weather provider was used. This is
evidence of the current limitation, not verification of distributed coordination.

The next implementation needs its own approved plan.
`WeatherSingleFlight` currently coordinates only inside each Rust process.
Several replicas can independently become leaders for the same uncached city
before any has populated the shared Redis cache. A shared cache alone does not
prevent duplicate provider calls.

Proposed scope for the next change:

1. Preserve local single-flight to reduce redundant Redis coordination per process.
2. Add an atomic per-city Redis lease with a unique ownership token and expiry,
   followed by a cache recheck before calling the provider. Release or renew only
   when the ownership token still matches.
3. Give followers bounded cache polling with backoff/jitter and explicit behavior
   for provider errors, Redis errors, cancellation, and leader disappearance.
4. Replace blocking mock delay with asynchronous waiting and make counted local
   provider tests reproducible across all three processes.
5. Verify normal cold-cache deduplication, independent cities, stale-owner cleanup,
   timeout, and leader failure before claiming guarantees.

The next proposal should define expiration/renewal and provider timeout budgets
explicitly. A Redis lease cannot
unconditionally promise exactly one provider call if the holder stalls beyond
its lease. Review these guarantees before choosing the implementation.

Distributed coordination is not implemented in this change. A single proxy and
shared database on one host still do not supply host-level high availability.
