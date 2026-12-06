"""Predicted field boundaries (Fields of The World, ADR 0029) against surveyed
parcels (Austrian INVEKOS Schläge, ADR 0026) over one area.

Both are rasterised at 2 m (field index per pixel). Reported:
- recall: share of surveyed field area covered by a predicted field,
- precision: share of predicted field area on a surveyed field,
- matched: share of surveyed fields of 0.5 ha or more whose best predicted
  field has IoU >= 0.5 (the boundary is right, not only the area),
- split / merged: of the unmatched, those covered by 2+ predicted fields
  (over-segmented) or sharing one predicted field with 2+ others (merged).

Reads the INVEKOS pages that `terramesh generate` cached for the area and the
FTW zone file by HTTP range requests (row groups over the area only).

  python tools/fidelity/fields.py <cache dir> <lon0,lat0,lon1,lat1> [out.json]

Needs numpy and pyarrow (dev only, not shipped).
"""
import glob, io, json, math, os, sys
import numpy as np
import pyarrow.parquet as pq

RES = 2.0


def proj(b):
    lon0, lat0 = (b[0] + b[2]) / 2, (b[1] + b[3]) / 2
    k = math.cos(math.radians(lat0)) * 111320.0
    return lambda lon, lat: ((lon - lon0) * k, (lat - lat0) * 111132.0)


def raster(polys, b, f):
    x0, y0 = f(b[0], b[1])
    x1, y1 = f(b[2], b[3])
    nx, ny = int((x1 - x0) / RES), int((y1 - y0) / RES)
    lab = np.zeros((ny, nx), np.int32)
    for k, rings in enumerate(polys, 1):
        rr = [np.array([f(*c) for c in r]) for r in rings]
        ext = rr[0]
        c0 = max(0, int((ext[:, 0].min() - x0) / RES)); c1 = min(nx, int((ext[:, 0].max() - x0) / RES) + 1)
        r0 = max(0, int((ext[:, 1].min() - y0) / RES)); r1 = min(ny, int((ext[:, 1].max() - y0) / RES) + 1)
        if c0 >= c1 or r0 >= r1:
            continue
        yy, xx = np.mgrid[r0:r1, c0:c1]
        px, py = x0 + (xx + 0.5) * RES, y0 + (yy + 0.5) * RES
        inside = np.zeros(px.shape, bool)
        for r in rr:
            xa, ya, xb, yb = r[:-1, 0], r[:-1, 1], r[1:, 0], r[1:, 1]
            for i in range(len(xa)):
                c = ((ya[i] > py) != (yb[i] > py)) & (px < (xb[i] - xa[i]) * (py - ya[i]) / (yb[i] - ya[i] + 1e-30) + xa[i])
                inside ^= c
        sub = lab[r0:r1, c0:c1]
        sub[inside & (sub == 0)] = k
    return lab


def invekos(cache, b):
    tag = "%.5f_%.5f_%.5f_%.5f" % tuple(b)
    out = []
    for p in sorted(glob.glob(os.path.join(cache, "fields", "ama", "*", tag, "*.json"))):
        for feat in json.load(open(p, encoding="utf-8"))["features"]:
            g = feat["geometry"]
            polys = [g["coordinates"]] if g["type"] == "Polygon" else g["coordinates"]
            out += [[[tuple(c[:2]) for c in r] for r in poly] for poly in polys]
    return out


def wkb(b):
    import struct
    p = 0
    def hdr():
        nonlocal p
        le = b[p] == 1; p += 1
        t = struct.unpack("<I" if le else ">I", b[p:p + 4])[0] % 1000; p += 4
        return le, t
    def poly(le):
        nonlocal p
        e = "<" if le else ">"
        n = struct.unpack(e + "I", b[p:p + 4])[0]; p += 4
        rings = []
        for _ in range(n):
            m = struct.unpack(e + "I", b[p:p + 4])[0]; p += 4
            rings.append([struct.unpack(e + "dd", b[p + 16 * i:p + 16 * i + 16]) for i in range(m)]); p += 16 * m
        return rings
    le, t = hdr()
    if t == 3:
        return [poly(le)]
    n = struct.unpack("<I" if le else ">I", b[p:p + 4])[0]; p += 4
    out = []
    for _ in range(n):
        le2, _ = hdr(); out.append(poly(le2))
    return out


