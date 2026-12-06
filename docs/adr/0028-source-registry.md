# 0028 - One registry of data sources

Date: 2026-12-06. Status: accepted.

## Context

Each module kept its own list of boxes for where a surveyed source applies (LoD2 in
`lod2.rs`, orthophotos in `ortho.rs`, tree registers in `registry.rs`, the Austrian box in
`fields.rs`), with credit lines next to them. Plan 4 adds many more sources and countries, and
users could not see which data an area would get.

## Decision

- `tm_core::sources` holds every source: id, kind, region, rough box, matching rule, licence,
  credit line, host and the keys it needs. Modules ask `sources::for_area(kind, bbox)` or
  `sources::get(id)`; their own boxes and credit strings are gone.
- Matching rules keep the old behaviour per kind: `Contains` for tiled LoD2 (a partial box
  would leave holes), `Centre` for orthophotos (one source per area, the first wins),
  `Overlaps` for services that return only what exists (tree registers, fields, leaf type),
  `Global` for OSM, terrain, land cover and canopy.
- `terramesh sources [--bbox ...] [--check]` prints what an area uses and why, and with
  `--check` whether each server answers. `terramesh sources --markdown` writes
  `docs/coverage.md`; CI fails when the page and the registry differ.
- Global sources are listed too, so the page shows that every place on Earth generates and
  where regional data replaces estimates.

## Consequences

Adding a source is one registry entry plus its reader. Output is unchanged (same credits,
same sources picked), so the determinism hash stays.
