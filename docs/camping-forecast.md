# Campsite forecast: phase 4, steps 1 and 2

An authenticated user can retrieve the OpenWeather **5 day / 3 hour** forecast
for a campsite already stored in PostgreSQL. This endpoint does not use One Call,
or make booking availability claims. Application warning rules are described below.

## User interface

**Pronađi kampove** starts authenticated campsite discovery and then automatically
queues forecasts for every returned campsite, at most three requests at a time.
Results display before weather finishes; a weather failure never discards search
results or changes amenity ranking. The per-card fetch button is removed.

One **Vremenska prognoza** button above the result sections opens the chosen daily
card presentation. It reads this search's already fetched data without making
another request. Select a campsite and local date to see temperature range,
rain/snow totals, maximum precipitation probability/wind and three-hour intervals.
The shared dialog retains X/Escape dismissal, focus containment and restoration.
Day/campsite controls remain in place during progressive updates.

Cards show labeled rain, thunderstorm and snow badges only for available intervals
within that campsite's selected stay. Missing days remain unknown; partial days
are identified. Rain/snow are millimetres per provider interval, not snow depth.
The coverage explanation accounts for five rolling days intersecting six dates.

## Application warnings

The backend calculates `days[].warnings` from that day's nonexpired, stay-covered
slots, including partial days. The browser displays these authoritative warnings;
it does not calculate its own temperature/wind/rain thresholds. Each warning has
`code`, UTC `timestamp`, optional measured `value`, `threshold`, and `unit`.
Warnings are calculated on each response, including cached data, so existing
snapshot documents need no migration. The UI labels them **Procena aplikacije**.
They are product advisories, not official meteorological alert levels or a safety
guarantee. Weather does not change amenity matching or ranking.

| Code | Inclusive default rule | Optional backend environment setting |
| --- | --- | --- |
| `thunderstorm` | Thunderstorm flag or condition in group 2xx | None |
| `strong_wind` | Wind >= 10 m/s | `CAMPING_WARNING_WIND_M_S` |
| `strong_gust` | Gust >= 15 m/s | `CAMPING_WARNING_GUST_M_S` |
| `heavy_rain` | Rain >= 10 mm per 3-hour interval | `CAMPING_WARNING_RAIN_MM_3H` |
| `low_temperature` | Temperature <= 5 degrees Celsius | `CAMPING_WARNING_COLD_C` |
| `high_temperature` | Temperature >= 32 degrees Celsius | `CAMPING_WARNING_HEAT_C` |
| `snow` | Positive snow amount or condition in group 6xx | None |

Finite positive values are required for wind/gust/rain; temperatures must be
within the accepted provider temperature range, with cold below heat. Invalid
configuration returns `forecast_not_configured`. Apply identical settings on all
backend replicas. A precipitation probability alone does not trigger heavy rain.
A snow condition without a positive volume does not invent a measured volume.
Unavailable dates have no warnings. Repeated codes get one compact card badge,
while the modal lists individual dated forecast terms and triggering values.

HTTP 401 stops scheduling and opens the existing Auth0 login modal once through
`camping-login-required`; server-side User authorization remains mandatory. Each
forecast has a 25-second browser deadline. Search changes/unmounting cancel the
queue and ignore obsolete replies. HTTP/JSON/network errors are friendly and may
be retried per campsite in the modal; retry does not repeat campsite discovery.
HTTP 429 pauses new work for Retry-After and enables explicit retry after the
countdown. No unbounded automatic retry loop is used. CORS exposes Retry-After
for the separate local frontend/backend ports. Departure remains exclusive and
bounded to 366 days.

Stale successes also pause queued work when their refresh metadata contains
retry timing. Manual retry preserves usable prior data on failure. Original
retrieval time and age are displayed, with local age advancement anchored to the
server's `age_seconds`. Expired intervals and data older than one hour are removed
from the display without new requests, including while the dialog remains open.

