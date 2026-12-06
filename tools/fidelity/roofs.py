"""Roof colour against an orthophoto (plan-fidelity.md M19).

Reference: basemap.at orthophoto (Austria, CC BY 4.0, "Datenquelle: basemap.at"),
Web Mercator tiles at zoom 19 (about 0.3 m), cached under the tile directory.
Per building mass: orthophoto colour = median of the brighter half of the pixels
inside the footprint shrunk by 1.5 m (shadows, lean); compared with the generated
base colour (`roof_colour` from `terramesh inspect`) as CIE76 delta E in CIELAB.

  python tools/fidelity/roofs.py <inspect.geojson> <tile_cache_dir> [result.json|-] [lon0,lat0,lon1,lat1] [url_template]

With a bbox only masses whose outline centre lies inside it are compared.

Needs numpy, imagecodecs (dev only, not shipped).
"""
import json, math, os, sys, urllib.request
import numpy as np
import imagecodecs

Z = 19
URL = "https://mapsneu.wien.gv.at/basemap/bmaporthofoto30cm/normal/google3857/{z}/{y}/{x}.jpeg"


def merc(lon, lat):
    n = 2 ** Z * 256
    return (lon + 180) / 360 * n, (1 - math.asinh(math.tan(math.radians(lat))) / math.pi) / 2 * n


def tile(cache, tx, ty, url=None):
    p = os.path.join(cache, f"{Z}_{tx}_{ty}.jpeg")
    if not os.path.exists(p):
        u = url or URL
        if u.startswith("wms:"):  # wms:<GetMap base URL>|<layer>, asked for EPSG:3857 tiles
            base, layer = u[4:].split("|")
            r, s = 20037508.342789244, 2 * 20037508.342789244 / 2 ** Z
            x0, y1 = -r + tx * s, r - ty * s
            u = (f"{base}?SERVICE=WMS&REQUEST=GetMap&VERSION=1.3.0&LAYERS={layer}&STYLES=&CRS=EPSG:3857"
                 f"&BBOX={x0:.3f},{y1 - s:.3f},{x0 + s:.3f},{y1:.3f}&WIDTH=256&HEIGHT=256&FORMAT=image/jpeg")
        req = urllib.request.Request(u.format(z=Z, x=tx, y=ty), headers={"User-Agent": "terramesh-fidelity"})
        with urllib.request.urlopen(req, timeout=60) as r:
            open(p, "wb").write(r.read())
    return imagecodecs.jpeg8_decode(open(p, "rb").read())


def lab(rgb):
    c = np.asarray(rgb, float) / 255
    c = np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)
    xyz = c @ np.array([[0.4124, 0.2126, 0.0193], [0.3576, 0.7152, 0.1192], [0.1805, 0.0722, 0.9505]])
    xyz = xyz / np.array([0.95047, 1.0, 1.08883])
    f = np.where(xyz > 0.008856, np.cbrt(xyz), 7.787 * xyz + 16 / 116)
    return np.stack([116 * f[..., 1] - 16, 500 * (f[..., 0] - f[..., 1]), 200 * (f[..., 1] - f[..., 2])], -1)


def main(geojson, cache, out=None, bbox=None, url=None):
    box = [float(v) for v in bbox.split(",")] if bbox else None
    os.makedirs(cache, exist_ok=True)
    sys.path.insert(0, os.path.dirname(__file__))
    from heights import _inside, _dist_to_edge
    m_per_px = 156543.03392 * math.cos(math.radians(48.2)) / 2 ** Z
    tiles, rows = {}, []
    for f in json.load(open(geojson, encoding="utf-8"))["features"]:
        p = f["properties"]
        if p.get("layer") != "building" or f["geometry"]["type"] != "Polygon" or "roof_colour" not in p:
            continue
        ring0 = f["geometry"]["coordinates"][0]
        if box:
            lon = sum(c[0] for c in ring0) / len(ring0)
            lat = sum(c[1] for c in ring0) / len(ring0)
            if not (box[0] <= lon <= box[2] and box[1] <= lat <= box[3]):
                continue
        poly = [[merc(*c[:2]) for c in ring] for ring in f["geometry"]["coordinates"]]
        e = np.asarray(poly[0])
        x0, x1, y0, y1 = int(e[:, 0].min()), int(e[:, 0].max()) + 1, int(e[:, 1].min()), int(e[:, 1].max()) + 1
        if (x1 - x0) * (y1 - y0) > 4_000_000:
            continue
        yy, xx = np.mgrid[y0:y1, x0:x1]
        m = _inside(poly, xx + 0.5, yy + 0.5) & (_dist_to_edge(poly, xx + 0.5, yy + 0.5) > 1.5 / m_per_px)
        if m.sum() < 60:  # under about 5 m2
            continue
        px = []
        for X, Y in zip(xx[m], yy[m]):
            k = (X // 256, Y // 256)
            if k not in tiles:
                tiles[k] = tile(cache, *k, url)
            px.append(tiles[k][Y % 256, X % 256, :3])
        px = np.asarray(px, float)
        lum = px @ [0.2126, 0.7152, 0.0722]
        ortho = np.median(px[lum >= np.median(lum)], axis=0)
        h = p["roof_colour"].lstrip("#")
        gen = [int(h[i:i + 2], 16) for i in (0, 2, 4)]
        rows.append((p.get("roof_colour_source", p.get("roof", "?")), gen, ortho))
    gl, ol = lab([r[1] for r in rows]), lab([r[2] for r in rows])
    de = np.linalg.norm(gl - ol, axis=1)
    res = {"reference": "basemap.at orthophoto z19 (CC BY 4.0)", "masses": len(rows), "tiles": len(tiles),
           "delta_e_median": round(float(np.median(de)), 1), "delta_e_mean": round(float(de.mean()), 1),
           "within_de_10": round(float((de <= 10).mean()), 3),
           "lightness_bias": round(float((gl[:, 0] - ol[:, 0]).mean()), 1),
           "by_source": {k: {"n": int(sum(1 for r in rows if r[0] == k)),
                           "delta_e_median": round(float(np.median(de[[r[0] == k for r in rows]])), 1)}
                       for k in sorted({r[0] for r in rows})}}
    print(json.dumps(res, indent=1))
    if out and out != "-":
        open(out, "w").write(json.dumps(res, indent=1) + "\n")


if __name__ == "__main__":
    main(*sys.argv[1:])
