"""Building heights and roof types of an OSM-only level against surveyed LoD2 (3DBAG).

Usage: python lod2.py MAP.geojson TILE.city.json [TILE ...] [--out FILE]

MAP is `terramesh inspect` output (buildings with height and roof shape). Tiles are 3DBAG
CityJSON tiles (the CLI caches them under lod2/3dbag/tiles). Every 3DBAG building whose
footprint centroid lies inside an OSM building is matched; per match: OSM total height vs
3DBAG roof top above ground (b3_h_dak_max - b3_h_maaiveld), and flat vs pitched
(b3_dak_type 'slanted' = pitched). Needs pyproj (EPSG:28992).
"""
import json
import sys

import numpy as np
from pyproj import Transformer


def inside(x, y, ring):
    c = False
    for (x1, y1), (x2, y2) in zip(ring, ring[1:] + ring[:1]):
        if (y1 > y) != (y2 > y) and x < (x2 - x1) * (y - y1) / (y2 - y1) + x1:
            c = not c
    return c


def main(map_path, tiles, out=None):
    to_rd = Transformer.from_crs("EPSG:4326", "EPSG:28992", always_xy=True)
    osm = []
    for f in json.load(open(map_path, encoding="utf-8"))["features"]:
        p = f["properties"]
        if p.get("layer") != "building" or f["geometry"]["type"] != "Polygon":
            continue
        ring = [to_rd.transform(x, y) for x, y in f["geometry"]["coordinates"][0]]
        xs, ys = zip(*ring)
        osm.append((min(xs), min(ys), max(xs), max(ys), ring, p["height"], p["roof"] != "Flat"))
    pairs = []
    for t in tiles:
        d = json.load(open(t, encoding="utf-8"))
        sc, tr = d["transform"]["scale"], d["transform"]["translate"]
        v = d["vertices"]
        for o in d["CityObjects"].values():
            if o["type"] != "Building":
                continue
            a = o["attributes"]
            g = next((g for g in o.get("geometry", []) if g["lod"] == "0"), None)
            if g is None or a.get("b3_h_dak_max") is None or a.get("b3_h_maaiveld") is None:
                continue
            ring = [(v[k][0] * sc[0] + tr[0], v[k][1] * sc[1] + tr[1]) for k in g["boundaries"][0][0]]
            cx, cy = np.mean([p[0] for p in ring]), np.mean([p[1] for p in ring])
            hits = [b for b in osm if b[0] <= cx <= b[2] and b[1] <= cy <= b[3] and inside(cx, cy, b[4])]
            if not hits:
                continue
            pairs.append((
                max(h[5] for h in hits),
                any(h[6] for h in hits),
                a["b3_h_dak_max"] - a["b3_h_maaiveld"],
                a.get("b3_dak_type") == "slanted",
            ))
    if not pairs:
        print("no matches")
        return
    gh, gp, rh, rp = (np.array(x) for x in zip(*pairs))
    err = gh - rh
    res = {
        "matched": len(pairs),
        "height_bias_m": round(float(err.mean()), 2),
        "height_mae_m": round(float(np.abs(err).mean()), 2),
        "height_within_2m": round(float((np.abs(err) <= 2).mean()), 3),
        "roof_type_agreement": round(float((gp == rp).mean()), 3),
        "pitched_in_lod2": round(float(rp.mean()), 3),
        "pitched_generated": round(float(gp.mean()), 3),
    }
    s = json.dumps(res, indent=1)
    print(s)
    if out:
        open(out, "w").write(s)


if __name__ == "__main__":
    a = sys.argv[1:]
    out = None
    if "--out" in a:
        i = a.index("--out")
        out = a[i + 1]
        a = a[:i] + a[i + 2:]
    main(a[0], a[1:], out)
