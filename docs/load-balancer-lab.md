# Load Balancer Lab: first delivery

The Yew page `/lab` connects to real weather coordination events. It offers
one to three distinct cities and round robin (the only deployed NGINX policy).
The browser sends the selected requests through the configured backend URL;
use the NGINX URL, not a single backend address. The page shows three backend
cards and one current result row per request. With one city, select 10/20/40/60
requests. Two cities receive 30 each; three cities receive 20 each (60 total).
Both the frontend and backend enforce these budgets. Animation, histogram, timeline replay, and benchmark
are separate future work.

## Behavior

The Lab is admin-only. Its routes delegate to the shared `User` guard and require
the exact `admin` role in `https://rust-weather-api.com/roles`. Ordinary users
cannot access sessions, create runs, trigger indexed requests or read events.
Navigation is shown only for the backend-computed `is_admin` result. See
[administrative authorization](browser-security.md#administrative-tools).

The final successful results are **Cold cache** and **Cache hit**. A successful
request that started the provider is Cold cache; other successful requests,
including followers that waited for publication, are Cache hit. Cold cache is
therefore one per previously uncached city in the normal healthy single-flight
case. A warm city produces zero Cold cache results. Failure and incomplete
telemetry are never relabeled as cache hits.

The table collapses raw history by request ID; Waiting and Completed are not
additional final rows. Intermediate waiting/processing states remain visible
while requests run. Raw events remain available for future timeline replay.
Each row includes its city from the saved run, so changing the next run's inputs
does not relabel existing results. Cities are trimmed and must be distinct under
the same ASCII case normalization as the weather cache. Indexed requests rotate
through cities to allow independent city leaders to execute concurrently.

The 60-request budget is traffic to this application, not 60 OpenWeather calls.
Cold runs normally make two provider calls for two cities, or three for three.

The existing weather cache and Redis lease algorithm remain authoritative.
The lab neither deletes nor bypasses the city cache. An already cached city
therefore produces cache-hit events and zero provider calls. For a cold city,
the successful Redis lease owner calls OpenWeather; followers wait for Redis.
The provider counter measures calls started by requests in this experiment;
ordinary traffic can be the leader for the same shared city outside the run.
Fast requests finish at their real speed; no artificial delay is added.

Each raw event carries the actual backend instance, request index, sequence, kind,
and milliseconds since run creation. Redis TIME supplies the common clock;
atomic Lua list appends assign sequences and clamp timestamps against backwards
clock adjustments. These are observation timestamps, not packet transit times
or benchmark-grade clock synchronization. Recording events itself adds latency.

Events include received, cache hit, leader, waiting, provider started/finished,
result published, and completed/failed. A failed provider can publish a shared
failure; a published event alone is not a successful weather response. Followers
are recorded once when they wait, not once per Redis poll.

## Access and limits

All `/backend/lab/*` routes require the existing private `access_token` cookie,
validated as an Auth0 RS256 JWT with configured issuer, audience, and expiry.
The legacy `Bearer secret-token` bypass is explicitly unsupported here.
This protects the lab; it does not change or certify other legacy auth routes.
Every backend replica needs the same strong `ROCKET_SECRET_KEY` to decrypt the
same private cookies, and matching `AUTH0_DOMAIN` and `AUDIENCE` settings.
JWKS are cached for five minutes, so a new signing key can require that interval
before acceptance. Key retrieval and validation waiting have bounded deadlines.

Only the run owner can submit its requests or read its events. A run permits
exactly the selected indexed requests; duplicate indices return 409. Submissions
must arrive within 60 seconds. Metadata and event lists expire after ten minutes;
there is no permanent experiment history. Events are capped at 2048 per run.
One run per user per 60 seconds and ten runs globally per 60-second window limit
quota exposure. These lab limits do not cover ordinary weather endpoints.
Each backend accepts at most 16 concurrent lab SSE streams, each lasting at most
45 seconds. Mutations require `X-Lab-Request: 1`, with existing allowed-origin
CORS preflight rules. All lab responses are private/no-store.

The SSE connection replays the run's events from Redis and then polls for new
events. The frontend deduplicates sequences. NGINX honors `X-Accel-Buffering: no`
on the stream. Closing the page closes the subscription; already submitted
weather requests may continue. Stream interruption is shown as incomplete
telemetry rather than invented completion. This slice does not resume interrupted
experiments from a refreshed page.

## Start locally

After the normal database/Redis setup described in the README, rebuild both
components and recreate all three replicas:

```sh
docker compose -f docker-compose-prod.yml build backend-1 frontend
docker compose -f docker-compose-prod.yml up -d --no-deps --no-build backend-1 backend-2 backend-3 frontend
```

Keep `frontend/config.json` pointing at `http://127.0.0.1:8000/backend` for this
local setup. Open `http://127.0.0.1:8001/`, sign in, and follow **Load Balancer Lab**
or visit `/lab`. Use the same hostname consistently for cookie delivery.
The frontend production NGINX configuration supports direct `/lab` visits and
refreshes. The new page is responsive and does not depend on Bootstrap loading.

## Verification

With Redis on localhost:6379:

```sh
TEST_REDIS_URL=redis://127.0.0.1:6379/ cargo test --locked -p backend lab -- --include-ignored
cargo check --locked -p frontend --target wasm32-unknown-unknown
```

Lab tests cover shared privacy/rate limits, input validation, duplicate/index
limits, ordered Redis events across three backend identities, one provider call,
29 followers, cache reuse, anonymous/bypass rejection, and JWT signature/issuer/
audience/expiry validation. The RSA fixtures are public test credentials only.
Existing distributed weather and lease tests remain applicable.

For a browser UI test, build the frontend with Trunk (`cd frontend && trunk build
--release`), install Playwright in a temporary tooling directory, then run:

```sh
npm install --prefix /tmp/weather-ui-tools playwright
/tmp/weather-ui-tools/node_modules/.bin/playwright install chromium
NODE_PATH=/tmp/weather-ui-tools/node_modules node tests/integration/lab_ui/check.cjs frontend/dist
```

This uses the actual compiled WASM application and controlled API/SSE fixtures.
It checks the anonymous gate, exactly one Lab navigation link, single-city
20-request runs, two-city 30-per-city runs, three-city 20-per-city runs, one
final row per request, cold/warm outcomes, stable city labels, mobile overflow,
and interrupted-stream recovery. It
does not verify a live Auth0 login or an end-to-end authenticated Docker run.
Screenshots are written under `/tmp/load-balancer-lab-*.png`.

Verified on November 26, 2026: backend lab tests passed, and the selected backend
regression suite passed 41 tests (legacy live weather/Redis tests excluded).
WASM check/build, a Trunk production build, NGINX configuration validation, and
the Chromium UI fixture test passed. Desktop/mobile screenshots were inspected;
a global button minimum-width conflict was fixed within the lab stylesheet.
Live Auth0 login and an authenticated three-container Docker lab run remain
unverified. Existing running application containers were not replaced.


November 27 update: the create-run API now accepts `cities: ["Belgrade", "Nis"]`
instead of the earlier singular `city`; `requests` remains the total budget.
Rebuild both frontend and all backend replicas together and start a new run.
This is not backward compatible with old clients or still-retained old run
metadata (metadata expires after ten minutes).

Verified on November 27, 2026: four shared model/result tests and nine selected
backend lab/auth tests passed. The Redis multi-city test covers 2 cold cities,
3 cold cities, and a 3-city run with one warm city; every city is served by all
three backend identities. Expected final totals are 2 cold / 58 hit, 3 cold /
57 hit, and 2 cold / 58 hit respectively. WASM check, Trunk production build,
and the updated Chromium UI test passed. Browser checks include a single home
navigation link, equal city allocations, collapsed final results, warm-cache
results, and preservation of old city labels when editing the next run.
The browser uses API fixtures; live Auth0/OpenWeather were not exercised.


## Development and algorithm preview

For a source-mounted three-replica setup with automatic Rust/Trunk reload,
follow [the development guide](development.md).

The algorithm dropdown includes Round robin and Power of two choices. The latter
is a preview only: it shows `Not implemented`, updates the NGINX banner, and
blocks experiment creation both through the disabled button and the component's
start handler. It does not reconfigure NGINX or implement a second routing policy.
Selection is locked while an experiment runs.

Cards with actual `ProviderStarted` events get a red server name and a Leader
badge. A subtle pulse appears while the provider request is active, stops after
provider finish/terminal events, and respects reduced-motion preferences. The
leader highlight remains in the finished run and resets when a new run starts.
A warm-cache run highlights no leaders. Several cities can elect leaders on
several replicas; leadership remains per city/request, not globally per server.

Leader cards list the distinct cities mapped from their `ProviderStarted` request
IDs using the experiment's saved city list. Editing the next experiment's inputs
does not relabel old results. The algorithm warning has a reserved space inside
the fixed-width algorithm control, preventing other controls from moving when
the selection changes.

Failed server outcomes and unsuccessful HTTP responses color the entire request
row red. HTTP failures are tracked separately by request ID: a successful server
event does not prove the browser received a successful response. If no telemetry
exists for a failed HTTP request, its instance is `Unknown` and its timestamp is
unavailable; the UI does not invent server events. Such a failure does not count
as a received server terminal event; missing telemetry still reports interruption.

### Reading the backend implementation

1. `lab::run_request` claims the authenticated run/request index, resolves its city
   with `LabRun::city_for`, and emits `Received`. The city mapping belongs to the
   saved experiment, not to mutable browser inputs.
2. `distributed_weather::get_observed` normalizes the city and first checks shared
   Redis weather/error results. A cached result avoids provider work entirely.
3. `RedisLease::try_acquire` executes `SET key token NX PX ttl_ms`. NX and expiry
   belong to one atomic command. A separate GET followed by SET would allow two
   processes to both see an absent key and both become leaders.
4. The winner rechecks the cache before fetching. A previous leader could have
   published between the first cache read and acquisition. `ProviderStarted`
   records the actual caller; the UI resolves its city through the request ID.
5. Other requests poll with a small jitter, releasing connections between reads.
   Provider, Redis and total request timeouts bound different kinds of waiting.
   One city has its own lease; another city can fetch concurrently on the same
   backend or on a different backend.
6. `RedisLease::publish` uses a Lua script to check the owner token, save the result
   with TTL and remove the lease atomically. A paused old leader cannot publish
   over a replacement owner's result. `release` also compares tokens atomically;
   unconditional DEL could delete someone else's newer lock.
7. Provider errors are shared briefly to suppress immediate follower retries.
   Redis failure returns an error instead of making uncoordinated provider calls.
   A cancelled/crashed owner leaves a lease that expires. Lease expiry permits
   recovery, but cannot guarantee exactly one external call under arbitrary
   process pauses, partitions or Redis failover.
8. The route emits `Completed` or `Failed`. `Trace::emit` stores ordered events
   and Redis-based relative timestamps in shared Redis. The SSE endpoint streams
   those observations; the shared result reducer collapses event history into
   one current row per request. Waiting is an intermediate state, not a final
   success result. A provider caller that fails is `Failed`, not `Cold cache`.

This UI refinement changes no backend coordination behavior; explanatory comments
were added at the election, cache recheck, publication and release boundaries.

Verification for this refinement: the new Chromium test first failed against the
previous assets because algorithm selection changed control dimensions. With the
updated assets, the full fixture suite passed, including two cities led by the
same server, exact desktop/mobile control geometry, a server Failed event, an
HTTP 503 despite a Completed event, and an HTTP failure without telemetry.
Frontend WASM checking and the Trunk release build passed (existing warnings
remain). These are browser fixtures, not new live OpenWeather or distributed
backend integration checks; backend execution logic was unchanged in this step.
