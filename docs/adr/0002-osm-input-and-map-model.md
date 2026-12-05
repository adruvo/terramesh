# 0002 - OSM input and the map model

Date: 2026-12-05. Status: accepted.

## Context

M1 turns a `.osm.pbf` file (or a user-configured Overpass server) into an
engine-independent map model. Speed is the first priority; a 25 km² area must
parse in under 15 s from a cached country extract.

## Decisions

1. **Multi-pass blob reader instead of a full read.** `tm-osm::read` decodes
   every blob only once (pass 1: node positions inside the area plus a per-blob
   index of node-id ranges and element kinds). Later passes re-read only blobs
   that hold ways, relations, or the node-id ranges still needed. Blobs are read
   sequentially and decoded in parallel batches of 64 with rayon.
   Result: Bratislava 17.07,48.12,17.14,48.165 (about 27 km²) from the 350 MB
   Slovakia extract parses in 4.4 s with 200 MB peak RAM (Ryzen 7 3700X, Windows).
2. **Whole objects, then clip.** The reader keeps whole ways and relations so
   geometry crossing the edge is complete; `tm-mapdata::clip` then trims areas,
   lines and road edges to the area plus buffer. A trimmed road end becomes a
   dead-end node with `osm_id` 0.
3. **Ring assembly osmium-style.** Ways of the same role are joined by shared
   end nodes; open rings with ends within 1 m are closed, others dropped and
   counted. Inner rings go to the smallest containing outer ring.
4. **Repair with `geo`.** `geo` 0.34 has `MakeValid` and boolean ops built on
   `i_overlay`, so no separate `i_overlay` dependency is needed. Polygons are
   oriented (outer counter-clockwise) and slivers under 1 m² are dropped.
5. **Defaults live in `assets/styles/default.toml`**, overridable with
   `--style`. Heights follow Simple 3D Buildings: `height` includes the roof.
6. **Derived cache format: postcard + lz4** (`lz4_flex`, pure Rust), keyed by a
   blake3 hash of the inputs. lz4 rather than zstd to keep the build free of C
   code; the cache is local, so ratio matters less than speed.
7. **Downloads** use `ureq` with resume (HTTP Range), a TTL per kind (Geofabrik
   index 7 days, extracts 30 days) and remembered 404s.
8. **No raw tags in outputs.** `terramesh inspect` writes only derived
   attributes (class, width, heights, kinds), in line with the ODbL Produced
   Work approach from `docs/research.md`.

## Consequences

- Overpass is opt-in only and never pointed at public servers by default.
- Road edges are split at every node shared by two road ways; junction
  geometry (M4) builds on these nodes.
