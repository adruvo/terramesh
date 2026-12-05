"""Building height error against a lidar surface model (plan-fidelity.md M19).

Reference: Slovak DMP 2.0 surface model (0.5 m, S-JTSK JTSK03 + Bpv, (c) UGKK SR,
CC BY 4.0) cut to the area with `crop`, minus the DMR 5.0 terrain from the GKU
WCS (1 m, ETRS89-TM34, ellipsoidal). The ellipsoid-to-Bpv offset is the mode of
DSM - DTM over the area (open ground is the most common surface).

Per building mass: reference = 90th percentile of the normalised surface inside
the footprint shrunk by 1 m (lean and eaves), compared with the generated total
height. Output: errors by provenance (tagged, default, ...) as JSON.

  python tools/fidelity/heights.py crop  <DMP.tif> <lon0,lat0,lon1,lat1> <out.npz>
  python tools/fidelity/heights.py score <inspect.geojson> <crop.npz> [out.json]

Needs numpy, tifffile, imagecodecs, pyproj (dev only, not shipped).
"""
import json, math, sys, urllib.request, io
import numpy as np
import tifffile, imagecodecs
from pyproj import Transformer

JTSK = "EPSG:8353"  # S-JTSK [JTSK03] / Krovak East North
TM34 = "EPSG:3046"  # ETRS89 / UTM 34N (GKU WCS)


