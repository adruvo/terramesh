"""Generated building heights against surveyed LoD2 CityGML (German AdV profile,
e.g. NRW `LoD2_32_<e>_<n>_1_NW.gml`), plan-coverage.md M28.

Usage: python heights_citygml.py MAP.geojson EPSG TILE.gml [TILE ...] [--out FILE]

MAP is `terramesh generate --debug` output (debug/map.geojson: buildings with the
final height and height_source). Per LoD2 building: reference = highest roof point
minus lowest ground point of all its surfaces; matched when the centroid of its
ground surface lies inside an OSM building (one match per OSM mass, the largest
LoD2 building). Errors are grouped by height_source (measured, tagged, default).
Needs numpy and pyproj.
"""
import json
import re
import sys

import numpy as np
from pyproj import Transformer

POS = re.compile(r"<gml:posList[^>]*>([^<]+)</gml:posList>")


def inside(x, y, ring):
    c = False
    for (x1, y1), (x2, y2) in zip(ring, ring[1:] + ring[:1]):
        if (y1 > y) != (y2 > y) and x < (x2 - x1) * (y - y1) / (y2 - y1) + x1:
            c = not c
    return c


def buildings(path):
    text = open(path, encoding="utf-8").read()
    for b in re.split(r"<bldg:Building[ >]", text)[1:]:
        b = b.split("</bldg:Building>")[0]
        pts = [np.array(m.split(), float).reshape(-1, 3) for m in POS.findall(b)]
        if not pts:
            continue
        allp = np.vstack(pts)
        ground = [np.array(m.split(), float).reshape(-1, 3)
                  for g in re.findall(r"<bldg:GroundSurface.*?</bldg:GroundSurface>", b, re.S) for m in POS.findall(g)]
        base = np.vstack(ground) if ground else allp
        yield base[:, 0].mean(), base[:, 1].mean(), float(allp[:, 2].max() - allp[:, 2].min()), float(np.ptp(base[:, 0]) * np.ptp(base[:, 1]))


def main(map_path, epsg, *rest):
    out = None
    tiles = list(rest)
    if "--out" in tiles:
        i = tiles.index("--out")
        out = tiles[i + 1]
        tiles = tiles[:i] + tiles[i + 2:]
    tr = Transformer.from_crs("EPSG:4326", f"EPSG:{epsg}", always_xy=True)
    osm = []
    for f in json.load(open(map_path, encoding="utf-8"))["features"]:
        p = f["properties"]
        if p.get("layer") != "building" or f["geometry"]["type"] != "Polygon":
            continue
        ring = [tr.transform(*c) for c in f["geometry"]["coordinates"][0]]
        xs, ys = [c[0] for c in ring], [c[1] for c in ring]
        osm.append((ring, (min(xs), min(ys), max(xs), max(ys)), float(p["height"]), p.get("height_source", "default")))
    best = {}
    for t in tiles:
        for x, y, h, area in buildings(t):
            for k, (ring, bb, gh, src) in enumerate(osm):
                if bb[0] <= x <= bb[2] and bb[1] <= y <= bb[3] and inside(x, y, ring):
                    if k not in best or area > best[k][1]:
                        best[k] = (h, area)
                    break
    rows = [(osm[k][3], osm[k][2], h) for k, (h, _) in best.items() if h > 2.0]
    by = {}
    for src in sorted({r[0] for r in rows}) + ["all"]:
        e = np.array([g - r for s, g, r in rows if src in ("all", s)])
        if e.size:
            by[src] = {"n": int(e.size), "bias_m": round(float(e.mean()), 2),
                       "mae_m": round(float(np.abs(e).mean()), 2),
                       "within_2m": round(float((np.abs(e) <= 2).mean()), 3)}
    res = {"metric": "generated total height - LoD2 roof top above ground", "by_source": by}
    print(json.dumps(res, indent=1))
    if out:
        open(out, "w").write(json.dumps(res, indent=1) + "\n")


if __name__ == "__main__":
    main(*sys.argv[1:])
