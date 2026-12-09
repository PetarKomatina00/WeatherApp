# Phase 2: geographic campsite discovery

## Delivered behavior

The home page now includes a Yew-mounted Leaflet planner. Choose one of 164
cities and administrative seats, set a radius (default 25 km, range 1–200 km), and choose
a departure date. Arrival is locked to today's date in Europe/Belgrade. Departure
must be later than arrival. Changing a control clears old results; only the
explicit search button sends a campsite-search request.

The draggable edge handle and numeric radius input control the same circle.
A radial line displays kilometers. Results appear as map markers and distance-sorted
cards. An unnamed source object is displayed as `Kamp bez naziva`; stored names
are not modified. Cards show known OSM access/type labels and source attribution.
The catalog intentionally includes all imported records, including informal,
basic, restricted and possible duplicate source objects. Unknown access is not
presented as confirmed public access. The generic missing-access message is not
repeated on individual cards; known restriction labels remain visible. Known
amenities distinguish present and absent; unknown amenities are grouped separately.
Website links open a new tab with noopener/noreferrer and are omitted for absent
or invalid URLs. Contacts and descriptions are rendered as plain text. No website
discovery, crawler or database enrichment runs when rendering results. No booking availability is inferred.

The city list is an offline GeoNames catalog of cities and administrative seats,
not a list of all villages or an address geocoder. Source and regeneration details
are in backend/data/README.md. The form appears below the weather search.
Radius editing never zooms inward: the map only zooms outward when necessary to
contain the circle. Arrival remains locked to today in Europe/Belgrade and refreshes
on window focus, every 30 seconds, and before search. The backend independently
validates the current date.
The radius may cross national boundaries; search uses the Serbia-imported catalog.

## Contracts and implementation

- `GET /backend/camping/options`: backend-local date and supported city centers.
- `POST /backend/camping/search`: `city_id`, `radius_km`, `arrival`, `departure`.
- Response: selected city/dates/radius and campsite IDs, optional names,
  coordinates, unrounded distance in km, source URLs and restriction labels.
  Cards also receive stored city/region, description, validated HTTP(S) website,
  eight tri-state amenities and public phone/email contacts. Normalized contact
  rows are combined with existing raw OSM contact tags, without duplicate values.
- Validation failures return JSON with HTTP 400; malformed JSON returns Rocket's
  HTTP 422. Database failures return HTTP 503 without database diagnostics.

The backend resolves city coordinates itself, rejecting arbitrary city IDs.
PostgreSQL computes the current date using the named Europe/Belgrade timezone,
including DST. A browser with an incorrect clock can still receive a date-validation error;
refresh to obtain the server date. Search is public, read-only and does not
call AI, weather, Overpass or geocoding providers.

For the current 127-object catalog, the backend loads the small catalog through
its existing Diesel pool and computes Haversine distances with Earth radius
6,371 km. Exact distance is used for inclusion and ordering; UI rounding does not
affect filtering. Equal-distance ties use stable internal IDs. This is a simple
linear scan; a materially larger catalog should use indexed spatial queries.
Matching source objects are grouped into display cards only when they are within
250 meters, have a matching name/alias after Serbian Cyrillic/Latin normalization,
and share a website host, contact or named operator. Unnamed or weakly matching
records remain separate. Every member must match every other member to avoid
chain merging. Area representations are preferred as the primary source; missing
details and distinct contacts are combined. Conflicting confirmed amenities become
unknown. Source rows remain unchanged in PostgreSQL, and every grouped OSM URL
is exposed through source_urls. Contacts split on semicolons and deduplicate phone
formatting/email case. The five-candidate limit belongs to later ranking.

Shared Rust contracts live in `shared/src/camping.rs`. Leaflet 1.9.4 is vendored
with its BSD license under `frontend/public/vendor/leaflet`. The city catalog is also bundled into the frontend so selection does not depend
on a successful options request. A small Yew component
owns widget mounting and cleanup; `camping-planner.js` owns only that widget's DOM,
form events, request cancellation and Leaflet layers. Changing controls aborts
in-flight searches and stale responses cannot replace newer state. Source strings
are rendered with textContent, not interpolated HTML.

