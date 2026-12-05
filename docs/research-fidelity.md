# Research for the fidelity plan (2026-12-06)

Input for [plan-fidelity.md](plan-fidelity.md). Goal of the owner: the generated level should match the real place with minimal differences. Three research passes (buildings, imagery, trees and land) plus the items earlier milestones deferred. Claims carry their source; lines marked "unverified" must be checked before use.

## 1. Deferred in M11-M18 (from the ADRs)

| From | Item |
|---|---|
| ADR 0015 | crown width (all crowns scale with height); conifer/broadleaf only from OSM forest `leaf_type` |
| ADR 0016 | cornices; chimneys and dormers (only with data); flat rule for large courtyard blocks; glass curtain walls from `building:material=glass` |
| ADR 0017 | lane lines from `lanes:forward/backward`, stop lines, turn arrows from `turn:lanes`, raised kerbs; dual carriageway merge; junction review cases #29, #43; tunnel portals; power lines; bus stops |
| ADR 0018 | coastline broken inside the area; no depth tint, transparency or shore |
| ADR 0019 | meshopt/draco, LOD siblings, KTX2 |
| M18 | Unity and Unreal not verified (owner: not now) |

## 2. Buildings: real heights and roofs

| Source | What | Licence | Access |
|---|---|---|---|
| Overture buildings | `height`, `num_floors`, `roof_shape`, `roof_height`, `roof_direction`; from OSM, Esri, Spain IGN, Microsoft/Google ML (https://docs.overturemaps.org/schema/reference/buildings/building/) | ODbL (same as OSM) | GeoParquet on S3/Azure with a `bbox` column for range reads; European height coverage unverified |
| National DSM (nDSM = DSM - DTM) | SK DMR/DMP 1 m (CC BY 4.0, per sheet and WCS, https://www.skgeodesy.sk/geoportal-en/zbgis/als); CZ DMP 1G (CC BY 4.0); FR LiDAR HD MNS/MNH 0.5 m (Etalab 2.0); AT BEV DSM 1 m (licence unverified); DK DHM (account unverified) | as listed | per sheet / WCS |
| LoD2 roof models | NL 3DBAG (CC BY 4.0, bbox API, https://docs.3dbag.nl/en/); CH swissBUILDINGS3D 3.0 (open with credit); DE: every state, one national CityGML profile (dl-de/by-2.0 mostly, BY CC BY 4.0, BE dl-de/zero; https://zenodo.org/records/11845992/files/sources.csv); Wien (licence possibly CC BY-SA, check) | as listed | tiles of tens to hundreds of MB; cache |
| EUBUCCO v0.2 | heights for all EU buildings, 43 % measured, rest ML, `height_source` field | ODbL (Abruzzo NC, Prague BY-SA: exclude) | Parquet per NUTS region |
| Excluded | GlobalBuildingAtlas (CC BY-NC), Google 2.5D (no Europe), GHSL Built-H (100 m) | | |

No open LoD2 for SK or CZ: there, height from the nDSM and roof slope/ridge fitted to it.

## 3. Real colours from orthophotos

Open with attribution, anonymous, Web Mercator tiles: AT basemap.at (CC BY 4.0), CZ ČÚZK (CC BY 4.0 since 2023), CH SWISSIMAGE (free geodata, credit), NL PDOK (CC BY 4.0), FR IGN BD ORTHO (Etalab 2.0), ES PNOA (CC BY 4.0), DE states NRW/Hessen/Berlin (dl-de/zero), Bayern (CC BY 4.0), RLP/Saarland/Sachsen/Brandenburg/Thüringen (dl-de/by). SK ZBGIS ortho is CC BY 4.0 but served only in S-JTSK (EPSG:5514), so it needs that projection. Skip: Poland, Hungary, Italy (licence unclear or paid), Denmark (token), EOX cloudless after 2017 (NC). Global fallback for ground only: ESA WorldCover 2021 Sentinel-2 composite COGs (CC BY 4.0, 10 m). Sources: https://basemap.at/en , https://www.cuzk.gov.cz/Predpisy/Podminky-poskytovani-prostor-dat-a-sitovych-sluzeb/Podminky-poskytovani-prostorovych-dat-CUZK.aspx , https://docs.geo.admin.ch/visualize-data/xyz.html , https://www.skgeodesy.sk/geoportal-en/services/web-map-services/wmts/wmts-zbgis , https://registry.opendata.aws/esa-worldcover-vito-composites/

Method (estimate): z18 tiles only over footprints, pitches, parking and roads (about 15 % of all tiles); roof colour = median of the brighter half of the pixels in the footprint shrunk by 1-2 m (lean and shadows); per-source gain fitted on grass and asphalt against WorldCover; the export stores colours, never imagery.

## 4. Trees and land

| Source | What | Licence | Access |
|---|---|---|---|
| CLMS HRL Dominant Leaf Type 2024 | broadleaf / conifer, 10 m, yearly | Copernicus free and open, attribution | COG on CDSE S3, free account needed (https://stac.dataspace.copernicus.eu/v1/collections/clms_vlcc_dominant-leaf-type_europe_10m_yearly_v1) |
| ForestPaths tree genus map 2020 | Larix, Picea, Pinus, Fagus, Quercus, other, 10 m | CC BY 4.0 | anonymous Zenodo COGs (https://zenodo.org/records/13341104), early access |
| City tree registers | Vienna (CC BY 4.0, species, height and crown class), Berlin (dl-de/zero), Paris (ODbL), Barcelona (CC BY 4.0), NYC; Bratislava licence unverified | as listed | WFS / APIs |
| Crown width | region growing from each detected treetop on the canopy model already loaded (Dalponte 2016), clamped by allometry (https://r-lidar.github.io/lidRbook/itd-its.html) | own code | no download |
| fiboa field parcels | real field borders and crop types; CC0 CZ/DK/NL/SE, CC BY AT/FI/IE/LV/most ES, dl-de/by DE (https://fiboa.org/data) | as listed | GeoParquet |
| CLMS Small Woody Features 2021 | hedgerows and tree lines, 5 m | Copernicus | login, later |
| Excluded | Mapillary detections (terms forbid this use), road marking datasets (none in Europe: generate from OSM tags) | | |

## 5. Measuring fidelity

"Minimal differences" needs numbers. Reference data that is independent of our inputs: national nDSM for building heights and roof shapes, orthophotos for roof and ground colour, city tree registers for tree positions and heights, LoD2 models for roof shapes. A fidelity report per fixture turns each into an error metric that every later milestone must improve.
