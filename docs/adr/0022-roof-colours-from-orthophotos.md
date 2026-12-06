# 0022 - Roof colours from open orthophotos

Date: 2026-12-06. Status: accepted.

## Context

M19: roof colours differ from the orthophoto by a median delta E of 27-37 (Vienna, Brno,
Bratislava); under 0.4 % of buildings carry `roof:colour`, so the style palette decides.
research-fidelity.md lists national orthophotos whose licences allow derived data in a
redistributed level.

## Decision

- `tm-landcover::ortho`: a source registry (area box, URL, attribution): SK ZBGIS (WMS asked for
  EPSG:3857 tiles), CZ ČÚZK, AT basemap.at, CH SWISSIMAGE, NL PDOK, FR IGN BD ORTHO, ES PNOA.
  All anonymous, CC BY 4.0, Licence Ouverte or swisstopo open terms. German states (Bayern,
  NRW) are left for later: their tile URLs did not answer as documented.
- Zoom 18 (about 0.4 m), only the tiles under building footprints, at most 8 requests at a time,
  cached for a year. Tiles of one flat colour (outside coverage) are ignored.
- Roof colour per mass: footprint shrunk by 1.5 m, the brighter half of the pixels (sunlit side),
  median per channel; at most about 400 samples per roof. `Roof.colour_source = Measured`; the
  photo wins over `roof:colour` (measured beats tagged). Manifest counts `roof_colour` sources.
- Only the colour goes into the level and its credits name the source; no imagery is stored.
- `--colours ortho|defaults`, ortho by default, off with `--dem` (offline and CI fixtures).
- The bundled roof textures are grey with a mean of 0.85 sRGB; the material factor is divided by
  the texture mean so the roof shows the intended colour (also for palette and tag colours).
- Ground tint, pitches and parking from orthophotos move to M25 (land), with WorldCover's
  Sentinel-2 composite as the global fallback.

## Consequences

- Delta E median inside the area: Vienna 27.2 -> 1.2, Brno 33.1 -> 1.0, Bratislava 37.2 -> 1.4.
  The reference is the same photo at zoom 19, so this checks the method, not an independent
  truth; colour is what the photo shows, including the sun and the camera's exposure.
- Coverage: 89-98 % of masses inside the area; the rest are parts too small after shrinking.
- Cost: first run downloads about 150 tiles per km2 (Vienna 2.3 s, the Slovak WMS 6 s); cached
  runs 40-70 ms. CI fixtures unchanged (`--dem`).
