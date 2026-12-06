# 0020 - Measuring fidelity against independent reference data

Date: 2026-12-06. Status: accepted.

## Context

Plan 3 aims at "as close to reality as possible". Without numbers every change is a matter of
taste, and improvements cannot be told from regressions.

## Decision

- Every building mass and tree records where its height came from (`Provenance`: measured,
  tagged, mapped, modelled, default). `manifest.json` carries the counts; the CI snapshot test
  keeps the old-town counts.
- Three developer tools in `tools/fidelity/` compare levels with references that are not inputs:
  building heights with the Slovak lidar surface model (DMP 2.0 minus DMR 5.0), trees with the
  Vienna tree register, roof colours with the basemap.at orthophoto. Results go to
  `docs/fidelity.md`; each plan-3 milestone must improve its number.
- The lidar comparison does not run in CI: the Slovak surface model is published only as one file
  per lot (7.5 GB for Bratislava, no WCS, subsets only by e-mail), and LOT28 (rural fixture) is
  not published yet. The register and orthophoto checks need network access; they also stay on
  the developer machine.
- `generate --debug` writes `debug/trees.json`; `inspect` adds `height_source` and `roof_colour`.

## Consequences

- Baseline: building height mean abs error 5.25 m (tagged buildings 3.7 m too low), tree height
  inside register class 36.8 %, roof colour delta E 27.9.
- Found and fixed on the way: tagged tree heights were scaled by 12 m instead of the model height.
- Python tooling (numpy, tifffile, imagecodecs, pyproj, pyshp) is for development only and not
  shipped.