Provider references: [five-day forecast](https://openweathermap.org/api/forecast5)
and [weather condition codes](https://openweathermap.org/api/weather-conditions).

## Configuration and migration

- `WEATHER_API_KEY`: existing server-side OpenWeather key with access to the
  `/data/2.5/forecast` product. Never put this key in browser code.
- Optional `CAMPING_FORECAST_API_URL`: defaults to
  `https://api.openweathermap.org/data/2.5/forecast`. It is separate from the
  existing current-weather URL. HTTPS is required except for loopback test servers;
  credentials, query strings and fragments in this base URL are rejected.
- Apply `backend/migrations/2026-12-09-120000_campsite_forecasts` using the existing
  migration workflow (`diesel migration run` from `backend`, with the correct
  `DATABASE_URL`). Existing local and Compose migration runners apply pending
  migrations when their setup/import commands run.

An absent API key produces a friendly "not configured" response. Network,
provider authorization/quota failures and malformed provider responses produce a
friendly temporary-unavailability response. Provider URLs, keys, response bodies
and raw errors are never returned or logged by this module.

## Forecast age and refresh failures

A snapshot up to 15 minutes old is fresh and bypasses provider work. When refresh
fails, the endpoint may return a snapshot up to **60 minutes** old (inclusive),
provided it still has nonexpired intervals. Its original `fetched_at` and forecast
horizon are preserved. It is explicitly marked `freshness: "stale"`, with
`age_seconds` and `refresh_error: {code,message,retry_after_secs}`. A concurrently
saved fresh snapshot is returned as fresh. Older/future-dated/fully expired
snapshots cannot be used. Authentication, origin, input and campsite existence
checks are never bypassed by fallback. A database outage cannot recover data
that cannot be read.

Without fallback data, errors retain friendly `error` text and add stable `code`:
`forecast_not_configured`, `forecast_provider_unavailable`,
`forecast_invalid_provider_data`, `forecast_coordination_unavailable`,
`forecast_storage_unavailable`, or `forecast_rate_limited`. Provider HTTP 401/403
means server configuration trouble, not a user login failure. Provider HTTP 429
retains bounded retry timing (60 seconds when missing/unparseable), as does the
existing Redis forecast budget. A stale success includes that timing in
`refresh_error.retry_after_secs`; a failure uses HTTP 429 and `Retry-After`.
Only stable error categories are logged, never provider bodies, keys or URLs.
The browser uses allowlisted messages and preserves search results during errors.

## API

`POST /backend/camping/forecast`, JSON:

```json
{"campsite_id":"<catalog UUID>","arrival":"2026-12-09","departure":"2026-12-19"}
```

Send the existing private authentication cookie, `X-Weather-Request: 1`, and a
trusted browser Origin. Authentication and origin checks happen before acquiring
a database connection or contacting the provider. Anonymous requests receive
JSON HTTP 401; invalid browser writes receive JSON HTTP 403.

Arrival must be today in `Europe/Belgrade`. Departure is exclusive and must be
later than arrival, at most 366 days later. Coordinates come from the catalog,
never from client-supplied latitude/longitude.

The response contains `campsite_id`, `fetched_at`, `source: "OpenWeather"`, and
one `days` entry for each requested stay date. Each entry has `date`, `status`
(`available`, `partial`, `unavailable`) and `slots`. Slots preserve UTC timestamps,
Celsius temperature, provider weather IDs and description, three-hour rain/snow
amounts, precipitation probability, wind/gust speed in m/s and whether any weather
ID is in the thunderstorm group 200–299. A missing rain/snow object means zero
for that interval, according to this provider's response format.

Actual forecast timestamps determine coverage. A rolling 120-hour forecast can
intersect **six calendar dates**, with partial first and last dates; it must not be
presented as five complete calendar dates. Local grouping uses IANA timezone
rules, including daylight saving time. A day is fully available only when eight
continuous three-hour slots span the local day; boundary, missing-interval and
DST-transition days are conservatively partial. Days with no remaining forecast
slots are unavailable, not sunny or dry.

## Persistence and resource bounds

`campsite_forecast_snapshots` stores complete normalized snapshots, their campsite,
provider, original location and retrieval timestamp. Responses intersect a snapshot
with the requested stay, dropping expired slots. After authentication, origin and
catalogue-location checks, fresh snapshots are read from Redis first, then
PostgreSQL. PostgreSQL hits fill Redis only for the remainder of the original
15-minute freshness window. No cache hit spends provider budget. See
[Redis snapshot caching](forecast-redis-cache.md). Existing legacy snapshots
without verifiable coordinates require one refresh; they cannot supply fallback
for a potentially relocated campsite.

On a cache miss, replicas coordinate using the existing Redis pool. A campsite
lease lasts 45 seconds and has a unique acquisition token. Followers wait at most
15 seconds, polling the snapshot cache approximately every 250 ms, with durable
reads throttled to at most once per second. The owner always rechecks durable
storage on a cache miss after acquiring its lease, even within that throttle
window. No Redis connection is held while sleeping. Rocket retains the request database pool slot
during this bounded wait, so follower bursts can still cause database pool pressure. The owner rechecks the snapshot after acquiring
the lease, reserves provider budget, fetches and persists before releasing. Work
is bounded to 20 seconds, and each Redis acquisition/command is bounded to one
second. Release uses atomic token comparison, so an expired owner cannot delete
its replacement's lease; cancellation/crashes recover by lease expiry. A Redis
failure returns friendly JSON 503 on a cache miss, without calling OpenWeather;
a fresh PostgreSQL snapshot remains usable.

`CAMPING_FORECAST_CALLS_PER_MINUTE` configures a forecast-only rolling 60-second
budget (default **30**, allowed **1–60**). Admission uses Redis server time and an
atomic sliding-window script shared across replicas and campsite locations. Only
cache-miss provider attempts spend budget; failures conservatively consume their
admission too. Exhaustion returns JSON **429**, `Retry-After` seconds and
`retry_after_secs`, with no provider call. There is no automatic server retry.
Malformed configuration fails closed rather than silently lifting the limit.

The budget namespace hashes the server API key; raw credentials are not stored
in Redis keys or logged. When multiple keys belong to one provider account, set
the same nonsecret `CAMPING_FORECAST_ACCOUNT_ID` on every replica/key to share
one hashed budget namespace. All replicas must use matching limits, Redis and
PostgreSQL. **The existing city-weather endpoint does not use this forecast
budget**; leave account capacity for that endpoint and other consumers. This
budget is not a guarantee against the provider's account-wide limit.

Provider requests have 4-second connect/12-second overall timeouts, redirects
disabled, a 512 KB body limit and a maximum accepted rolling horizon of five days.
Unavailable data is never invented to fill the rest of a stay. Each successful
refresh inserts a new historical snapshot row. The separate `forecast-maintenance`
worker now deletes only `campsite_forecast_snapshots` rows older than 48 hours,
on startup and every 900 seconds thereafter. Its purpose is to bound database
growth, not to control freshness. Preview/manual commands, locking, timeouts,
local and Compose operation are described in [forecast retention](forecast-retention.md).

## Verification

```sh
cargo test -p backend camping_forecast
cargo test -p backend forecast_control
TEST_FORECAST_REDIS_URL='<isolated Redis>' cargo test -p backend forecast_control -- --ignored
TEST_FORECAST_REDIS_URL='<isolated Redis>' TEST_FORECAST_DATABASE_URL='<migrated test database>' cargo test -p backend database_snapshot_reaches_authenticated_stay_response -- --ignored
```

Backend orchestration verification: `cargo test -p backend forecast` passed
10 tests, with 5 integration tests explicitly ignored in that run. The four
Redis integration tests were then run against a disposable local Redis and
passed: 18 simultaneous requests through three independent pools made one
provider call; 24 distinct camps with a shared budget of five admitted exactly
five calls and rejected nineteen; cached results bypassed an exhausted budget;
and stale-owner release plus failed-work cleanup preserved lease ownership.
The ignored HTTP/PostgreSQL snapshot test also passed separately against the
local migrated database and disposable Redis. It creates and deletes its own
campsite fixture; no live OpenWeather request is used by these tests.

The ignored integration test creates a temporary campsite, exercises the
authenticated endpoint with a test-only verified-identity fairing and local HTTP
provider, verifies the saved rain/thunderstorm snapshot, and repeats the request
after the mock server has closed to verify reuse. It restores environment values
and removes the fixture afterward, including on assertion failure. Use a disposable migrated test database; production
JWT verification is not bypassed by application code. Unit tests cover Serbian
calendar boundaries/DST, ten-day coverage, rain/thunderstorm preservation,
malformed provider data, anonymous JSON errors and an HTTP mock provider.

Verified on December 9, 2026: seven forecast tests passed (including HTTP mock
and anonymous JSON/header checks); the separate authenticated HTTP-to-PostgreSQL
integration test passed against the migrated local Docker database. Temporary
fixtures were removed and the catalog remained at 124 campsites. Existing Rust
warnings outside this module remain.

The release frontend build and Chromium suite also passed, including the existing
login modal, a ten-day fixture with five covered and five unavailable dates,
rain/thunderstorm details, safe HTML error handling and a 320px mobile dialog.
An independent live call with the configured server key returned 40 forecast
intervals. During that initial check local PostgreSQL on port 55432 was
stopped and the Docker PostgreSQL migration was applied. Later orchestration
verification also reached the migrated native PostgreSQL instance successfully.

## Combined-search verification

The selected daily-card presentation was integrated after the user chose option 1.
Source Chromium checks passed for automatic forecast scheduling of all seven
fixture campsites, at most three concurrent requests, per-location rain/thunder/
snow, partial and unavailable dates, no requests on display/selection, scoped
retry, safe HTML failures, cancellation of stale searches, HTTP 429/401 and
320px mobile layout. Both source and production-release browser suites passed.
Existing campsite/filter/details regression checks passed. The Retry-After CORS
exposure was additionally verified with an allowed cross-origin request.

All 15 forecast tests passed together with local Redis and PostgreSQL, including
the mocked HTTP-to-database route and cross-pool budget/in-flight checks. The live
OpenWeather access check documented earlier was not repeated for this UI change.
Live Auth0 login was not part of these fixture tests. That baseline was committed
and pushed before the warning and stale-fallback changes described above.

## Warning and fallback verification

Verified December 9, 2026 for the approved warning/fallback slice:

- `cargo test -p backend forecast -- --include-ignored` passed **21 tests**, with
  `TEST_FORECAST_DATABASE_URL` pointing to the local migrated Docker database and
  `TEST_FORECAST_REDIS_URL` to the local development Redis. This includes warning
  threshold boundaries/configuration, unsupported coverage, exact 15/60-minute
  boundaries, rejection of future/expired snapshots, provider HTTP failure mapping,
  numeric/date `Retry-After`, shared Redis quotas and authenticated HTTP-to-database
  fallback. The database test removes its own temporary campsite/snapshots.
- `trunk build --release --dist /tmp/weatherapp-warning-dist` passed.
- Both `tests/integration/camping_ui/weather.cjs` and `check.cjs` passed against
  that release output; the weather suite also passed against source files.
  Fixtures cover authoritative backend warnings, compact nonduplicated badges,
  unavailable-day suppression, stale quota timing, safe error messages, failed
  and successful manual refresh, local expiry beyond 60 minutes, cancellation,
  authentication prompts and 320px layout. The mobile modal image was inspected.
- JavaScript syntax checks and `git diff --check` passed. Existing unrelated Rust
  warnings remain. No live OpenWeather or Auth0 login was exercised for this slice.

No retention job or cleanup migration was introduced in that warning/fallback
slice. Retention and Redis snapshot caching were separately approved afterward.

## Retention and snapshot-cache delivery

The next approved slice adds the two independently scoped components linked above.
No UI/API response shape or amenity ranking changed. Shared provider-budget and
authentication protections remain in place. Verification uses disposable
PostgreSQL/Redis containers and a controlled provider, never the application
database or live OpenWeather. Detailed evidence is recorded after integration.

Integration verification completed on December 9, 2026:

- All **24 forecast tests** passed, with no ignored tests, against a disposable
  PostgreSQL 17 container and Redis container. The provider was a local HTTP
  fixture. This includes cache TTL, corrupt-entry repair, location isolation,
  Redis outage fallback, authenticated warm-cache responses, rate budgets and
  18 concurrent requests through three pools when cache publication fails.
- All **5 retention CLI unit tests** passed, including the libpq URI encoding
  regression discovered during real SQL integration.
- `python3 scripts/check_forecast_retention.py --config <disposable test config>`
  passed preview immutability, old/new cutoff, repeat cleanup, camp/contact
  preservation, advisory-lock exclusion, startup/repeated worker execution,
  unavailable-database retries, SIGTERM and native Session process-group shutdown.
  Its default mode provisions and removes its own disposable PostgreSQL.
- Both local retention-wrapper tests passed. Both Compose configurations passed
  `config --quiet` (production used dummy runtime values, not printed secrets).
  Python/Bash syntax, Rust formatting and `git diff --check` passed.

Application data was not cleaned during verification. Full production images and
the running application stack were not rebuilt/redeployed in this check; rebuild
and restart activate the new worker and migration in that environment. No live
Auth0/provider call, commit or push was made for these two tasks.
