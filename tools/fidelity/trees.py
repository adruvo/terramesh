"""Trees against a city tree register (plan-fidelity.md M19).

Reference: Vienna Baumkataster (data.wien.gv.at, CC BY 4.0, "Datenquelle: Stadt Wien -
data.wien.gv.at"), WFS layer ogdwien:BAUMKATOGD, GeoJSON. Generated trees come from
`terramesh generate --debug` (debug/trees.json).

Register trees are matched one to one with the nearest generated tree within 3 m
(greedy by distance). Reported: share of register trees found (recall), generated
trees near register trees (precision inside the register's reach is not
measurable: the register lists only city trees), height error of matched trees
against the middle of the register's height class, share inside the class.

  python tools/fidelity/trees.py <register.geojson> <out>/debug/trees.json [result.json]
"""
import json, math, re, sys
import numpy as np

MATCH_M = 3.0


def klass(text):
    """'11-15 m' -> (11, 15); '> 35 m' -> (35, 40); None when unknown."""
    if not text:
        return None
    n = [float(x) for x in re.findall(r"\d+(?:[.,]\d+)?", text.replace(",", "."))]
    if len(n) >= 2:
        return n[0], n[1]
    if len(n) == 1:
        return (n[0], n[0] + 5) if ">" in text or "über" in text else (0.0, n[0])
    return None


def main(reg_path, trees_path, out=None):
    reg = json.load(open(reg_path, encoding="utf-8"))["features"]
    gen = json.load(open(trees_path, encoding="utf-8"))
    lat0 = np.mean([t["lat"] for t in gen])
    k = 111_320.0
    xy = lambda lon, lat: (lon * k * math.cos(math.radians(lat0)), lat * k)
    g = np.array([xy(t["lon"], t["lat"]) for t in gen])
    gh = np.array([t["height"] for t in gen])
    gsrc = [t["source"] for t in gen]
    gc = np.array([t.get("crown", 0.0) for t in gen])
    lo, hi = g.min(axis=0), g.max(axis=0)
    r = []
    for f in reg:
        p, (lon, lat) = f["properties"], f["geometry"]["coordinates"][:2]
        x, y = xy(lon, lat)
        if lo[0] <= x <= hi[0] and lo[1] <= y <= hi[1]:
            r.append((x, y, klass(p.get("BAUMHOEHE_TXT")), klass(p.get("KRONENDURCHMESSER_TXT"))))
    # Candidate pairs within MATCH_M, greedy by distance.
    cell = {}
    for i, (x, y) in enumerate(g):
        cell.setdefault((int(x // MATCH_M), int(y // MATCH_M)), []).append(i)
    pairs = []
    for j, (x, y, *_ ) in enumerate(r):
        cx, cy = int(x // MATCH_M), int(y // MATCH_M)
        for dx in (-1, 0, 1):
            for dy in (-1, 0, 1):
                for i in cell.get((cx + dx, cy + dy), []):
                    d = math.hypot(g[i][0] - x, g[i][1] - y)
                    if d <= MATCH_M:
                        pairs.append((d, j, i))
    pairs.sort()
    used_g, used_r, match = set(), set(), []
    for d, j, i in pairs:
        if i not in used_g and j not in used_r:
            used_g.add(i); used_r.add(j); match.append((j, i, d))
    err, inside, by_src = [], [], {}
    cerr, cin = [], []
    for j, i, d in match:
        by_src[gsrc[i]] = by_src.get(gsrc[i], 0) + 1
        c = r[j][2]
        if c:
            err.append(gh[i] - (c[0] + c[1]) / 2)
            inside.append(c[0] - 0.5 <= gh[i] <= c[1] + 0.5)
        cc = r[j][3]
        if cc and gc[i] > 0:
            cerr.append(gc[i] - (cc[0] + cc[1]) / 2)
            cin.append(cc[0] - 0.5 <= gc[i] <= cc[1] + 0.5)
    err = np.array(err)
    res = {
        "reference": "Vienna Baumkataster (CC BY 4.0)",
        "register_trees": len(r),
        "generated_trees": len(gen),
        "found_within_3m": round(len(match) / max(len(r), 1), 3),
        "mean_match_distance_m": round(float(np.mean([m[2] for m in match])), 2) if match else None,
        "matched_by_source": by_src,
        "height_bias_m": round(float(err.mean()), 2) if err.size else None,
        "height_mae_m": round(float(np.abs(err).mean()), 2) if err.size else None,
        "height_in_class": round(float(np.mean(inside)), 3) if inside else None,
        "crown_bias_m": round(float(np.mean(cerr)), 2) if cerr else None,
        "crown_mae_m": round(float(np.mean(np.abs(cerr))), 2) if cerr else None,
        "crown_in_class": round(float(np.mean(cin)), 3) if cin else None,
    }
    print(json.dumps(res, indent=1))
    if out:
        open(out, "w").write(json.dumps(res, indent=1) + "\n")


if __name__ == "__main__":
    main(*sys.argv[1:])
