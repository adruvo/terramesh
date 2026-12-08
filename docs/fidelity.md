# Fidelity report

How far generated levels are from the real place ([plan-fidelity.md](plan-fidelity.md)). Each
milestone of plan 3 must improve these numbers. Tools in `tools/fidelity/`.

## Provenance (manifest `provenance`, CI snapshot)

| Fixture | Building heights | Trees |
|---|---|---|
| Old town (Bratislava) | 1728 tagged, 1011 default (37 %) | 1243 mapped, 369 modelled, 29 tagged |
| Rural (Kysuce, live canopy) | 7 tagged, 1575 default (99.6 %) | 247,450 measured, 3 mapped |

## Building heights vs lidar (baseline 2026-12-06, version 2.0.0)

Reference: Slovak DMP 2.0 surface model (0.5 m, (c) ÚGKK SR, CC BY 4.0), minus DMR 5.0 terrain
from the GKÚ WCS; 90th percentile of the normalised surface inside each footprint shrunk by 1 m.
`tools/fidelity/heights.py` (`crop`, then `score` with `terramesh inspect` output). The DMP is
only published as one file per lot (Bratislava: LOT08, 7.5 GB), so this runs on a developer
machine, not in CI.

Old town, 1842 building masses:

| Height from | n | Bias | Mean abs error | Median abs error | Within 2 m |
|---|---|---|---|---|---|
| Tags (`height`, `building:levels`) | 1267 | -3.69 m | 4.98 m | 3.97 m | 24.5 % |
| Style default | 575 | -3.21 m | 5.84 m | 5.22 m | 18.3 % |
| All | 1842 | -3.54 m | 5.25 m | 4.29 m | 22.6 % |

Finding: even tagged buildings come out about 3.5 m too low (median generated total 12.8 m,
lidar 90th percentile 18.2 m; flat roofs -4.1 m, hipped -4.5 m, gabled -2.8 m). Old-town storeys
are taller than the style's level height and the roofs are higher than the default pitch.
Target for M20: halve the mean absolute error.

## Trees vs the Vienna tree register (baseline 2026-12-06)

Reference: Vienna Baumkataster (data.wien.gv.at, CC BY 4.0), WFS `ogdwien:BAUMKATOGD`; area
16.350,48.205,16.365,48.215 (Rathauspark, Ring), live data, `terramesh generate --debug`.
`tools/fidelity/trees.py`: register trees matched one to one with the nearest generated tree
within 3 m; height against the middle of the register's height class.

| | Value |
|---|---|
| Register trees in the area | 1856 |
| Generated trees | 8916 (1781 tagged, 2145 mapped, 4990 measured) |
| Register trees found within 3 m | 83.9 % (mean distance 0.43 m) |
| Matched by source | 1129 tagged, 275 mapped, 154 measured |
| Height bias / mean abs error | +0.73 m / 4.20 m |
| Height inside the register class | 36.8 % |

No measured tree stands within 3 m of a mapped one, so there are no doubles; the measured trees
the register lacks are private and park trees outside its scope. Fixed while measuring: a tagged
tree height scaled the model by height / 12 m instead of the model's own height, so tagged trees
came out 10-40 % too low (in class 33.8 % -> 36.8 %). The remaining error is between OSM `height`
and the register; M23 (register adapter, crown width) targets it.

### After M23 (2026-12-06)

| | Baseline | Crowns measured | With the Vienna register |
|---|---|---|---|
| Found within 3 m | 83.9 % | 83.9 % | 100 % |
| Height bias / MAE | +0.73 / 4.20 m | +0.84 / 4.15 m | -0.27 / 1.02 m |
| Height inside class | 36.8 % | 36.4 % | 99.8 % |
| Crown bias / MAE | +1.02 / 3.62 m (model proportions) | -0.01 / 3.56 m | -0.08 / 0.72 m |
| Crown inside class | 28.2 % | 29.4 % | 96.7 % |

The register column is circular (reference = source): it shows the adapter keeps positions and
classes, not independent accuracy. Elsewhere the "crowns measured" column applies. Leaf type
(HRL, 10 m) cannot be scored here: street trees are below its resolution.

## Buildings vs surveyed LoD2 (2026-12-06)

Reference: 3DBAG v20250903 (CC BY 4.0), central Rotterdam 4.470,51.918,4.485,51.926;
`terramesh inspect` output against the cached CityJSON tiles with `tools/fidelity/lod2.py`
(3DBAG footprint centroid inside an OSM building; height = roof top above ground).

| OSM-only level | Value |
|---|---|
| Matched buildings | 1497 |
| Height bias / MAE | -2.61 m / 5.45 m |
| Height within 2 m | 27.7 % |
| Roof type (flat or pitched) agreement | 71.6 % (pitched: 3DBAG 80.4 %, generated 87.1 %) |

