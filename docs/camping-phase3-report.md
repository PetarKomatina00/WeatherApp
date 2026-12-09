# Phase 3 delivery and verification

Implementation completed on December 8, 2026; user code review and commit/push
approval are pending. The user explicitly requested three collaborating agents:
filtering/ranking/UI, two official crawlers/persistence, and independent review.
The main agent defined shared contracts, integrated the changes and ran final checks.

## Result

Eight optional amenity preferences and tent ownership/rental are submitted only
on explicit search. Mandatory conditions require explicit confirmation; preferred
conditions contribute equal points with distance as a tie-break. Approximate
candidates display their unmet/unknown conditions in a separate section. Explicit
forbidden access and informal/backcountry records are excluded. No preference
request or no supporting requested evidence produces no recommendation marker.

Recommended cards and cards with official website evidence have independent
visual markers. Their combined state retains both. Expandable details display
facts, prices, exact evidence, source links and retrieval dates. All external
content is rendered as text with validated links.

Two site-specific adapters retrieved these findings:

| Official website | Facts | Published price items |
| --- | ---: | ---: |
| Camp Dunav | 25 | 11 |
| Camping Belgrade Avala | 10 | 14 |

Dunav's sitemap and WordPress API were accessible. Avala's sitemap and homepage
were accessible; some optional bare-domain discovery URLs failed, so its usable
homepage supplied the data. No user intervention was needed. The reviewed artifact
was saved at `/tmp/weather-phase3-enrichment.json` and persisted in both the native
local and existing Docker PostgreSQL databases. The new migration was applied to
both. Each has two enrichment documents with separate official website sources;
OSM catalog columns were preserved. Reproduction commands are in
[crawler operation](campsite-crawlers.md).

No explicit tent-rental offer was found on either site. Tent pitch prices therefore
do not satisfy rental. Dunav's two different season-end statements are retained
with their sources. Prices are published claims, not guaranteed current tariffs;
booking availability, rental stock, party totals, weather and AI comparison are
outside this implementation.

## Verification actually run

- `cargo test -p backend camping_`: eight tests passed; two service-dependent
  tests ignored in this default invocation and run separately as described below.
- `cargo test -p shared`: four compatibility tests passed.
- Eight offline crawler fixture tests passed: explicit evidence, price parsing,
  negation, unknown rental, site restrictions, sitemap boundaries and SQL literals.
- The isolated catalog check with the original 124-record JSON passed migrations,
  repeat import, synchronization/watch behavior and its real PostgreSQL HTTP test.
- The isolated crawler PostgreSQL test passed migrations, exact and ambiguous
  campsite resolution, literal hostile evidence, idempotency, independent source
  ownership and complete transaction rollback. Its startup readiness probe was
  corrected to wait for TCP PostgreSQL readiness rather than the temporary Docker
  initialization server.
- A read-only Rocket integration test against the enriched native database passed:
  both real website documents and their prices reach search responses, mandatory
  statuses remain consistent and pitch prices do not establish tent rental.
- A release Trunk/WASM build succeeded at `/tmp/weather-phase3-dist`.
- Browser tests passed against both source and release frontend. The main agent
  repeated the release check. Coverage includes parameter submission, own/rent,
  exact/approximate groups, statuses, recommended-only/enriched-only/combined cards,
  hostile content, prior date/radius/map regressions and mobile widths 390/320 px.
  Desktop/mobile screenshots were visually inspected.
- Scoped JavaScript syntax and final `git diff --check` passed.

Existing compiler warnings remain; they are unrelated to this feature. No complete
Docker application rebuild/redeployment was performed. Restart local services or
rebuild/recreate frontend and backend images together to load the changed code.
The crawler is an explicit operator command and does not perform network requests
at application startup or during search. No commit or push was performed.

## Checkbox simplification

The user's subsequent UI revision replaces three-state preferences with compact
checkboxes (including tent rental). Selected amenities are mandatory positive
conditions; unchecked or false values are ignored, never interpreted as forbidden.
The request preferences object now uses booleans. Counts on cards indicate
confirmed selected wishes; the preferred-point model above is historical and
superseded. Backend tests cover false/omitted wishes and reject old string values.

Checkbox revision verification: nine backend unit tests passed (the two DB tests
are ignored by default); the enriched read-only API integration passed separately
with boolean preferences. The release frontend build and release browser suite
passed, including 320/390 px layouts, checkbox submission, deselection and combined
recommendation/enrichment cards. The mobile screenshot was visually reviewed.
