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
A follow-up additive migration, `2026-12-08-130000_preserve_all_campsite_records`,
permits unnamed records and adds nullable JSONB `raw_element` to source rows.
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
area (`ISO3166-1=RS`, `admin_level=2`). Names are optional; finite valid coordinates are required.
Ways and relations use Overpass center coordinates, which are representative points,
not guaranteed entrances or points within complex polygons.
All source-listed campsite objects are retained, including `backcountry=yes`,
`informal=yes`, `access=no` and `camp_site=basic/wild` objects. These labels are
preserved in `campsite_sources.raw_element` for future recommendation filtering.
Storage does not establish suitability or public access. OSM cannot guarantee developed facilities,
current operation, legal registration or complete coverage. Missing names are stored as SQL NULL, without invented names.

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
Source URLs and complete original OSM elements are persisted for every imported campsite.
Contact, rental and price tags are preserved in raw data even where dedicated
normalization is not yet implemented. Do not claim OSM endorses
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

## Phase 1 completion — December 8, 2026

The user approved retaining all source objects, including unnamed and previously
excluded campsites. Original export: `tmp/serbia-campsites.json` (127 objects), SHA-256:
`8debfbb0555064da100837e5303e7c0efd44d84ae72034690f6895faa464f2c2`.
The file is unchanged. No derived or filtered JSON exports are maintained.

```sh
python3 scripts/check_campsite_catalog.py --input tmp/serbia-campsites.json
```

Verified both in an isolated PostgreSQL 17 database and in the existing
`weatherapp-postgres-1` / `weather_app_db` database:

- Both catalog migrations applied successfully.
- First import: 127 new source objects, zero skipped; 37 names are SQL NULL.
- Repeat import: zero new, zero updated, 127 unchanged.
- Complete raw source objects round-trip without loss of fields or unknown tags.
- Original UUIDs, source identities and campsite values remain stable on repeat.
- In the isolated test, an empty subsequent response does not delete records.
- Existing application audit-log count is unchanged after migration and import.
- Contacts, rentals and prices remain in raw source data; their dedicated tables
  are empty until extraction rules are implemented.

Two possible duplicate pairs remain intentionally separate:
`node/9022858017` / `way/974379155` (Kamp Kovčica), and
`node/11202169308` / `way/1526695453` (Kamp KAZALO).
The 127 count represents OSM source objects, not verified unique businesses.

Focused importer unit tests, synthetic integration checks, real-export integration
checks, backend cargo check, Python syntax and Git whitespace checks passed.
Existing compiler warnings remain. Live Overpass connectivity remains unverified:
the main endpoint returned HTTP 406 and Kumi returned an HTML runtime error;
the user obtained the valid export through Overpass Turbo.

The existing PostgreSQL container was started for the approved import and remains
running; other application services were not started or recreated. A pre-migration
logical backup was saved privately at
`/tmp/weatherapp-pre-catalog-w9m_vb4k/database.dump` (temporary local storage,
not committed, not a long-term backup). Temporary test containers were removed.

Phase 1 catalog persistence is complete for review. Next slice: city selection,
map radius and backend geographic search. Catalog inclusion must not automatically
imply that a site meets the product's developed-campsite requirements; future
filtering must consider the retained source labels and unknown facts.
