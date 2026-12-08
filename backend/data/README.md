# Serbian city and municipal-seat catalog

`serbian-cities.json` is an offline snapshot of 164 GeoNames records from
[RS.zip](https://download.geonames.org/export/dump/RS.zip), retrieved December 8, 2026.
It replaces the original 27 hand-selected locations. Included feature codes are
PPLC (capital) and PPLA/PPLA2/PPLA3/PPLA4 (administrative seats). Ordinary villages,
hamlets, historical places and city subdivisions without a seat classification
are not included. Kostolac (789210) and Sevojno (3190947) are explicitly
retained as municipal seats although their source feature code is PPL. This is the source's city/administrative-seat coverage, not a
claim of independent reconciliation with every current legal municipal register.

Names/coordinates come from GeoNames; prior public API city identifiers and Serbian
names are preserved. Knjaževac's display spelling is localized. GeoNames object
12750082 (Pirot central square) is excluded as a duplicate POI of Pirot's actual
city center 787050. City-center coordinates are representative points, not borders.
Each entry retains its source ID and feature code for traceability.

© GeoNames contributors. Data is licensed under
[Creative Commons Attribution 4.0](https://creativecommons.org/licenses/by/4.0/).
See [GeoNames dump documentation](https://download.geonames.org/export/dump/readme.txt).
Visible attribution is included in the map attribution control. No runtime GeoNames
account, network request or API key is needed.

Regenerate from a downloaded source archive:

```sh
python3 scripts/build_camping_cities.py /path/to/RS.zip
```

Review catalog changes before committing. The generator fails if a legacy city
cannot be resolved by source names/aliases. Source quality and classification may
change; keep the source IDs, license attribution and local correction rules.
