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
| Copernicus DEM on AWS Open Data | CLI, `--elevation copernicus` or when Mapterhorn is unreachable | Cached per tile |
| Nominatim (OSM Foundation) | app and Godot plugin search box | One request per search, with a User-Agent, as the usage policy asks |
| OpenFreeMap tiles | app map | Free, no key; © OpenMapTiles © OpenStreetMap contributors |

## Third-party code in the packages

Listed in [NOTICE](../NOTICE): MapLibre GL JS (BSD-3-Clause) and three.js (MIT) in the desktop
app, Tauri (MIT OR Apache-2.0) and the Rust crates in `Cargo.lock` (permissive licences only).
