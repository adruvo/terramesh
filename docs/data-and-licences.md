# Data and licences

## The code

Terramesh is dual licensed under MIT or Apache-2.0, at your option ([LICENSE-MIT](../LICENSE-MIT),
[LICENSE-APACHE](../LICENSE-APACHE)). No GPL or LGPL code is used; Rust dependencies are checked
with `cargo deny check licenses` in CI. Bundled assets are CC0 only.

## Your generated levels

A level is a derived work of the data it was made from. Every export writes `CREDITS.txt` and
fills `asset.copyright` in each GLB with the sources actually used. Ship that text with your game
(credits screen or about box).

| Source | Licence | Attribution |
|---|---|---|
| OpenStreetMap (via Geofabrik extracts or your Overpass) | ODbL 1.0 | © OpenStreetMap contributors |
| Mapterhorn terrain tiles (default elevation) | per source: national terrain models under CC BY 4.0, Datenlizenz Deutschland, OGD, Licence Ouverte, CC0 and others; GLO-30 elsewhere | The sources of the area, taken from Mapterhorn's coverage index (name, producer, licence, link) |
| Meta / WRI Canopy Height Map v2 (tree positions and heights) | CC BY 4.0 | Meta and World Resources Institute (WRI) - 2026. Version 2 High Resolution Canopy Height Maps (CHMv2). Source imagery for CHM © 2016 Vantor |
| ESA WorldCover 10 m 2021 (ground where OSM maps nothing) | CC BY 4.0 | © ESA WorldCover project 2021 / Contains modified Copernicus Sentinel data (2021) processed by ESA WorldCover consortium |
| Orthophotos (roof colours only, ADR 0022): ZBGIS (SK), ČÚZK (CZ), basemap.at (AT), PDOK (NL), PNOA (ES) | CC BY 4.0 | Per source in `CREDITS.txt`, e.g. "© GKÚ Bratislava, ÚGKK SR, CC BY 4.0", "Datenquelle: basemap.at" |
| Orthophotos: SWISSIMAGE (CH), BD ORTHO (FR) | swisstopo open geodata, Licence Ouverte 2.0 | "© swisstopo", "© IGN, BD ORTHO" |
| Copernicus HRL Dominant Leaf Type 2024 (leaf type of measured trees, only with CDSE keys, ADR 0023) | Copernicus Land Monitoring Service data policy: free, full and open, attribution | Copernicus Land Monitoring Service, High Resolution Layer Dominant Leaf Type 2024 (European Union, EEA) |
| City tree registers (ADR 0023): Vienna Baumkataster | CC BY 4.0 | "Stadt Wien - data.wien.gv.at, Baumkataster (CC BY 4.0)" |
| LoD2 buildings (ADR 0024): 3DBAG (NL), Bavarian LoD2 (DE-BY) | CC BY 4.0 | "© 3DBAG by tudelft3d and 3DGI", "Bayerische Vermessungsverwaltung - www.geodaten.bayern.de" |
| LoD2 buildings (ADR 0024): NRW 3D-Gebäudemodell LoD2 (DE-NW) | dl-de/zero-2.0 | "Land NRW (2026), Datenlizenz Deutschland - Zero - Version 2.0" |
| LoD2 buildings (ADR 0024): Berlin | dl-de/zero-2.0 | "Geoportal Berlin, 3D-Gebäudemodelle im Level of Detail 2 (LoD 2)" |
| LoD2 buildings (ADR 0024): Brandenburg, Saxony, Baden-Württemberg, Rhineland-Palatinate | dl-de/by-2.0 | "© GeoBasis-DE/LGB", "© GeoSN", "LGL, www.lgl-bw.de", "© GeoBasis-DE / LVermGeoRP 2026" |
| LoD2 buildings (ADR 0024): Mecklenburg-Vorpommern, Lower Saxony | CC BY 4.0 | "© GeoBasis-DE/M-V 2026", "© LGLN 2026" |
| LoD2 buildings: swissBUILDINGS3D 3.0 (CH) | swisstopo open geodata | "© swisstopo" |
| Field parcels and crops (ADR 0026): INVEKOS Schläge (AT) | CC BY 4.0 AT | "INVEKOS Schläge, Agrarmarkt Austria (AMA), CC BY 4.0 AT" |
| Surface models for building heights (ADR 0030): DOM1 North Rhine-Westphalia | dl-de/zero-2.0 | "Geobasis NRW, Digitales Oberflächenmodell 1 m (dl-de/zero-2.0)" (no attribution required, given anyway) |
| Surface model for building heights (ADR 0030): DMP 1G Czech Republic | ČÚZK open data, "no conditions apply" | "© ČÚZK, Digitální model povrchu ČR 1. generace (DMP 1G)" |
| Surface model for building heights (ADR 0030): swissSURFACE3D Raster (CH) | swisstopo open geodata | "© swisstopo, swissSURFACE3D Raster" |
| Surface model for building heights (ADR 0030): BEV ALS DSM (AT) | CC BY 4.0 | "Datenquelle: BEV, ALS DSM" |
| Field parcels with crops (ADR 0031): Fields of The World harmonized field data, 16 national and state registers (SK, CZ, NL, DK, SE, BE-WAL, DE-BY, DE-NW, DE-BB, DE-NI, DE Thünen, LT, FI, IE, ES, IT Tuscany) | CC0, CC BY 4.0 or dl-de/by-2.0 per register (`terramesh sources`) | the register's own line, e.g. "Pôdohospodárska platobná agentúra (APA), LPIS" |
| Field boundaries worldwide (ADR 0029): Fields of The World global predictions, 2nd edition | CC BY 4.0 | "Fields of The World (fieldsofthe.world), global field boundary predictions, 2nd edition, CC BY 4.0" |
| User surface model (`--surface-model`, ADR 0021) | the file's own licence (Slovak DMP: CC BY 4.0, © ÚGKK SR) | named in `CREDITS.txt` by file name; the user adds the publisher's line |
| Copernicus DEM GLO-30 | Copernicus DEM licence (free, attribution) | © DLR e.V. 2010-2014 and © Airbus Defence and Space GmbH 2014-2018 provided under COPERNICUS by the European Union and ESA |
| Your own `--dem` / `--osm` files | yours | as you need |

