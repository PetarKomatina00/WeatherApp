# Campsite recommendations in Serbia

## Direction agreed on December 8, 2026

The application is moving toward campsite selection in Serbia. Origin/destination
entry, alternative roads and route segmentation are outside the product scope.

Planned user flow:

1. Enter camping dates, an area/radius, owned equipment and required campsite amenities.
2. The backend queries a PostgreSQL/PostGIS campsite catalog, applies mandatory
   constraints and prepares comparable candidates using available weather and
   other relevant data. Unknown amenities are not treated as confirmed matches.
3. AI recommends a campsite from those candidates and explains the tradeoffs using
   supplied facts. The user remains free to choose any candidate.
4. After selection, an enrichment workflow retrieves missing or stale public
   business information: website, phone, email and price terms. Use known official
   websites first; search can discover candidates when a website is unknown.
   Crawling fetches pages, and AI may extract or explain their contents. AI output
   alone is not verified evidence.
5. Display sources, retrieval dates, uncertainty and failures. Prices must retain
   currency, charging basis, applicable dates and exclusions. Published prices do
   not prove booking availability.

Do not claim complete coverage of all Serbian campsites until coverage is measured.
Do not invent missing contacts, prices or amenities. External text is untrusted;
restrict crawling destinations and resource use before enabling enrichment.

## Current delivery boundary

This change removes the road-routing prototype and its frontend form, backend
provider/state/endpoint, public schemas, shared contracts and obsolete tests.
Weather lookup, Redis single-flight, the load balancer lab, authentication and
existing Claude chat remain. No new campsite database, recommendation algorithm,
AI workflow or crawler is implemented by this cleanup.

Next proposed slice: inspect existing data models and agree on the campsite
catalog schema, source provenance and a small verified Serbian seed dataset.
Implementation, commit and push follow the user's per-change approval workflow.

## Verification

The API regression test preserves the weather path and excludes retired routing
paths and schemas. The existing browser fixture suite also asserts the home page
has no road-route heading or origin/destination fields while exercising Claude,
authentication and the load balancer lab. These checks do not call paid providers.

Verified on December 8, 2026: the new public API test failed on the old routing
path before removal and passed after removal. Four shared tests, seven browser
security tests, frontend WASM checking, an isolated offline Trunk release build
and the Chromium fixture suite passed. Browser assertions confirmed the absence
of the road-route heading and coordinate inputs. Python syntax checking of the
updated round-robin script and `git diff --check` passed. The round-robin script
itself was not run against the live stack. Existing compiler warnings remain.
No database, live provider or running application deployment was changed. Commit
and push of this cleanup await the user's explicit approval.

## Phase 1 delivery

The catalog, migration and repeatable import have been delivered. Following the
user's updated instruction, all 127 OSM objects from the original export are
stored, including 37 unnamed records and previously excluded basic/informal sites.
Original raw source objects are retained, and possible duplicates remain separate.
Both catalog migrations and two imports were verified in the existing application
database, with no new rows or changes on repeat. See
[catalog operation and completed-phase verification](campsite-catalog.md).

Next slice: city selection, map radius and geographic search. UI defaults:
locked current arrival date in Europe/Belgrade, selectable departure, 25 km initial
radius and 200 km maximum. Weather uses the free five-day forecast relative to
query time and covers only available stay dates. AI must receive all relevant
backend candidate facts and user preferences. These later slices are not implemented.

Provide a delivery report when a whole phase is finished, rather than creating
an additional report for every small change or commit. The latest user instruction is to keep changes local and not push unless
explicitly authorized again.

## Phase 2 delivery

City/radius discovery, dates and map/list results are implemented and verified.
See [geographic search behavior, limits and phase verification](camping-search.md).
The offline GeoNames catalog supplies 164 city/administrative-seat centers without
a runtime external geocoder.
Search currently includes all stored source objects with visible restriction labels.
Equipment filters, scoring, weather and AI comparison remain future phases.

## Phase 3 delivery

Amenity requirements, tentative versus confirmed candidates, deterministic ranking
and official website enrichment for Camp Dunav and Camping Belgrade Avala are
implemented. This supersedes the earlier phase descriptions that listed filtering
and crawling as future work. Weather scoring and AI comparison remain outside the
current slice. See [behavior and limitations](camping-filtering.md),
[crawler operation](campsite-crawlers.md) and the
[phase verification report](camping-phase3-report.md). User review and commit/push
approval remain pending.

## Phase 4: forecast and stay coverage

The weather slice combines authenticated campsite discovery with automatic
forecast retrieval. One display button above the results opens daily forecast
cards and a campsite selector. It uses the free OpenWeather five-day/three-hour product at catalog
coordinates, preserves rain and thunderstorm data, and distinguishes available,
partial and unavailable stay dates. Backend application warnings cover thunder,
wind/gusts, heavy rain, low/high temperatures and snow, with configurable product
thresholds. Failed refreshes may use a clearly marked snapshot up to one hour
old, without extending coverage or changing amenity ranking. Full snapshots are
cached in Redis until their original 15-minute expiry; a separate maintenance
worker removes snapshots older than 48 hours every 15 minutes. See
[configuration and behavior](camping-forecast.md).