With `--buildings surveyed` (the default since M21) the matched buildings are the 3DBAG shapes
themselves: 493 of 540 in the level area (Munich 1034 of 2077: block outlines in OSM cover
several surveyed parcels, Zurich 1243 of 1325). Footprint offsets after the projection were
1 mm (NL), 8 cm (BY) and 12 cm (CH).

## Roof colour vs orthophoto (baseline 2026-12-06)

Reference: basemap.at orthophoto, zoom 19 (about 0.3 m, CC BY 4.0); same Vienna area.
`tools/fidelity/roofs.py` with `terramesh inspect` output (`roof_colour`): per building mass the
median of the brighter half of the orthophoto pixels inside the footprint shrunk by 1.5 m,
compared with the generated base colour as CIE76 delta E. Only derived numbers are kept, no
imagery. Caveat: the orthophoto includes sun and exposure, so a small difference remains even
for a perfect colour; the number is for comparing versions.

| | Value |
|---|---|
| Building masses | 1590 (806 tiles) |
| Delta E median / mean | 27.9 / 27.8 |
| Within delta E 10 | 8.3 % |
| Lightness bias (generated - photo) | -13.8 |
| Flat / gabled / hipped roofs, median delta E | 11.8 / 31.4 / 31.7 |

Finding: flat roofs are close; pitched roofs use the red tile palette, while Vienna's inner
districts are mostly grey and dark (metal, slate, weathered tiles). M22 replaces the palette with
the photo colour where an open orthophoto exists.

![Vienna, Godot](screenshots/m19-vienna-godot.png)
![Vienna, Blender](screenshots/m19-vienna-blender.png)

## M20: building heights (2026-12-06, ADR 0021)

| Old town | Mean abs error | Within 2 m | Default heights |
|---|---|---|---|
| M19 baseline | 5.25 m | 22.6 % | 1011 |
| New defaults (3.2 m storey, 1.5 m extra) | 4.55 m | 29.8 % | 1011 |
| `--surface-model` with the DMP 2.0 file (same data as the reference) | 0.35 m | 93.5 % | 11 of 1842 compared |

With the fixture's GLO-30 terrain as `--dem` the ring ground estimate keeps the error at 0.82 m.

![Old town with lidar heights, Godot](screenshots/m20-old-town-lidar-godot.png)
![Old town with lidar heights, Blender](screenshots/m20-old-town-lidar-blender.png)

## M22: roof colours from orthophotos (2026-12-06, ADR 0022)

Delta E median against the orthophoto at zoom 19, masses inside the area (`roofs.py` with a bbox):

| Area | Source | Defaults | Photo colours | Within delta E 10 |
|---|---|---|---|---|
| Vienna (Ring) | basemap.at | 27.2 | 1.2 | 9.6 % -> 98.9 % |
| Brno centre | ČÚZK | 33.1 | 1.0 | 3.3 % -> 98.7 % |
| Bratislava old town | ZBGIS | 37.2 | 1.4 | 0.4 % -> 97.5 % |

Input and reference are the same photo (zoom 18 and 19): this checks the method. Coverage
89-98 % of masses; small parts keep the palette.

![Vienna with photo roof colours, Godot](screenshots/m22-vienna-godot.png)
![Bratislava with photo roof colours and lidar heights, Godot](screenshots/m22-old-town-godot.png)
![Bratislava, Blender](screenshots/m22-old-town-blender.png)

## M27b: predicted field boundaries (2026-12-06, ADR 0029)

Fields of The World predictions against INVEKOS parcels, 16.48,47.99,16.52,48.02
(`tools/fidelity/fields.py`, 2 m raster): area recall 66.4 %, area precision 98.8 %, 34.5 % of
parcels of 0.5 ha or more matched with IoU >= 0.5 (33.1 % merged with neighbours). OSM alone:
no field borders.

![Iowa farmland: OSM only (left) and with predicted field boundaries (right), Blender](screenshots/m27b-fields-osm-vs-ftw-blender.jpg)
![Ames, Iowa, Godot](screenshots/m27b-iowa-godot.png)
![Kolín, Czech Republic, Godot](screenshots/m27b-kolin-godot.png)
![Kolín, Czech Republic, Blender](screenshots/m27b-kolin-blender.png)

## M28: building heights from downloaded surface models (2026-12-06, ADR 0030)

Cologne old town against NRW LoD2 (independent of the DOM raster), 2496 buildings
(`tools/fidelity/heights_citygml.py`):

| Heights from | Bias | Mean abs error | Within 2 m |
|---|---|---|---|
| OSM tags and defaults | -1.93 m | 4.83 m | 30.1 % |
| DOM1 NRW, downloaded per area | 0.09 m | 1.75 m | 79.0 % (measured masses: 84.0 %) |

With footprints up to 60 m2 measured too (0.5 m shrink, 4 samples): 80.6 % within 2 m.

