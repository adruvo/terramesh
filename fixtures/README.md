# Test fixtures

Small real areas used by tests and the benchmark. Rebuild with `tools/make-fixtures.sh`.

| Name | Area (without buffer) | Why |
|---|---|---|
| `old-town` | Bratislava Staré Mesto, `17.100,48.138,17.118,48.150` | dense buildings, complex roofs, tram lines, many junctions |
| `hilly-town` | Banská Štiavnica, `18.885,48.440,18.920,48.465` | steep terrain, roads on slopes, terraces |
| `rural-river` | Strečno, `18.840,49.160,18.890,49.190` | river Váh, forest, railway, castle on a hill |

Each fixture has `<name>.osm.pbf` (clipped with a 300 m buffer) and `<name>.dem.tif` (elevation for the same box).

Sources and licences:
- `*.osm.pbf`: © OpenStreetMap contributors, ODbL 1.0, from the Geofabrik Slovakia extract of 2026-12-05.
- `*.dem.tif`: Copernicus GLO-30 DEM, © DLR e.V. 2010-2014 and © Airbus Defence and Space GmbH 2014-2018 provided under COPERNICUS by the European Union and ESA; all rights reserved. Redistribution is allowed under the Copernicus DEM licence with this notice.
