# Campsite filtering, ranking and official website evidence

Phase 3 adds deterministic recommendations; weather scoring and AI comparison
remain outside this slice. Published campsite information does not confirm pitch
availability, equipment stock or current prices. Contact the campsite to confirm.

## Search rules

Searching requires the existing verified `User` guard. Anonymous or unverified
requests receive JSON HTTP 401 before a catalog connection is acquired. The
frontend opens the existing Auth0 login modal and displays no campsite results.
The city catalog and form remain public; authenticated filtering rules are unchanged.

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
Exclusions apply to the entire matched duplicate group, so another OSM
representation cannot bypass an explicit exclusion. Placeholder phone values
without digits are discarded and never establish duplicate identity.
A basic campsite alone or absent access tag does not prove a prohibition.

Full matches sort by distance. Approximate matches sort by the number of confirmed
selected conditions, then distance, then stable ID. The score/max_score fields
represent confirmed/selected condition counts, not preferred points. Only the
nearest full match with at least one requested condition is recommended.
With no selections there is no preference-based recommendation.

Original OSM values remain in storage. Website facts are independent evidence;
missing fields stay unknown. Contradictory explicit evidence must not become a
confirmed match. No probability or AI-generated fact is used to fill missing data.
Duplicate consolidation retains independent website evidence and social links.
Conflicting amenity evidence remains unknown through subsequent ranking passes.

## Website data and presentation

Official websites take priority over social profiles. Instagram and Facebook URLs
from website fields or dedicated OSM contact tags are classified separately;
bare profile handles are supported. A social-only campsite explicitly states that
no official website is listed. Its primary action opens Instagram, then Facebook
when Instagram is absent. Additional profiles appear in the details modal.

Separate adapters inspect the official Camp Dunav and Camping Belgrade Avala sites.
Each stored fact and price retains its source URL, retrieval time and evidence text.
The separate `campsite_enrichments` table stores the structured document per campsite
and provider. An official website source identity protects independent evidence
when the OSM snapshot is synchronized. The crawler does not replace original OSM
columns or run during a search request.

Cards keep website data behind a details button. A centered modal displays only
the selected campsite's website facts, prices, source links and retrieval dates.
It has independent scrolling, X/Escape dismissal, keyboard focus containment and
focus restoration, preserving compact result cards.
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