def ftw(b, year=2025):
    import urllib.request
    zone = int((b[0] + 180) // 6) + 1
    url = f"https://data.source.coop/ftw/global-data-2e/vector/{year}/zone={zone}/utm{zone:02d}.parquet"

    class F(io.RawIOBase):
        def __init__(s):
            s.p = 0
            s.size = int(urllib.request.urlopen(urllib.request.Request(url, method="HEAD")).headers["Content-Length"])
        def seekable(s): return True
        def readable(s): return True
        def seek(s, o, w=0):
            s.p = o if w == 0 else (s.p + o if w == 1 else s.size + o); return s.p
        def tell(s): return s.p
        def readinto(s, buf):
            n = min(len(buf), s.size - s.p)
            if n <= 0: return 0
            d = urllib.request.urlopen(urllib.request.Request(url, headers={"Range": "bytes=%d-%d" % (s.p, s.p + n - 1)})).read()
            buf[:len(d)] = d; s.p += len(d); return len(d)

    f = pq.ParquetFile(io.BufferedReader(F(), 1 << 22))
    m = f.metadata
    names = [m.row_group(0).column(c).path_in_schema for c in range(m.num_columns)]
    ix = {k: names.index("bbox." + k) for k in ("xmin", "ymin", "xmax", "ymax")}
    out = []
    for i in range(m.num_row_groups):
        r = m.row_group(i)
        s = {k: r.column(c).statistics for k, c in ix.items()}
        if s["xmin"].min < b[2] and s["xmax"].max > b[0] and s["ymin"].min < b[3] and s["ymax"].max > b[1]:
            t = f.read_row_group(i, columns=["geometry", "bbox", "score"]).to_pylist()
            for row in t:
                bb = row["bbox"]
                if bb["xmin"] > b[2] or bb["xmax"] < b[0] or bb["ymin"] > b[3] or bb["ymax"] < b[1]:
                    continue
                out += wkb(row["geometry"])
    return out


def main(cache, bbox, out=None):
    b = [float(v) for v in bbox.split(",")]
    f = proj(b)
    ref, pred = invekos(cache, b), ftw(b)
    A, B = raster(ref, b, f), raster(pred, b, f)
    a, p = A > 0, B > 0
    res = {"surveyed_fields": len(ref), "predicted_fields": len(pred),
           "recall_area": round(float((a & p).sum() / max(a.sum(), 1)), 3),
           "precision_area": round(float((a & p).sum() / max(p.sum(), 1)), 3)}
    # IoU per surveyed field of 0.5 ha (1250 px) or more.
    pair = A.astype(np.int64) * (B.max() + 1) + B
    inter = np.bincount(pair[a & p], minlength=(A.max() + 1) * (B.max() + 1)).reshape(A.max() + 1, B.max() + 1)
    sa, sb = np.bincount(A.ravel(), minlength=A.max() + 1), np.bincount(B.ravel(), minlength=B.max() + 1)
    big = [k for k in range(1, A.max() + 1) if sa[k] >= 1250]
    matched = split = merged = 0
    for k in big:
        row = inter[k]
        j = int(row[1:].argmax()) + 1 if row[1:].any() else 0
        iou = row[j] / (sa[k] + sb[j] - row[j]) if j else 0.0
        if iou >= 0.5:
            matched += 1
        elif (row[1:] > 0.1 * sa[k]).sum() >= 2:
            split += 1
        elif j and (inter[1:, j] > 0.1 * sb[j]).sum() >= 2:
            merged += 1
    res.update({"surveyed_over_0_5ha": len(big), "matched_iou_0_5": round(matched / max(len(big), 1), 3),
                "split": round(split / max(len(big), 1), 3), "merged": round(merged / max(len(big), 1), 3)})
    print(json.dumps(res, indent=1))
    if out:
        open(out, "w").write(json.dumps(res, indent=1) + "\n")


if __name__ == "__main__":
    main(*sys.argv[1:])
