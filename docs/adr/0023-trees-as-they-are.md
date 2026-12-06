# 0023 - Trees as they are: crown widths, leaf type, city registers

Date: 2026-12-06. Status: accepted.

## Context

M19 (docs/fidelity.md): in Vienna 83.9 % of the register's trees had a generated tree within
3 m, but only 36.8 % had a height inside the register class, and every model kept its own crown
proportions. Leaf type came only from OSM `leaf_type` on forest areas. research-fidelity.md
lists three open sources: crown segmentation of the canopy model we already read, the
Copernicus HRL Dominant Leaf Type (10 m, 2024) and city tree registers.

## Decision

- **Crown width**: seeded region growing on the smoothed 1 m canopy model (after Dalponte and
  Coomes 2016, simplified): pixels from the highest down in 0.25 m buckets join the crown of a
  labelled neighbour when at least 45 % of its top height and within 0.6 x height (at most 12 m)
  of its seed. Diameter = 2 sqrt(area / pi), clamped to 0.25-1.0 x height. Cost about 50 ms on
  2 km².
- **Non-uniform instances**: an instance has `crown`, an extra horizontal scale (0.5-2x) so the
  model's widest ring matches the measured diameter. glTF instances get scale `[s c, s, s c]`,
  merged meshes the same; `instances.json` adds it as the 6th value.
- **Mapped trees take the measurement** of the detected crown within 3 m: its crown width, and
  its height unless OSM tags one. Letting the canopy height win over tags was tried and was
  worse in Vienna (height MAE 4.15 -> 4.6 m), so tags stay first.
- **Leaf type**: the HRL Dominant Leaf Type COGs on the Copernicus Data Space `eodata` S3 store,
  read by byte ranges like the other COGs. The store needs a free account; keys come from
  `CDSE_S3_ACCESS_KEY` / `CDSE_S3_SECRET_KEY`. Requests are signed with AWS SigV4 in the header
  (CDSE refused presigned query URLs). Without keys nothing changes. The COG reader gained LZW
  and the horizontal predictor; LAEA (EPSG:3035) is implemented and checked against PROJ.
- **City registers**: a registry of surveyed tree registers with an area box; first Vienna
  (Baumkataster WFS, CC BY 4.0). A register tree replaces an OSM tree within 3 m, its genus picks
  the model, and its size comes from the canopy model clamped to the surveyed height and crown
  classes, or the class middle when no crown was detected.

## Not done

- ForestPaths genus map (Zenodo, CC BY 4.0): published as 100-300 MB zip archives per tile, no
  range access; it would mean a large download per area. Left until a COG release exists.
- More city registers (Berlin, Prague, Bratislava): one adapter each, same registry.
- New tree models per genus: the genus picks one of three silhouettes (existing `species`).

## Results (docs/fidelity.md)

Vienna without the register: crown bias +1.02 -> -0.01 m, crown MAE 3.62 -> 3.56 m. With the
register the scores are circular (the reference is the source) and only show the adapter works:
100 % found, height in class 99.8 %, crown in class 96.7 %. HRL in Vienna: 88 instead of 7
measured conifers, but street trees are below its 10 m resolution (1 of 25 register conifers
among detected trees); in the Kysuce test area conifers went 100k -> 83k of 246k measured
trees, following the satellite layer instead of OSM's forest leaf_type.

## Consequences

- One more optional account-based source; levels made with and without keys differ, and
  `CREDITS.txt` names the HRL only when it was used.
- `place()` takes register trees; `MeasuredTree` replaces the tuple.
