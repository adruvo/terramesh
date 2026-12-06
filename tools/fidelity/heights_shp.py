"""Generated building heights against a surveyed 3D building model in shapefile
multipatch / PolygonZ form (e.g. Ostrava "3D model budov v LOD 2.3", S-JTSK),
plan-coverage.md M28.

Usage: python heights_shp.py MAP.geojson EPSG LAYER.shp [LAYER ...] [--out FILE]

MAP is `terramesh generate --debug` output (debug/map.geojson). Per model part:
reference = highest minus lowest Z of its patches; parts are matched to the OSM
building that contains their centroid, and each OSM building keeps the tallest
matched part (its roof top above ground). Errors by height_source. Needs numpy,
pyproj and pyshp.
"""
import json
import sys

import numpy as np
import shapefile
from pyproj import Transformer

from heights_citygml import inside


def main(map_path, epsg, *rest):
    out = None
    layers = list(rest)
    if "--out" in layers:
        i = layers.index("--out")
        out = layers[i + 1]
        layers = layers[:i] + layers[i + 2:]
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
    for layer in layers:
        for s in shapefile.Reader(layer).iterShapes():
            if not s.points or not hasattr(s, "z") or len(s.z) == 0:
                continue
            xy = np.asarray(s.points)
            z = np.asarray(s.z)
            x, y, h = xy[:, 0].mean(), xy[:, 1].mean(), float(z.max() - z.min())
            for k, (ring, bb, gh, src) in enumerate(osm):
                if bb[0] <= x <= bb[2] and bb[1] <= y <= bb[3] and inside(x, y, ring):
                    best[k] = max(best.get(k, 0.0), h)
                    break
    rows = [(osm[k][3], osm[k][2], h) for k, h in best.items() if h > 2.0]
    by = {}
    for src in sorted({r[0] for r in rows}) + ["all"]:
        e = np.array([g - r for s, g, r in rows if src in ("all", s)])
        if e.size:
            by[src] = {"n": int(e.size), "bias_m": round(float(e.mean()), 2),
                       "mae_m": round(float(np.abs(e).mean()), 2),
                       "within_2m": round(float((np.abs(e) <= 2).mean()), 3)}
    res = {"metric": "generated total height - 3D model roof top above ground", "by_source": by}
    print(json.dumps(res, indent=1))
    if out:
        open(out, "w").write(json.dumps(res, indent=1) + "\n")


if __name__ == "__main__":
    main(*sys.argv[1:])
