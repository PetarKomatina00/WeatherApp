# Campsite catalog: phase 1

## Scope and storage

The approved first slice adds six tables through the additive Diesel migration
`2026-12-08-120000_create_campsite_catalog`:

- `campsites`: UUID, name, location, website, description and timestamps.
- `campsite_amenities`: one row per campsite; nullable booleans.
- `campsite_rentals`: one row per equipment type and campsite.
- `campsite_contacts`: multiple typed contacts, unique within each campsite.
- `campsite_prices`: source description plus optional amount, currency, unit and validity dates.
- `campsite_sources`: external identity, attribution URL, observation time and field provenance.

Foreign keys prevent orphan records. Deletions do not cascade. The importer uses
parameterized SQL through the existing Diesel dependency. The generated-style
Diesel schema is included for future application queries; this phase adds no HTTP API.
No new service, dependency, PostGIS extension or runtime credential is required.
`default-run = "backend"` preserves existing `cargo run` commands after adding a second binary.

## Import

Build from the repository root:

```sh
cargo build --locked -p backend --bin import_campsites
```

Fetch and validate without connecting to PostgreSQL:

```sh
target/debug/import_campsites --output /tmp/serbia-campsites.json
```

An alternative public endpoint is explicitly supported:

```sh
target/debug/import_campsites --endpoint https://overpass.kumi.systems/api/interpreter --output /tmp/serbia-campsites.json
```

The fixed query selects `tourism=camp_site` inside the OSM Serbia administrative
area (`ISO3166-1=RS`, `admin_level=2`). Names and finite valid coordinates are required.
Ways and relations use Overpass center coordinates, which are representative points,
not guaranteed entrances or points within complex polygons.
Explicit `backcountry=yes`, `informal=yes`, `access=no` and `camp_site=basic/wild`
records are excluded. Remaining records are source-listed campsite candidates,
not independently verified businesses. OSM cannot guarantee developed facilities,
current operation, legal registration or complete coverage. Missing names are skipped.

Mapping: `addr:city`, `addr:state`, `description`, `website`/`contact:website`;
`toilets`, `shower`, `parking`, `electricity`, `refrigerator`, `drinking_water`,
`pets` map explicit yes/designated/permissive to true and no to false.
`internet_access=wlan` confirms Wi-Fi; `no` confirms absence; other values are unknown.
URLs must be HTTP(S), have a host and no embedded credentials; they are stored, never fetched.
Unknown tags/values do not create confirmed facts. The import intentionally leaves
rental, contact and price tables empty until dedicated extraction rules are introduced.

Offline input must be an unmodified response from the fixed Serbia query. It is
an operator tool, not a public upload endpoint: offline files do not independently
prove national boundaries. Synthetic fixtures are only for tests, never seed data.

```sh
target/debug/import_campsites --input /tmp/serbia-campsites.json --dry-run
```

Only `--apply` writes. Set `DATABASE_URL` privately in the process environment.
Apply the additive migration using the project's existing Diesel migration tooling
only to the intended database, then run:

```sh
target/debug/import_campsites --input /tmp/serbia-campsites.json --apply
```

Production storage has no published host port. Do not expose it for this command.
For container execution, use the existing development backend image with the source
mounted and invoke `cargo run --bin import_campsites -- ...` inside its network.
The production runtime image intentionally contains only the backend server, not
this administrative binary. Do not recreate the normal stack just to test import.

## Update semantics

A transaction-level PostgreSQL advisory lock serializes importer runs. External
identity is `(openstreetmap, node/ID|way/ID|relation/ID)`. Existing internal UUIDs
survive repeated imports. All records commit together; partial/error Overpass
responses and malformed JSON are rejected before connection. Responses are capped
at 20 MiB; HTTP timeout is 90 seconds, connection timeout 10 seconds, with up to
three attempts for transport failures, HTTP 429 and server errors.

Missing values never erase known facts. Explicit source changes can replace prior
OSM values. A non-OSM source declaring ownership of a field blocks overwriting
that non-null field. `field_provenance` records source observations; multiple sources
may disagree. Future enrichment must implement source selection consistently.
`checked_at` tracks the last import observation; it does not prove when OSM changed
or when someone checked the physical campsite. `updated_at` changes for basic-data
changes; amenity observation times are in field provenance.

Absent source records are not deleted. Exact case-insensitive names within 0.01
degrees in each coordinate are reported as possible duplicate pairs, never merged.
This heuristic can miss duplicates and is not a distance measurement. Counts of
new/updated/unchanged refer to core campsite and amenity values, excluding observation
timestamps. Unrecognized values and skipped records receive aggregate reporting.

## Attribution

Data: © OpenStreetMap contributors, available under the
[Open Database License (ODbL)](https://www.openstreetmap.org/copyright).
Keep attribution with exported catalogs and display it when showing OSM-derived
camp data. Public distribution of an adapted database must follow applicable ODbL
share-alike requirements. See the [OSMF attribution guidelines](https://osmfoundation.org/wiki/Attribution_Guidelines).
Source URLs are persisted for every imported campsite. Do not claim OSM endorses
this application.

## Verification and handoff

```sh
cargo test --locked -p backend --bin import_campsites --offline
python3 scripts/check_campsite_catalog.py
cargo check --locked -p backend --offline
```

The Python integration check creates a unique disposable PostgreSQL 17 container,
uses dummy credentials and a random loopback port, and removes it in `finally`.
It verifies migration, dry-run, repeated import, null preservation, explicit updates,
source priority and transaction rollback using a synthetic fixture.
No existing application database is used. No down migration is run automatically.

December 8, 2026: initial focused unit and isolated database checks passed.
Live retrieval from overpass-api.de failed with HTTP 406; the alternative Kumi
endpoint returned an HTML runtime error. Neither response was accepted as seed data.
Real-data coverage and initial real import remain unverified until a public
Overpass endpoint returns a valid response. No production database, commit or push
was performed. Next step: review changes and repeat live dry-run, followed by an
isolated real-data import before applying to any existing database.
