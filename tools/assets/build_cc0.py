"""Build the bundled CC0 material set (ADR 0019) from ambientCG 1K JPG downloads.

Run once when the set changes:
    python tools/assets/build_cc0.py <download dir>
The download dir holds one folder per asset as unzipped from
https://ambientcg.com/get?file=<Asset>_1K-JPG.zip (all CC0 1.0).

Each texture is repeated a whole number of times so its real size fits the
metric UVs of the mesh it is used on (no seams), then written as 1024 px JPEG:
albedo, OpenGL normal map and glTF metallic-roughness (G roughness, B metal).
"""
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageOps, ImageStat

SRC = Path(sys.argv[1])
OUT = Path(__file__).resolve().parents[2] / "crates" / "tm-export" / "assets" / "cc0"

# kind: (asset, real size of one asset tile in m, metres the output tile covers
#        across and along, neutral = make albedo grey so the OSM colour tints it)
SET = {
    "asphalt": ("Asphalt033", 2.5, (4.0, 4.0), False),
    "lanes": ("Asphalt033", 2.5, (3.5, 8.0), False),
    "paving": ("PavingStones150", 0.9, (4.0, 4.0), False),
    "sidewalk": ("PavingStones119", 1.15, (2.0, 2.0), False),
    "gravel": ("Gravel043", 1.6, (4.0, 4.0), False),
    "concrete": ("Concrete049", 1.1, (4.0, 4.0), False),
    "roof_tiles": ("RoofingTiles014A", 2.9, (4.0, 4.0), True),
    "roof_slate": ("RoofingTiles001", 2.0, (4.0, 4.0), True),
}


def load(asset, part):
    return Image.open(SRC / asset / f"{asset}_1K-JPG_{part}.jpg")


def tiled(img, size_m, cover):
    """Repeat to cover (u, v) metres with whole repeats, scaled to 1024 px on the long side."""
    nu = max(1, round(cover[0] / size_m))
    nv = max(1, round(cover[1] / size_m))
    w, h = img.size
    big = Image.new(img.mode, (w * nu, h * nv))
    for i in range(nu):
        for j in range(nv):
            big.paste(img, (i * w, j * h))
    long = max(cover)
    px = (round(1024 * cover[0] / long), round(1024 * cover[1] / long))
    return big.resize(px, Image.LANCZOS)


def neutral(img):
    """Grey with the original luminance, mean 0.85: the material colour tints it."""
    g = ImageOps.grayscale(img)
    m = ImageStat.Stat(g).mean[0] or 1.0
    g = g.point(lambda v: min(255, round(v * 0.85 * 255 / m)))
    return Image.merge("RGB", (g, g, g))


def lane_marks(img, cover):
    """Dashed lane borders at u = 0 and u = 1: 3 m dash, 5 m gap, 15 cm wide."""
    d = ImageDraw.Draw(img)
    w, h = img.size
    half = round(0.075 / cover[0] * w)
    dash = round(3.0 / cover[1] * h)
    for x0, x1 in ((0, half), (w - half, w)):
        d.rectangle((x0, 0, x1 - 1, dash - 1), fill=(222, 222, 214))
    return img


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for kind, (asset, size, cover, grey) in SET.items():
        col = tiled(load(asset, "Color").convert("RGB"), size, cover)
        if grey:
            col = neutral(col)
        if kind == "lanes":
            col = lane_marks(col, cover)
        nrm = tiled(load(asset, "NormalGL").convert("RGB"), size, cover)
        rough = tiled(load(asset, "Roughness").convert("L"), size, cover)
        zero = Image.new("L", rough.size, 0)
        occ = Image.new("L", rough.size, 255)
        mr = Image.merge("RGB", (occ, rough, zero))
        col.save(OUT / f"{kind}_albedo.jpg", quality=86, optimize=True)
        nrm.save(OUT / f"{kind}_normal.jpg", quality=90, optimize=True)
        mr.save(OUT / f"{kind}_mr.jpg", quality=86, optimize=True)
        print(kind, asset, col.size)


main()
