# Phase 3 implementation contract

The user approved three parallel agents and direct persistence of crawler findings.
No commit/push without a new confirmation. Preserve local import script comments.

## Ownership

- Main agent: shared/src/camping.rs, enrichment read integration module, coordination,
  documentation and final integrated verification.
- Agent 1: backend/src/rocket_routes/camping_route.rs; frontend/public/camping-planner.js;
  frontend/styles/camping.css. Own filter/rank logic and enriched card rendering.
- Agent 2: two crawler adapters, shared crawler utilities/CLI, migration and crawler tests.
  Do not edit shared models, camping route, frontend or launcher.
- Agent 3: tests/integration/camping_ui/check.cjs, independent regression tests/review.
  Report production-code defects to owners instead of editing their files.

## API

Shared Rust definitions in shared/src/camping.rs are authoritative. Request gains
preferences (map key -> required/preferred, omitted means ignore) and tent_mode
(own/rent, default own). Supported amenity keys are existing eight has_toilet,
has_shower, has_parking, has_electricity, has_wifi, has_refrigerator,
has_drinking_water, is_pet_friendly. Rent adds required tent_rental condition.
No inference of rental from tent pitches or prices. Unknown is not confirmed.
Preferred confirmed conditions receive equal points, distance breaks ties.
Confirmed matches rank ahead of approximate candidates. Only best confirmed card
may be is_recommended, and no recommendation label when no criteria were requested.
Confirmed forbidden access (no/private) and explicitly informal/backcountry sites
are excluded before ranking. Basic camp_site tag alone is not proof of informal.
All selected condition statuses are visible, and approximate results separate.

## Enrichment storage and integration

Agent 2 creates backend/migrations/2026-12-08-140000_campsite_enrichment/{up,down}.sql.
Table campsite_enrichments: campsite_id UUID REFERENCES campsites(id) ON DELETE CASCADE,
provider TEXT, document JSONB NOT NULL, updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
PRIMARY KEY(campsite_id,provider). document exactly serializes CampsiteEnrichment.
Providers camp_dunav and belgrade_avala. Resolve existing campsites by OSM source ID
or exact official website host, never fuzzy name; raw OSM preserved. Persist a
campsite_sources record source=official_website, external_id=canonical official
host, source_url=official homepage, field_provenance={} to preserve independent
ownership. Do not claim ownership of OSM canonical columns without updating them.
Do not overwrite OSM columns; website facts remain independent.

Main supplies super::camping_enrichment::load(conn) -> QueryResult<HashMap<String,
CampsiteEnrichment>>. Agent 1 loads once per query and attaches by card.id before
ranking. Explicit fact.confirmed may supplement amenity unknowns; conflicting
explicit findings remain unknown. Rental reads key tent_rental; missing means
unknown. facts also include season, pool, restaurant, laundry, contacts and any
explicitly supported relevant service. User approved these extras. Prices retain
exact terms/currency/basis/evidence, never claim booking availability or current
validity. No inferred tent rental. Each fact/price needs source_url, evidence,
fetched_at. Render text safely and valid http(s) source links.

Enriched cards show a website data badge, source/date and expandable facts/prices.
Recommended+enriched style composes both without overriding either marker.

## Verification

Agent 2: adapter fixture tests, idempotent upsert, missing evidence stays unknown,
source safety/limits; real fetching only approved official two domains. Try sitemap
and WordPress discovery, HTML fallback allowed; report actual failures.
Agent 3: browser tests all preference submission, statuses/sorting, enriched-only,
recommended-only and combined styles, mobile, unsafe text; independent backend review.
Main: inspect code, run Rust checks, isolated migration/crawler/ranking integration,
frontend build + actual browser suite, and persist two sites into available DBs.

## Superseding checkbox revision

Per the user's later instruction, preferences are now key -> boolean. True means
requested/required; false or missing means ignore. There is no preferred tier.
The tent-rental UI is a checkbox mapped to the existing own/rent API field.
Score/max_score count confirmed/selected conditions, including rental. Exact
matches sort by distance; approximate by confirmed count then distance. All older
three-state examples in this implementation coordination note are historical.