What ODbL means for a game: the meshes are a "Produced Work", so you may sell the game under any
licence as long as you credit OpenStreetMap. Terramesh never embeds raw OSM data (tags, ids) in
the export, so the level is not a database under the ODbL share-alike clause. If you modify OSM
data itself and publish it, that database must stay ODbL. See
<https://wiki.osmfoundation.org/wiki/Licence/Community_Guidelines/Produced_Work_-_Guideline>.

## Online services the tools use

| Service | Used by | Policy |
|---|---|---|
| Geofabrik downloads | CLI, when no `--osm` | Downloads are cached; please do not script mass downloads |
| Mapterhorn (tiles.mapterhorn.com, download.mapterhorn.com) | CLI, default elevation | Only the tiles of the area at the needed zoom, cached for 30 days; no key, no rate limit stated |
| Meta Data for Good bucket (dataforgood-fb-data.s3.amazonaws.com) | CLI, canopy trees | Byte ranges of the area only, cached for a year |
| ESA WorldCover bucket (esa-worldcover.s3.eu-central-1.amazonaws.com) | CLI, land cover | Byte ranges of the area only, cached for a year |
| Orthophoto tile services (zbgisws.skgeodesy.sk, ags.cuzk.gov.cz, mapsneu.wien.gv.at, wmts.geo.admin.ch, service.pdok.nl, data.geopf.fr, www.ign.es) | CLI, roof colours | Zoom 18 tiles under buildings only, 8 at a time, cached for a year |
| Copernicus Data Space eodata S3 (eodata.dataspace.copernicus.eu) | CLI, leaf type, only when `CDSE_S3_ACCESS_KEY` / `CDSE_S3_SECRET_KEY` are set (free account) | Byte ranges of the area only, cached for a year |
| 3DBAG WFS and tiles (data.3dbag.nl, 3dbag.fsn1.your-objectstorage.com) | CLI, LoD2 buildings in NL | One index request and the CityJSON tiles of the area, cached for 180 days |
| Bavarian LoD2 (download1.bayernwolke.de) | CLI, LoD2 buildings in Bavaria | 2 km CityGML tiles of the area, cached for 180 days |
| NRW LoD2 (www.opengeodata.nrw.de) | CLI, LoD2 buildings in North Rhine-Westphalia | 1 km CityGML tiles of the area, cached for 180 days |
| State LoD2 (gdi.berlin.de, data.geobasis-bb.de, geocloud.landesvermessung.sachsen.de, www.geodaten-mv.de, opengeodata.lgl-bw.de, geobasis-rlp.de, lod2.s3.eu-de.cloud-object-storage.appdomain.cloud) | CLI, LoD2 buildings in those states | 1 or 2 km CityGML tiles (some zipped) of the area, cached for 180 days |
| swisstopo STAC (data.geo.admin.ch) | CLI, LoD2 buildings in Switzerland | One search and the zipped sheets of the area, cached for 180 days |
| AMA OGC API Features (gis.lfrz.gv.at) | CLI, field parcels in Austria | The collection list and the parcel pages of the area, cached for 90 days |
| Vienna open data WFS (data.wien.gv.at) | CLI, tree register inside Vienna | One request per area, cached for 90 days |
| Copernicus DEM on AWS Open Data | CLI, `--elevation copernicus` or when Mapterhorn is unreachable | Cached per tile |
| Nominatim (OSM Foundation) | app and Godot plugin search box | One request per search, with a User-Agent, as the usage policy asks |
| OpenFreeMap tiles | app map | Free, no key; © OpenMapTiles © OpenStreetMap contributors |

## Third-party code in the packages

Listed in [NOTICE](../NOTICE): MapLibre GL JS (BSD-3-Clause) and three.js (MIT) in the desktop
app, Tauri (MIT OR Apache-2.0) and the Rust crates in `Cargo.lock` (permissive licences only).
