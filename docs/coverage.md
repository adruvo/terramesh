# Data coverage

Generated from the source registry (`crates/tm-core/src/sources.rs`, ADR 0028) by
`terramesh sources --markdown`; do not edit by hand. Every place on Earth gets the global
sources; the regional ones replace estimates with surveyed data where they cover the area.
`terramesh sources --bbox ...` shows what a given area uses.

| Data | Source | Where | Licence |
|---|---|---|---|
| map | OpenStreetMap | World | ODbL 1.0 |
| elevation | Copernicus GLO-30 DEM | World (fallback) | Copernicus DEM licence |
| elevation | Mapterhorn terrain | World (national lidar where Mapterhorn has it) | per national source (CC BY, CC0, OGL ...) |
| land cover | ESA WorldCover 2021 | World | CC BY 4.0 |
| tree heights | Meta and WRI canopy height (CHMv2) | World | CC BY 4.0 |
| leaf type | Copernicus HRL Dominant Leaf Type 2024 (needs CDSE_S3_ACCESS_KEY, CDSE_S3_SECRET_KEY) | Europe (EEA38 + UK) | Copernicus Land, free and open |
| tree register | Vienna tree register | Vienna | CC BY 4.0 |
| LoD2 buildings | Baden-Württemberg 3D-Gebäudemodell LoD2 | Baden-Württemberg | dl-de/by-2.0 |
| LoD2 buildings | Bavarian LoD2 buildings | Bavaria | CC BY 4.0 |
| LoD2 buildings | Berlin 3D-Gebäudemodelle LoD2 | Berlin | dl-de/zero-2.0 |
| LoD2 buildings | Brandenburg 3D-Gebäudemodelle LoD2 | Brandenburg | dl-de/by-2.0 |
| LoD2 buildings | Lower Saxony 3D-Gebäudemodelle LoD2 | Lower Saxony | CC BY 4.0 |
| LoD2 buildings | Mecklenburg-Vorpommern 3D-Gebäudemodelle LoD2 | Mecklenburg-Vorpommern | CC BY 4.0 |
| LoD2 buildings | 3DBAG | Netherlands | CC BY 4.0 |
| LoD2 buildings | NRW 3D-Gebäudemodell LoD2 | North Rhine-Westphalia | dl-de/zero-2.0 |
| LoD2 buildings | Rhineland-Palatinate 3D-Gebäudemodell LoD2 | Rhineland-Palatinate | dl-de/by-2.0 |
| LoD2 buildings | Saxony 3D-Stadtmodell LoD2 | Saxony | dl-de/by-2.0 |
| LoD2 buildings | swissBUILDINGS3D 3.0 | Switzerland | swisstopo open geodata |
| roof colours | Orthophoto Austria (basemap.at) | Austria | CC BY 4.0 |
| roof colours | Orthophoto Czechia (ČÚZK) | Czech Republic | CC BY 4.0 |
| roof colours | BD ORTHO (IGN) | France | Licence Ouverte 2.0 |
| roof colours | Luchtfoto (PDOK, Beeldmateriaal Nederland) | Netherlands | CC BY 4.0 |
| roof colours | Orthophoto Slovakia (ZBGIS) | Slovakia | CC BY 4.0 |
| roof colours | PNOA máxima actualidad (IGN España) | Spain | CC BY 4.0 |
| roof colours | SWISSIMAGE (swisstopo) | Switzerland | swisstopo open geodata |
| field parcels | Fields of The World, global predictions 2nd edition | World (predicted boundaries, no crops) | CC BY 4.0 |
| field parcels | INVEKOS Schläge (AMA) | Austria | CC BY 4.0 AT |
| field parcels | Bavarian field boundaries | Bavaria | CC BY 4.0 |
| field parcels | Brandenburg field boundaries | Berlin and Brandenburg | dl-de/by-2.0 |
| field parcels | LPIS Czech Republic, crop fields | Czech Republic | CC0 1.0 |
| field parcels | Marker (Danish crop fields) | Denmark | CC0 1.0 |
| field parcels | Maatalousmaa (Finnish crop fields) | Finland | CC BY 4.0 |
| field parcels | Thünen crop type map of Germany | Germany (crop type map) | CC BY 4.0 |
| field parcels | Geospatial aid application (GSAA) | Ireland | CC BY 4.0 |
| field parcels | Lithuanian crop fields | Lithuania | CC BY 4.0 |
| field parcels | Lower Saxony crop fields | Lower Saxony, Bremen, Hamburg | dl-de/by-2.0 |
| field parcels | BRP Gewaspercelen | Netherlands | CC0 1.0 |
| field parcels | NRW field blocks | North Rhine-Westphalia | dl-de/by-2.0 |
| field parcels | LPIS Slovakia, crop fields | Slovakia | CC0 1.0 |
| field parcels | Cultivos Declarados SIGPAC | Spain | CC BY 4.0 |
| field parcels | Jordbruksskiften | Sweden | CC0 1.0 |
| field parcels | Tuscany crop fields (EuroCrops V2) | Tuscany (Italy) | CC BY 4.0 |
| field parcels | Parcellaire Agricole Anonyme | Wallonia (Belgium) | CC BY 4.0 |
| building heights | BEV ALS DSM (lidar, 1 m) | Austria | CC BY 4.0 |
| building heights | DMP 1G surface model (ČÚZK) | Czech Republic | ČÚZK open data, no conditions |
| building heights | DOM1 surface model NRW (lidar, 1 m) | North Rhine-Westphalia | dl-de/zero-2.0 |
| building heights | swissSURFACE3D Raster (lidar, 0.5 m) | Switzerland | swisstopo open geodata |
