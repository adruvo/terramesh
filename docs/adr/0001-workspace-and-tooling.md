# ADR 0001: Workspace, tooling and CI

Date: 2026-12-05. Status: accepted.

## Decision

- Cargo workspace with one crate per pipeline area (`tm-core`, `tm-cache`, `tm-osm`, `tm-elevation`, `tm-landcover`, `tm-mapdata`, `tm-geom`, `tm-export`, `tm-pipeline`) and the `terramesh` CLI binary. Crates without code yet are placeholders and get dependencies when they are filled.
- Edition 2024, MSRV 1.88, licence MIT OR Apache-2.0, `unsafe_code = "deny"` (the only exception is the peak-memory FFI in `tm-pipeline`, explicitly allowed per function).
- Release profile: thin LTO, one codegen unit. Dev builds optimise dependencies (`opt-level = 2`) so tests on real data stay fast.
- Projection: own transverse Mercator (Krüger series, 4th order) centred on the area, scale 1. Checked against PROJ 9 to 2 mm on three points and round trip under 1 mm over +-50 km at four origins. No C dependency (no `proj`).
- CI (GitHub Actions): fmt and clippy with warnings denied, tests on Linux and Windows on every push and PR. macOS (Apple Silicon test plus Intel build check) runs on main, weekly and on demand, because macOS minutes cost ten times more on a private repository. After going public (M10) it moves to every PR.
- Benchmark job on every PR and main push: builds the base and the head, runs `tools/bench.sh` on the three fixtures, prints a per-stage table to the job summary and fails when a total grows by more than 10% and 50 ms.
- Fixtures: three real areas in Slovakia (old town, hilly town, river valley), 3.2 MB in total, rebuilt by `tools/make-fixtures.sh` with osmium and GDAL.

## Local development (maintainer machine)

All work lives on drive E: repository `E:\terramesh`, build output, caches and outputs in `E:\terramesh-work` (`env.sh` there sets `CARGO_TARGET_DIR` and `TERRAMESH_CACHE_DIR`). Linux tools (osmium, GDAL, PROJ) run in WSL Ubuntu 24.04.
