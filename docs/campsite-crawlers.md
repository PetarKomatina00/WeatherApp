# Official campsite website enrichment

Two separate adapters cover the approved official websites:

- `scripts/campsite_crawlers/dunav.py`: Camp Dunav, WordPress sitemap and
  REST pages, with bounded HTML navigation fallback.
- `scripts/campsite_crawlers/avala.py`: Camping Belgrade Avala, XML sitemap
  and its public HTML pages.

Run from the repository root with Python 3.10+ (standard library only):

```bash
python3 -m scripts.campsite_crawlers --output /tmp/campsite-enrichment.json
python3 -m scripts.campsite_crawlers --site camp_dunav --output /tmp/dunav.json
```

This fetches evidence but does not modify a database. The JSON artifact records
provider identity and a `CampsiteEnrichment` document with source URLs, UTC check
timestamps, facts, published prices and their exact textual evidence. Diagnostic
entries report request counts and inaccessible discovery URLs without response
bodies. Both sites' sitemap endpoints were available during implementation;
Dunav's public WordPress pages endpoint was also available.

After applying backend migrations, use the already configured `DATABASE_URL`
(or PostgreSQL `PGHOST`, `PGPORT`, `PGUSER`, `PGPASSWORD`, `PGDATABASE` environment
variables) to replay an inspected artifact into the intended PostgreSQL database:

```bash
python3 -m scripts.campsite_crawlers --input /tmp/campsite-enrichment.json --apply
```

A live fetch and persistence can also be combined with `--output ... --apply`.
The command is manual; application startup does not crawl either website.
PostgreSQL client `psql` must be installed for `--apply`. The CLI never prints
connection credentials, subprocess database errors, or HTTP response bodies.

## Storage and business rules

`campsite_enrichments` stores one JSONB document per campsite and provider
(`camp_dunav` or `belgrade_avala`). Each document is an independent website source;
existing OSM columns and raw OSM records are preserved. The known OSM identity
resolves the campsite first; if absent, an exact official website host must
identify precisely one existing campsite. No fuzzy name matching occurs.

Persistence also adds a `campsite_sources` row with `source=official_website` and
empty field provenance: the crawler does not claim ownership of canonical OSM
fields. This source prevents JSON catalog synchronization from deleting a
campsite that still has independent official website evidence. Upserts are
transactional, preserve identities and do not change document timestamps when an
identical artifact is replayed. An invalid result or ambiguous identity aborts the
whole batch. Empty extraction never erases prior findings.

The adapters collect explicit contacts, amenities, prices, seasonal dates and
supported services. Absence of a statement remains unknown. A tent pitch price
never proves tent rental, a water connection does not prove drinking water, and
a meal sourced from a local restaurant does not prove an on-site restaurant.
Conflicting published statements are retained with their respective sources for
review; for example Dunav's homepage and services page publish different season
end dates. Published price text and tax/payment terms are retained; the check
date is not proof that a tariff is current. No booking availability is inferred.

## Network limits

The fetcher only accepts HTTPS on the two exact official domains and their `www`
variants, port 443. It verifies `robots.txt` before other requests, obeys disallows
and crawl delay, waits at least one second between requests, allows at most 18
requests per site, bounds responses to 2 MB and limits redirects to the same
site. Sitemap image/video URLs are ignored. Only a small number of relevant HTML
pages are visited; no assets, browser scripts or third-party pages are fetched.
Network or structural changes can make extraction incomplete. Review diagnostics
and exact evidence before relying on newly extracted data.

## Verification

```bash
python3 -m unittest discover -s tests/unit/campsite_crawlers -v
python3 tests/integration/campsite_crawlers/check.py
```

The first suite uses synthetic HTML/XML snippets and no network. The second uses
a disposable Docker PostgreSQL database, applies migrations and tests identity
resolution, literal hostile evidence, idempotency, independent source ownership
and transaction rollback; it never targets an application database.
