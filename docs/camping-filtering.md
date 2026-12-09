# Campsite filtering, ranking and official website evidence

Phase 3 adds deterministic recommendations; weather scoring and AI comparison
remain outside this slice. Published campsite information does not confirm pitch
availability, equipment stock or current prices. Contact the campsite to confirm.

## Search rules

Each of the eight catalog amenities is a compact checkbox: toilets, showers,
parking, electricity, Wi-Fi, refrigerator, drinking water and pets. A checked
amenity is requested and must be confirmed for a full match. Unchecked means
ignore, not a prohibition. Request preferences map keys to booleans; false and
omitted keys are ignored. Legacy preferred/required string values are rejected.
The tent-rental checkbox adds the required `tent_rental` condition; unchecked
means owned equipment. Pitch prices never prove equipment rental.

All selected conditions must be explicitly true for a full match. Unknown/false
conditions lead to a separate approximate section with per-condition states.
Explicit OSM access=no/private, informal=yes and backcountry=yes are excluded.
A basic campsite alone or absent access tag does not prove a prohibition.

Full matches sort by distance. Approximate matches sort by the number of confirmed
selected conditions, then distance, then stable ID. The score/max_score fields
represent confirmed/selected condition counts, not preferred points. Only the
nearest full match with at least one requested condition is recommended.
With no selections there is no preference-based recommendation.

Original OSM values remain in storage. Website facts are independent evidence;
missing fields stay unknown. Contradictory explicit evidence must not become a
confirmed match. No probability or AI-generated fact is used to fill missing data.

## Website data and presentation

Separate adapters inspect the official Camp Dunav and Camping Belgrade Avala sites.
Each stored fact and price retains its source URL, retrieval time and evidence text.
The separate `campsite_enrichments` table stores the structured document per campsite
and provider. An official website source identity protects independent evidence
when the OSM snapshot is synchronized. The crawler does not replace original OSM
columns or run during a search request.

Cards show website data in expandable details with source links, prices and dates.
The website badge and recommendation marker are independent so an enriched
recommendation displays both. Amounts retain currency and charging terms; no
party total or booking availability is calculated. Site update times and crawl
times are not assertions that tariffs remain valid.

## Operation and verification

Apply database migrations before using the updated backend; an absent enrichment
table is a deployment error. See the crawler documentation for fetch/apply commands.
The native and Compose migration workflows include the new migration.

The implementation was divided among a ranking/UI agent, a crawler/persistence
agent and an independent review/browser test agent. The main agent owns shared
contracts, integration and final verification. Detailed delivery results are recorded
in the [phase completion note](camping-phase3-report.md). Changes require user
review and separate commit/push approval.
