# Combined campsite search and weather

Status: option 1 selected; implementation and verification completed, awaiting user review. Requested December 9, 2026.

## Requested behavior

- One primary **Pronađi kampove** action searches using the selected parameters
  and automatically retrieves forecasts for the resulting campsite locations.
- Remove the per-card **Prognoza za boravak** fetch action. Preserve the protected
  forecast backend endpoint as an internal step; removing the button does not
  require deleting the endpoint or duplicating its provider/persistence logic.
- Search and forecasts remain authenticated through the existing User guard.
  Guests see the existing login modal and receive no campsite results.
- Results may appear before forecasts finish. Each card has an explicit weather
  state and rain/thunderstorm/snow icons accompanied by readable labels.
- Icons summarize explicit phenomena within available forecast slots intersecting
  the selected stay. They are forecast indications, not official hazard alerts.
- One **Vremenska prognoza** display button above results opens a centered modal.
  Opening, changing day or selecting an already-loaded campsite does not initiate
  another provider fetch. A deliberate retry may fetch after a failure.
- The modal includes a campsite selector, local dates, daily/three-hour interactive
  presentation, retrieval time, actual coverage and X in the upper right.
- Preserve each campsite's own forecast; never label a city-wide forecast as
  weather at every campsite in a radius of up to 200 km.
- Uncovered stay dates explicitly say **Prognoza još nije dostupna**. Partial
  boundary days are identified; absent forecast is not interpreted as good weather.
- Five rolling forecast days can intersect six calendar dates. Departure is
  exclusive. Use actual forecast timestamps and Europe/Belgrade timezone/DST.

## Problems and solutions to retain

| Problem | Solution | Acceptance evidence |
| --- | --- | --- |
| Provider latency blocks all results | Search first, display cards, progressively fill weather | Delayed provider still allows result display |
| One weather request fails | Keep campsites and successful forecasts; scoped friendly error/retry | Mixed success and failure fixture |
| Many campsites exhaust provider quota | Reuse fresh snapshots, bound parallelism, enforce a shared backend request budget; queue all results with progress | Counted requests and deterministic budget test |
| Concurrent users request the same campsite | Shared in-flight deduplication and cache; per-browser control alone is insufficient across backend replicas | Multiple simultaneous requests cause one fetch for the same cache identity |
| Repeated search clicks | Disable duplicate search submission while it runs; reuse completed/in-flight forecasts | Double-click test |
| Search parameters change during fetch | Abort obsolete browser work, tag each search generation, ignore stale replies; do not assume abort undoes provider work | Out-of-order response test |
| Ranking changes while weather arrives | Keep amenity matching/ranking unchanged in this slice; weather is descriptive | Stable card order and matching counters |
| Coverage looks complete when it is not | Explicit available/partial/unavailable states; future missing dates stay unknown | Ten-day stay plus midnight/DST tests |
| A clean forecast is mistaken for guaranteed safety | Show provenance, retrieval time and limited coverage; do not claim absence of risk | UI text and accessible state assertions |
| Multiple locations are confused | Show selected campsite name/location in the modal; card icons derive from its own snapshot | Two campsites with different fixtures |
| Weather icons lose meaning/accessibility | Pair icons with labels; distinguish loading/failure/unknown from no phenomena in available slots | Keyboard/screen-reader text and mobile checks |
| Long modal cannot be closed/accessed | Existing dialog pattern: X, Escape, scroll, focus containment and restoration | Keyboard and 320px browser test |

Fresh PostgreSQL snapshots currently have a 15-minute reuse policy. Distributed
in-flight deduplication and a forecast-only rolling request budget now use Redis.
The existing current-weather city endpoint is outside this forecast budget;
account-wide coordination across both products remains in the separate quota backlog.
Provider rate/budget settings must reflect the actual account allowance; do not
assume browser concurrency alone enforces a provider-wide limit.

## Small delivery steps

Each completed step should be verified before starting its dependent step. Keep
commits focused; commit/push requires the user's authorization. Previous Git
execution was declined, and existing uncommitted application changes must remain.

1. [x] Record requirements, problems and solutions in this TODO folder.
2. [x] Obtain the user's choice from the three prepared mockups. The PNGs and
   interactive HTML are ready for review. No application UI replacement before
   this decision; the standalone proposal HTML was not browser-verified.
   The production daily-card implementation has its own browser checks.
3. [x] Add explicit frontend per-search/per-campsite forecast state and connect
   search completion to automatic forecast orchestration. Use the existing
   authenticated endpoints; no second user fetch action.
4. [x] Add bounded frontend scheduling. Queue every result location progressively;
   agree pagination if result volume calls for it rather than silently skipping
   campsites. Test that request count/concurrency stays within configured bounds.
5. [x] Reuse fresh snapshots and add shared in-flight deduplication. Simultaneous
   identical requests across replicas should cause one provider call.
6. [x] Add shared forecast request budgeting (30/minute by default). Check multi-user/multi-instance usage
   against configured account limits and define friendly retry/deferred states.
7. [x] Verify stale response rejection, cancellation and scoped failure/retry.
   One failing forecast must not discard campsite results or other forecasts.
8. [x] Replace card fetch buttons with compact labeled rain/thunderstorm/snow
   badges and loading/unknown/error states derived only from stay-covered slots.
9. [x] Implement the chosen modal above result cards with campsite/day selection,
   actual weather values, inaccessible-date explanations and accessible closing.
10. [x] Verify the integrated flow and present for review. Cover guest/login,
   real authenticated backend behavior with controlled provider data, long stays,
   partial boundaries, mixed failures, re-search, keyboard and mobile. Distinguish
   fixture tests from any live provider/Auth0 checks.

## Presentation choices

1. **Daily strip and selected-day details** (recommended): campsite selector,
   horizontally scrollable days, selected day summary and three-hour details.
2. **Stay calendar**: ten-day/two-week grid with weather icons and grey unavailable
   dates; selecting a date opens its detail panel.
3. **Weather timeline**: temperature/rain visualization for available intervals,
   clickable markers and a separate full-stay coverage strip. No interpolation
   across missing data or unsupported dates.

All three include the same per-card badges, upper results button, selected
campsite and upper-right X. The preview HTML is interactive but uses fictional
data and makes no external requests. It is not production implementation.

## Next step

User reviews the implemented option 1. Review evidence is recorded in
`docs/camping-forecast.md`. Commit/push remains subject to authorization.
Application warnings and a bounded one-hour stale fallback are implemented in the
next approved slice; verification is recorded in `docs/camping-forecast.md`.
Snapshot cleanup and Redis caching were separately approved and implemented;
see `docs/forecast-retention.md` and `docs/forecast-redis-cache.md`.
Weather-based ranking remains a separate proposal.
