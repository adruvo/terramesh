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