Ostrava against the city's 3D building model LOD 2.3, 2384 buildings
(`tools/fidelity/heights_shp.py`):

| Heights from | Bias | Mean abs error | Within 2 m |
|---|---|---|---|
| OSM tags and defaults | 0.85 m | 3.26 m | 45.4 % |
| DMP 1G (ČÚZK), downloaded per area | -0.04 m | 1.38 m | 79.4 % (measured masses: 89.1 %) |

Zurich against our swissBUILDINGS3D heights. Before 2026-12-07 these were about 3 m too
tall (ground surfaces below the terrain, ADR 0030); after standing them on swissALTI3D:

| Area | Buildings | Lidar bias before | after | Within 2 m before | after |
|---|---|---|---|---|---|
| Old town | 1526 | -3.21 m | -0.61 m | 9.2 % | 68.4 % |
| Zurich-West | 278 | -0.81 m | +0.45 m | 27.3 % | 58.6 % |

![Zurich old town with LoD2 on swissALTI3D terrain, Godot](screenshots/m28-zuerich-godot.png)

Vienna against OSM `height` tags (no independent 3D reference reachable, ADR 0030):

| Area | Buildings | Median | Mean abs error | Within 2 m |
|---|---|---|---|---|
| Innere Stadt | 883 | -0.12 m | 2.46 m | 74.0 % |
| Favoriten | 479 | +0.56 m | 2.93 m | 46.8 % |

![Vienna with BEV ALS DSM heights, Godot](screenshots/m28-wien-godot.png)
![Vienna with BEV ALS DSM heights, Blender](screenshots/m28-wien-blender.png)
![Ostrava with measured heights, Godot](screenshots/m28-ostrava-godot.png)
![Ostrava with measured heights, Blender](screenshots/m28-ostrava-blender.png)
![Cologne with measured heights, Blender](screenshots/m28-koeln-blender.png)
![Cologne with measured heights, Godot](screenshots/m28-koeln-godot.png)

## M29: LoD2 in more regions (2026-12-07)

Share of OSM buildings in the area that get surveyed LoD2 geometry (`lod2` flag in
debug/map.geojson), footprint shift from the matched pairs, after splitting BuildingParts:

| Area | State | OSM buildings | With LoD2 | Shift |
|---|---|---|---|---|
| Stuttgart (9.172,48.773,9.184,48.780) | Baden-Württemberg | 733 | 86.9 % | 6.7 cm |
| Mainz (8.265,49.995,8.277,50.002) | Rhineland-Palatinate | 1170 | 86.4 % | 8.5 cm |
| Potsdam (13.055,52.395,13.067,52.402) | Brandenburg | 702 | 83.3 % | 0.5 cm |
| Cologne old town (6.950,50.935,6.965,50.945) | NRW | 1410 | 83.0 % | 3.5 cm |
| Schwerin (11.410,53.625,11.422,53.632) | Mecklenburg-Vorpommern | 835 | 79.9 % | 7.2 cm |
| Dortmund centre (7.455,51.510,7.470,51.520) | NRW | 1138 | 75.6 % | 2.4 cm |
| Hanover (9.732,52.370,9.744,52.377) | Lower Saxony | 768 | 68.6 % | 10.8 cm |
| Berlin Mitte (13.400,52.515,13.412,52.522) | Berlin | 162 | 54.9 % | 2.7 cm |
| Dresden old town (13.735,51.048,13.747,51.055) | Saxony | 242 | 33.5 % | 0.7 cm |

![Stuttgart with Baden-Württemberg LoD2, Blender](screenshots/m29-stuttgart-blender.png)
![Stuttgart with Baden-Württemberg LoD2, Godot](screenshots/m29-stuttgart-godot.png)
![Cologne with NRW LoD2, Godot](screenshots/m29-koeln-lod2-godot.png)
![Cologne with NRW LoD2, Blender](screenshots/m29-koeln-lod2-blender.png)

## M30: field parcels across Europe (2026-12-07, ADR 0031)

Parcels from the harmonized farm registers over a 2.5 x 1.6 km area each: Trnava (SK) 30,
Kolín (CZ) 31, Flevoland (NL) 109, central Jutland (DK) 29, Skåne (SE) 65, Upper Bavaria 105.

![Trnava fields from the Slovak LPIS, Godot](screenshots/m30-trnava-godot.png)

## M31: ground colour from orthophotos (2026-12-08, ADR 0032)

| Area | Fields | Areas | Median delta E of the old colours |
|---|---|---|---|
| Trnava (SK) | 17 | 5 | 30.8 |
| Kolín (CZ) | 20 | 38 | 29.1 |
| Flevoland (NL) | 64 | 41 | 34.9 |

The spring photos show bare soil and young winter crops, which the levels now show too.

![Trnava, measured ground colours, Godot](screenshots/m31-trnava-godot.png)
![Flevoland, measured ground colours, Godot](screenshots/m31-flevoland-godot.png)