def _tiles(page, x0, y0, x1, y1):
    """Decode only the tiles of a tiled (Big)TIFF page that cover the pixel box."""
    tw, th = page.tilewidth, page.tilelength
    across = math.ceil(page.imagewidth / tw)
    out = np.full((y1 - y0, x1 - x0), np.nan, np.float32)
    fh = page.parent.filehandle
    for ty in range(y0 // th, (y1 - 1) // th + 1):
        for tx in range(x0 // tw, (x1 - 1) // tw + 1):
            i = ty * across + tx
            fh.seek(page.dataoffsets[i])
            raw = fh.read(page.databytecounts[i])
            if not raw:
                continue
            data = {5: imagecodecs.lzw_decode, 8: imagecodecs.zlib_decode, 32946: imagecodecs.zlib_decode}.get(int(page.compression), bytes)(raw)
            a = np.frombuffer(data, page.dtype).reshape(th, tw).copy()
            if page.predictor == 3:  # floating point predictor
                a = imagecodecs.floatpred_decode(np.frombuffer(data, np.uint8).reshape(th, tw * a.itemsize).copy(), axis=-1).view(page.dtype).reshape(th, tw)
            elif page.predictor == 2:
                a = np.cumsum(a, axis=1, dtype=a.dtype)
            ya, xa = ty * th, tx * tw
            sy0, sy1 = max(y0, ya), min(y1, ya + th)
            sx0, sx1 = max(x0, xa), min(x1, xa + tw)
            out[sy0 - y0:sy1 - y0, sx0 - x0:sx1 - x0] = a[sy0 - ya:sy1 - ya, sx0 - xa:sx1 - xa]
    return out


def crop(tif, bbox, out):
    lon0, lat0, lon1, lat1 = map(float, bbox.split(","))
    tr = Transformer.from_crs("EPSG:4326", JTSK, always_xy=True)
    xs, ys = zip(*[tr.transform(lo, la) for lo in (lon0, lon1) for la in (lat0, lat1)])
    with tifffile.TiffFile(tif) as t:
        page = t.pages[0]
        sx, sy, _ = page.tags["ModelPixelScaleTag"].value
        _, _, _, ox, oy, _ = page.tags["ModelTiepointTag"].value[:6]
        nodata = float(page.tags["GDALNoData"].value) if "GDALNoData" in page.tags else None
        c0, c1 = int((min(xs) - ox) / sx), int(math.ceil((max(xs) - ox) / sx))
        r0, r1 = int((oy - max(ys)) / sy), int(math.ceil((oy - min(ys)) / sy))
        dsm = _tiles(page, c0, r0, c1, r1)
    if nodata is not None:
        dsm[dsm == nodata] = np.nan
    dsm[dsm < -1000] = np.nan
    x0, y1 = ox + c0 * sx, oy - r0 * sy  # top-left corner
    # Terrain from the WCS over the same box (TM34, axis order N then E).
    tr2 = Transformer.from_crs(JTSK, TM34, always_xy=True)
    es, ns = zip(*[tr2.transform(x, y) for x in (x0, x0 + dsm.shape[1] * sx) for y in (y1, y1 - dsm.shape[0] * sy)])
    e0, e1, n0, n1 = int(min(es)) - 5, int(max(es)) + 5, int(min(ns)) - 5, int(max(ns)) + 5
    url = ("https://inspirews.skgeodesy.sk/geoserver/el/ows?service=WCS&version=2.0.1&request=GetCoverage"
           f"&coverageId=el__EL.GridCoverage&subset=N({n0},{n1})&subset=E({e0},{e1})&format=image/tiff")
    with urllib.request.urlopen(url, timeout=120) as r:
        dt = tifffile.imread(io.BytesIO(r.read())).astype(np.float32)
    dt[dt < -1000] = np.nan
    # Resample the DTM onto the DSM grid (nearest, 1 m into 0.5 m).
    rows, cols = np.mgrid[0:dsm.shape[0], 0:dsm.shape[1]]
    px, py = x0 + (cols + 0.5) * sx, y1 - (rows + 0.5) * sy
    e, n = tr2.transform(px.ravel(), py.ravel())
    ci = np.clip(((np.asarray(e) - e0)).astype(int), 0, dt.shape[1] - 1)
    ri = np.clip(((n1 - np.asarray(n))).astype(int), 0, dt.shape[0] - 1)
    dtm = dt[ri, ci].reshape(dsm.shape)
    d = (dsm - dtm)[np.isfinite(dsm) & np.isfinite(dtm)]
    hist, edges = np.histogram(d, bins=np.arange(d.min(), d.max() + 0.25, 0.25))
    offset = edges[hist.argmax()] + 0.125  # DTM (ellipsoid) - Bpv on open ground
    ndsm = dsm - (dtm + offset)
    np.savez_compressed(out, ndsm=ndsm.astype(np.float32), x0=x0, y1=y1, sx=sx, sy=sy, offset=offset)
    print(f"crop {dsm.shape} px, ground offset {offset:.2f} m -> {out}")


def _inside(poly, px, py):
    """Point in polygon (even-odd) for arrays of points; poly = list of rings."""
    ins = np.zeros(px.shape, bool)
    for ring in poly:
        r = np.asarray(ring)
        xa, ya, xb, yb = r[:-1, 0], r[:-1, 1], r[1:, 0], r[1:, 1]
        for i in range(len(xa)):
            c = ((ya[i] > py) != (yb[i] > py)) & (px < (xb[i] - xa[i]) * (py - ya[i]) / (yb[i] - ya[i] + 1e-12) + xa[i])
            ins ^= c
    return ins


def _dist_to_edge(poly, px, py):
    d = np.full(px.shape, np.inf)
    for ring in poly:
        r = np.asarray(ring)
        for (ax, ay), (bx, by) in zip(r[:-1], r[1:]):
            vx, vy = bx - ax, by - ay
            t = np.clip(((px - ax) * vx + (py - ay) * vy) / (vx * vx + vy * vy + 1e-12), 0, 1)
            d = np.minimum(d, np.hypot(px - ax - t * vx, py - ay - t * vy))
    return d


def score(geojson, npz, out=None):
    z = np.load(npz)
    nd, x0, y1, sx, sy = z["ndsm"], float(z["x0"]), float(z["y1"]), float(z["sx"]), float(z["sy"])
    tr = Transformer.from_crs("EPSG:4326", JTSK, always_xy=True)
    rows = []
    for f in json.load(open(geojson, encoding="utf-8"))["features"]:
        p = f["properties"]
        if p.get("layer") != "building" or f["geometry"]["type"] != "Polygon":
            continue
        poly = [[tr.transform(*c) for c in ring] for ring in f["geometry"]["coordinates"]]
        ext = np.asarray(poly[0])
        c0, c1 = int((ext[:, 0].min() - x0) / sx), int((ext[:, 0].max() - x0) / sx) + 1
        r0, r1 = int((y1 - ext[:, 1].max()) / sy), int((y1 - ext[:, 1].min()) / sy) + 1
        if c0 < 0 or r0 < 0 or c1 > nd.shape[1] or r1 > nd.shape[0]:
            continue
        rr, cc = np.mgrid[r0:r1, c0:c1]
        px, py = x0 + (cc + 0.5) * sx, y1 - (rr + 0.5) * sy
        m = _inside(poly, px, py) & (_dist_to_edge(poly, px, py) > 1.0)
        v = nd[rr[m], cc[m]]
        v = v[np.isfinite(v)]
        if v.size < 16:  # under about 4 m2 of usable roof
            continue
        ref = float(np.percentile(v, 90))
        rows.append((p.get("height_source", "default"), float(p["height"]), ref))
    by = {}
    for src in sorted({r[0] for r in rows}) + ["all"]:
        e = np.array([g - r for s, g, r in rows if src in ("all", s)])
        if e.size:
            by[src] = {"n": int(e.size), "bias_m": round(float(e.mean()), 2),
                       "mae_m": round(float(np.abs(e).mean()), 2),
                       "median_abs_m": round(float(np.median(np.abs(e))), 2),
                       "within_2m": round(float((np.abs(e) <= 2).mean()), 3)}
    res = {"metric": "generated total height - lidar p90 nDSM per building mass", "by_source": by}
    print(json.dumps(res, indent=1))
    if out:
        open(out, "w").write(json.dumps(res, indent=1) + "\n")


if __name__ == "__main__":
    {"crop": crop, "score": score}[sys.argv[1]](*sys.argv[2:])