Map imagery uses the public OSM raster endpoint with visible attribution and
normal browser caching/referrer behavior. There is no tile prefetch or offline
map feature. Tile availability is best-effort; a failure message leaves the form
and results usable. Follow the [OSMF tile policy](https://operations.osmfoundation.org/policies/tiles/)
and [Leaflet API](https://leafletjs.com/reference.html) when changing the map.

## Reproduce verification

```sh
cargo test --locked -p backend --bin backend camping_route --offline
cargo test --locked -p backend --bin backend product_scope_test --offline
cargo check --locked -p frontend --target wasm32-unknown-unknown --offline
python3 scripts/check_campsite_catalog.py --input tmp/serbia-campsites.json --search-api
```

The database check imports the original export into a disposable PostgreSQL 17
container, then runs the ignored Rocket HTTP test using TEST_CAMPING_DATABASE_URL.
It does not use the application's database. It verifies API success, sorted and
bounded results, unnamed records, invalid radius/dates and malformed JSON.
Unit tests cover spherical-distance boundary behavior and validation.

```sh
cd frontend
trunk build --release --dist /tmp/weather-camping-dist
cd ..
NODE_PATH=<directory-containing-playwright> node tests/integration/camping_ui/check.cjs /tmp/weather-camping-dist
NODE_PATH=<directory-containing-playwright> node tests/integration/lab_ui/check.cjs /tmp/weather-camping-dist
```

The camping test may also run without a dist argument for a standalone widget.
Browser tests use real Leaflet and controlled API fixtures. Tile requests are
blocked to avoid automated traffic to community servers. This verifies widget and
WASM integration, not live tile availability or a deployed frontend-to-backend path.

Verified December 8, 2026: backend unit/API regression tests, isolated PostgreSQL
HTTP integration, frontend WASM check, release Trunk build, new full-app camping
browser test and existing lab/chat/logout browser suite passed. Python syntax,
JavaScript syntax and Git whitespace checks passed. Existing compiler warnings
remain. No database migration or campsite data change is needed for this phase.
Running application services were not rebuilt or recreated. Deploy updated frontend
and backend images together using the established deployment workflow to expose
these endpoints in the normal stack.

Next phase: equipment/amenity requirements, confirmed versus approximate matches,
and backend scoring. Weather, AI comparison and crawling remain later slices.

## Manual catalog cleanup

The user manually removed duplicate node records for Kamp Kovčica, Kamp Dunav
and Kamp KAZALO from `tmp/serbia-campsites.json`; the export contains 124 records.
The separate duplicate report is a historical review artifact. Shared contacts
still occur for Šumski Mir and Eko resort / Екокампинг Фрушка гора, whose names
differ; these records were not automatically merged or deleted.

## Automatic catalog synchronization

`tmp/serbia-campsites.json` is the authoritative OSM snapshot. The user manually
removed three duplicate nodes; the current snapshot contains 124 records.
The importer supports `--input FILE --apply --sync --watch`: synchronization
runs in one transaction under an advisory lock, then checks file content every
two seconds. Unchanged files cause no further database writes. A restart performs
an initial reconciliation. Empty, partial, invalid or oversized snapshots are
rejected. Failed live updates retain the last committed catalog and are retried.

Missing OSM sources and their source-owned contacts, rentals and prices are
removed. A campsite survives when another source still owns it. Source-owned
fields removed from JSON become unknown, while fields owned by other sources
remain protected. This mode assumes a complete Serbia export, not a regional
subset. Ordinary `--apply` remains a non-destructive incremental import.

Native `local-dev/start.sh` performs initial synchronization and owns a catalog
watcher process. Both Compose files define an `import-campsites` watcher, started
after migrations; backend startup waits for its first successful import. The whole
`tmp` directory is mounted read-only so editor saves that replace the file work.
Rebuild and recreate the stack to enable this service in an existing deployment.
The watcher needs a running database and stops with its local session or container.

## Phase 3 extension

The search endpoint now supports optional amenity requirements and tent rental.
Forbidden/informal source records are excluded from results; confirmed and
approximate candidates are ranked separately. See [filtering and evidence](camping-filtering.md)
for business rules and [phase verification](camping-phase3-report.md).

## Search failures and radius increments

The UI radius now uses 5 km steps from 5 to 200 km; map dragging snaps to the same
increments. Typed in-range values round to the nearest step when committed. The
API still accepts the documented 1–200 km numeric range for other callers.
Search handles HTML proxy errors, empty/non-JSON responses, malformed success
payloads and network failures with controlled Serbian messages. Raw parser or
server messages are not displayed. Invalid request bodies return a JSON 400
response from the camping route. Native development now watches backend source and shared API types and recompiles/
restarts the backend after changes. Restart older launcher sessions once to enable
this behavior.
