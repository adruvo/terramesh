//! Surveyed LoD2 buildings (plan-fidelity.md M21, ADR 0024): the real roof
//! and walls replace the extruded OSM footprint where an open LoD2 dataset
//! covers the area: 3DBAG (Netherlands, CC BY 4.0) and the Bavarian LoD2
//! (CityGML 2 km tiles, CC BY 4.0).
//!
//! 3DBAG publishes CityJSON tiles; the tile index is a WFS layer. Coordinates
//! are RD New + NAP (EPSG:7415): they are taken to local metres by an affine
//! fit of the projection over the area, then shifted by the median offset of
//! matched footprints, which absorbs the ~1 m of the 7-parameter datum shift.

use std::io::Read;
use std::time::Duration;

use geo::{Area, Centroid, Contains, Coord, LineString, Polygon, TriangulateEarcut};
use rayon::prelude::*;
use tm_cache::Cache;
use tm_core::{Bbox, DataSource, LatLon, Projection};
use tm_elevation::surface::{Crs, Surface};
use tm_mapdata::MapData;
use tm_mapdata::buildings::Lod2;

const TTL: Duration = Duration::from_secs(180 * 24 * 3600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Bag3d,
    Swiss,
    /// A German state with tiles in the AdV CityGML profile.
    Adv(&'static State),
}

/// A German state's LoD2 download: tiles of `size` km in ETRS89 / UTM (`epsg`),
/// named by the south-west corner in km (`{e}`, `{n}` in `url`). `odd_e`: tile
/// eastings are odd (Baden-Württemberg). A `.zip` URL holds the CityGML inside.
#[derive(Debug, PartialEq, Eq)]
pub struct State {
    id: &'static str,
    epsg: u32,
    size: i64,
    odd_e: bool,
    url: &'static str,
}

/// Registry ids `*-lod2` (ADR 0024, plan-coverage.md M29).
const STATES: [State; 9] = [
    State {
        id: "by-lod2",
        epsg: 25832,
        size: 2,
        odd_e: false,
        url: "https://download1.bayernwolke.de/a/lod2/citygml/{e}_{n}.gml",
    },
    State {
        id: "nrw-lod2",
        epsg: 25832,
        size: 1,
        odd_e: false,
        url: "https://www.opengeodata.nrw.de/produkte/geobasis/3dg/lod2_gml/lod2_gml/LoD2_32_{e}_{n}_1_NW.gml",
    },
    State {
        id: "be-lod2",
        epsg: 25833,
        size: 1,
        odd_e: false,
        url: "https://gdi.berlin.de/data/a_lod2/atom/LoD2_{e}_{n}.zip",
    },
    State {
        id: "bb-lod2",
        epsg: 25833,
        size: 1,
        odd_e: false,
        url: "https://data.geobasis-bb.de/geobasis/daten/3d_gebaeude/lod2_gml/lod2_33{e}-{n}.zip",
    },
    State {
        id: "sn-lod2",
        epsg: 25833,
        size: 2,
        odd_e: false,
        url: "https://geocloud.landesvermessung.sachsen.de/public.php/dav/files/AyJqXpJAZJXomCb/lod2_33{e}_{n}_2_sn_citygml.zip",
    },
    State {
        id: "mv-lod2",
        epsg: 25833,
        size: 2,
        odd_e: false,
        url: "https://www.geodaten-mv.de/dienste/gebaeude_download?index=0&dataset=8397b554-5cb9-4274-8be8-c20490d9a6e8&file=lod2_33_{e}_{n}_2_gml.zip",
    },
    State {
        id: "bw-lod2",
        epsg: 25832,
        size: 2,
        odd_e: true,
        url: "https://opengeodata.lgl-bw.de/data/lod2/LoD2_32_{e}_{n}_2_bw.zip",
    },
    State {
        id: "rp-lod2",
        epsg: 25832,
        size: 2,
        odd_e: false,
        url: "https://geobasis-rlp.de/data/geb3dlo/current/gml/LoD2_32_{e}_{n}_2_RP.gml",
    },
    State {
        id: "ni-lod2",
        epsg: 25832,
        size: 1,
        odd_e: false,
        url: "https://lod2.s3.eu-de.cloud-object-storage.appdomain.cloud/LoD2_32_{e}_{n}_1_ni.gml",
    },
];

impl Source {
    pub fn id(self) -> &'static str {
        match self {
            Source::Bag3d => "nl-3dbag",
            Source::Swiss => "ch-swissbuildings3d",
            Source::Adv(s) => s.id,
        }
    }

    /// Sources whose box holds the area, in registry order (boxes overlap at
    /// borders; the first that returns buildings wins).
    fn for_area(b: &Bbox) -> Vec<Source> {
        let all: Vec<Source> = [Source::Bag3d, Source::Swiss]
            .into_iter()
            .chain(STATES.iter().map(Source::Adv))
            .collect();
        tm_core::sources::for_area(tm_core::sources::Kind::Buildings, b)
            .iter()
            .filter_map(|r| all.iter().copied().find(|s| s.id() == r.id))
            .collect()
    }

    pub fn credit(self) -> DataSource {
        tm_core::sources::get(self.id()).credit()
    }
}

pub struct Applied {
    pub source: Source,
    pub buildings: usize,
    pub matched: usize,
    /// Unmatched masses that took their height from overlapping LoD2 roofs.
    pub heights: usize,
    pub shift: (f64, f64),
}

/// One surveyed building in local metres; z above its own ground level.
#[derive(serde::Serialize, serde::Deserialize)]
struct Surveyed {
    ground: Vec<Polygon<f64>>,
    roof: Vec<[[f64; 3]; 3]>,
    walls: Vec<[[f64; 3]; 3]>,
}

impl Surveyed {
    fn area(&self) -> f64 {
        self.ground.iter().map(|p| p.unsigned_area()).sum()
    }

    fn centroid(&self) -> Option<Coord<f64>> {
        let (mut sx, mut sy, mut sa) = (0.0, 0.0, 0.0);
        for p in &self.ground {
            let (Some(c), a) = (p.centroid(), p.unsigned_area()) else {
                continue;
            };
            sx += c.x() * a;
            sy += c.y() * a;
            sa += a;
        }
        (sa > 0.0).then(|| Coord {
            x: sx / sa,
            y: sy / sa,
        })
    }
}

/// Affine map from projected (RD) metres to local metres, fitted on a grid.
pub(crate) struct Affine([f64; 6]);

impl Affine {
    pub(crate) fn fit(bbox: &Bbox, crs: Crs, proj: &Projection) -> Affine {
        // Least squares on a 4 x 4 grid: local = A * (rd - rd0) + b.
        let mut pts = Vec::new();
        for i in 0..4 {
            for j in 0..4 {
                let lon = bbox.min_lon + (bbox.max_lon - bbox.min_lon) * i as f64 / 3.0;
                let lat = bbox.min_lat + (bbox.max_lat - bbox.min_lat) * j as f64 / 3.0;
                let (x, y) = crs.forward(lon, lat);
                let l = proj.forward(LatLon { lat, lon });
                pts.push((x, y, l.x, l.y));
            }
        }
        let n = pts.len() as f64;
        let (mx, my) = (
            pts.iter().map(|p| p.0).sum::<f64>() / n,
            pts.iter().map(|p| p.1).sum::<f64>() / n,
        );
        let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
        let (mut sxu, mut syu, mut sxv, mut syv, mut su, mut sv) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for &(x, y, u, v) in &pts {
            let (dx, dy) = (x - mx, y - my);
            sxx += dx * dx;
            sxy += dx * dy;
            syy += dy * dy;
            sxu += dx * u;
            syu += dy * u;
            sxv += dx * v;
            syv += dy * v;
            su += u;
            sv += v;
        }
        let det = sxx * syy - sxy * sxy;
        let a = (syy * sxu - sxy * syu) / det;
        let b = (sxx * syu - sxy * sxu) / det;
        let c = (syy * sxv - sxy * syv) / det;
        let d = (sxx * syv - sxy * sxv) / det;
        // u = a (x - mx) + b (y - my) + su / n
        Affine([a, b, su / n - a * mx - b * my, c, d, sv / n - c * mx - d * my])
    }

    pub(crate) fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        let m = &self.0;
        (m[0] * x + m[1] * y + m[2], m[3] * x + m[4] * y + m[5])
    }
}

/// Triangles of a planar 3D polygon (outer ring, then holes).
fn triangulate(rings: &[Vec<[f64; 3]>]) -> Vec<[[f64; 3]; 3]> {
    let outer = match rings.first() {
        Some(r) if r.len() >= 3 => r,
        _ => return Vec::new(),
    };
    // Newell normal of the outer ring.
    let mut n = [0.0f64; 3];
    for (i, p) in outer.iter().enumerate() {
        let q = outer[(i + 1) % outer.len()];
        n[0] += (p[1] - q[1]) * (p[2] + q[2]);
        n[1] += (p[2] - q[2]) * (p[0] + q[0]);
        n[2] += (p[0] - q[0]) * (p[1] + q[1]);
    }
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len < 1e-9 {
        return Vec::new();
    }
    let n = n.map(|c| c / len);
    let d = n[0] * outer[0][0] + n[1] * outer[0][1] + n[2] * outer[0][2];
    // Drop the axis the plane faces most.
    let drop = (0..3)
        .max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs()))
        .unwrap_or(2);
    let (ia, ib) = match drop {
        0 => (1, 2),
        1 => (2, 0),
        _ => (0, 1),
    };
    let ring2 = |r: &Vec<[f64; 3]>| LineString::from(r.iter().map(|p| (p[ia], p[ib])).collect::<Vec<_>>());
    let poly = Polygon::new(
        ring2(outer),
        rings[1..].iter().filter(|r| r.len() >= 3).map(ring2).collect(),
    );
    let lift = |c: Coord<f64>| {
        let mut p = [0.0; 3];
        p[ia] = c.x;
        p[ib] = c.y;
        p[drop] = (d - n[ia] * c.x - n[ib] * c.y) / n[drop];
        p
    };
    poly.earcut_triangles()
        .into_iter()
        .map(|t| {
            let mut tri = [lift(t.v1()), lift(t.v2()), lift(t.v3())];
            // Keep the ring's orientation (outward for CityJSON solids).
            let u = [
                tri[1][0] - tri[0][0],
                tri[1][1] - tri[0][1],
                tri[1][2] - tri[0][2],
            ];
            let v = [
                tri[2][0] - tri[0][0],
                tri[2][1] - tri[0][1],
                tri[2][2] - tri[0][2],
            ];
            let c = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            if c[0] * n[0] + c[1] * n[1] + c[2] * n[2] < 0.0 {
                tri.swap(1, 2);
            }
            tri
        })
        .collect()
}

/// Buildings of one CityJSON tile inside `keep` (local metres).
fn parse_tile(json: &[u8], to_local: &Affine, keep: &geo::Rect<f64>) -> Vec<Surveyed> {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let (sc, tr) = (&v["transform"]["scale"], &v["transform"]["translate"]);
    let f = |a: &serde_json::Value, i: usize| a[i].as_f64().unwrap_or(0.0);
    let (scale, translate) = ([f(sc, 0), f(sc, 1), f(sc, 2)], [f(tr, 0), f(tr, 1), f(tr, 2)]);
    let verts: Vec<[f64; 3]> = v["vertices"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|p| {
                    let x = f(p, 0) * scale[0] + translate[0];
                    let y = f(p, 1) * scale[1] + translate[1];
                    let (lx, ly) = to_local.apply(x, y);
                    [lx, ly, f(p, 2) * scale[2] + translate[2]]
                })
                .collect()
        })
        .unwrap_or_default();
    let objects = &v["CityObjects"];
    let Some(map) = objects.as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for o in map.values().filter(|o| o["type"] == "Building") {
        let Some(base) = o["attributes"]["b3_h_maaiveld"].as_f64() else {
            continue;
        };
        let mut s = Surveyed {
            ground: Vec::new(),
            roof: Vec::new(),
            walls: Vec::new(),
        };
        for child in o["children"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c.as_str())
        {
            let part = &objects[child];
            let Some(g) = part["geometry"]
                .as_array()
                .and_then(|gs| gs.iter().find(|g| g["lod"] == "2.2" && g["type"] == "Solid"))
            else {
                continue;
            };
            let surfaces = g["semantics"]["surfaces"].as_array().cloned().unwrap_or_default();
            let values = &g["semantics"]["values"][0];
            for (i, face) in g["boundaries"][0].as_array().into_iter().flatten().enumerate() {
                let kind = values[i]
                    .as_u64()
                    .and_then(|k| surfaces.get(k as usize))
                    .and_then(|s| s["type"].as_str())
                    .unwrap_or("");
                let rings: Vec<Vec<[f64; 3]>> = face
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|r| {
                        r.as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|k| verts.get(k.as_u64()? as usize))
                            .map(|p| [p[0], p[1], p[2] - base])
                            .collect()
                    })
                    .collect();
                match kind {
                    "GroundSurface" => {
                        let ring = |r: &Vec<[f64; 3]>| {
                            LineString::from(r.iter().map(|p| (p[0], p[1])).collect::<Vec<_>>())
                        };
                        if let Some(outer) = rings.first() {
                            s.ground
                                .push(Polygon::new(ring(outer), rings[1..].iter().map(ring).collect()));
                        }
                    }
                    "RoofSurface" => s.roof.extend(triangulate(&rings)),
                    "WallSurface" | "ClosureSurface" => s.walls.extend(triangulate(&rings)),
                    _ => {}
                }
            }
        }
        if s.roof.is_empty() {
            continue;
        }
        match s.centroid() {
            Some(c) if keep.contains(&c) => out.push(s),
            _ => {}
        }
    }
    out
}

/// The tile bytes as JSON: the server sends `Content-Encoding: gzip`, so the
/// HTTP client may already have unpacked them.
fn gunzip(bytes: &[u8]) -> Option<Vec<u8>> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return Some(bytes.to_vec());
    }
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(bytes).read_to_end(&mut out).ok()?;
    Some(out)
}

/// Buildings of one Bavarian CityGML tile inside `keep` (local metres).
/// `pre` is the window in the file's projected metres (min x, min y, max x, max y):
/// a building whose first point lies outside it is skipped without converting.
fn parse_citygml<R: std::io::BufRead>(
    xml: R,
    to_local: &Affine,
    keep: &geo::Rect<f64>,
    pre: [f64; 4],
    terrain: Option<&Surface>,
) -> Vec<Surveyed> {
    use quick_xml::events::Event;
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        None,
        Ground,
        Wall,
        Roof,
    }
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    // Per building: (kind, rings) of every polygon, absolute z.
    let mut polys: Vec<(Kind, Vec<Vec<[f64; 3]>>)> = Vec::new();
    let mut in_building = 0usize;
    let mut kind = Kind::None;
    let mut in_pos = false;
    let mut skip = false;
    let mut first = true;
    let mut ring_text = String::new();
    // Projected x, y of the building's ground surface vertices.
    let mut ground_xy: Vec<(f64, f64)> = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.local_name().into_inner() {
                // A BuildingPart is measured as a building of its own.
                "Building" | "BuildingPart" => {
                    in_building += 1;
                    if in_building == 1 {
                        polys.clear();
                        ground_xy.clear();
                        skip = false;
                        first = true;
                    }
                }
                "GroundSurface" => kind = Kind::Ground,
                "WallSurface" | "ClosureSurface" => kind = Kind::Wall,
                "RoofSurface" => kind = Kind::Roof,
                "Polygon" if kind != Kind::None && !skip => polys.push((kind, Vec::new())),
                "posList" if kind != Kind::None && !skip => {
                    in_pos = true;
                    ring_text.clear();
                }
                _ => {}
            },
            Ok(Event::Text(t)) if in_pos => {
                let s: &str = t.as_ref();
                ring_text.push_str(s);
            }
            Ok(Event::End(e)) => match e.local_name().into_inner() {
                "posList" if in_pos => {
                    in_pos = false;
                    let v: Vec<f64> = ring_text
                        .split_ascii_whitespace()
                        .filter_map(|s| s.parse().ok())
                        .collect();
                    if first && v.len() >= 2 {
                        first = false;
                        if v[0] < pre[0] || v[0] > pre[2] || v[1] < pre[1] || v[1] > pre[3] {
                            skip = true;
                            polys.clear();
                            continue;
                        }
                    }
                    if kind == Kind::Ground && terrain.is_some() {
                        ground_xy.extend(v.as_chunks::<3>().0.iter().map(|c| (c[0], c[1])));
                    }
                    let mut ring: Vec<[f64; 3]> = v
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .map(|c| {
                            let (x, y) = to_local.apply(c[0], c[1]);
                            [x, y, c[2]]
                        })
                        .collect();
                    if ring.len() > 1 && ring.first() == ring.last() {
                        ring.pop();
                    }
                    if let Some((_, rings)) = polys.last_mut() {
                        rings.push(ring);
                    }
                }
                "GroundSurface" | "WallSurface" | "ClosureSurface" | "RoofSurface" => kind = Kind::None,
                "Building" | "BuildingPart" => {
                    in_building = in_building.saturating_sub(1);
                    if skip {
                        continue;
                    }
                    // The surfaces since the last part ended: a part's own, or the
                    // building's outside its parts.
                    let polys = std::mem::take(&mut polys);
                    let ground_xy = std::mem::take(&mut ground_xy);
                    let base = polys
                        .iter()
                        .filter(|(k, _)| *k == Kind::Ground)
                        .flat_map(|(_, r)| r.iter().flatten())
                        .map(|p| p[2])
                        .fold(f64::MAX, f64::min);
                    if !base.is_finite() || base == f64::MAX {
                        continue;
                    }
                    // Where a terrain model in the same datum is given, the building stands
                    // on the lowest terrain point of its footprint instead (swissBUILDINGS3D
                    // ground surfaces lie about 3 m below the terrain, ADR 0030).
                    let base = terrain
                        .map(|t| {
                            ground_xy
                                .iter()
                                .map(|&(x, y)| f64::from(t.at_xy(x, y)))
                                .filter(|v| v.is_finite())
                                .fold(f64::MAX, f64::min)
                        })
                        .filter(|v| *v < f64::MAX)
                        .unwrap_or(base);
                    let mut s = Surveyed {
                        ground: Vec::new(),
                        roof: Vec::new(),
                        walls: Vec::new(),
                    };
                    for (k, rings) in &polys {
                        let rel: Vec<Vec<[f64; 3]>> = rings
                            .iter()
                            .map(|r| r.iter().map(|p| [p[0], p[1], p[2] - base]).collect())
                            .collect();
                        match k {
                            Kind::Ground => {
                                let ring = |r: &Vec<[f64; 3]>| {
                                    LineString::from(r.iter().map(|p| (p[0], p[1])).collect::<Vec<_>>())
                                };
                                if let Some(outer) = rel.first() {
                                    s.ground
                                        .push(Polygon::new(ring(outer), rel[1..].iter().map(ring).collect()));
                                }
                            }
                            Kind::Roof => s.roof.extend(triangulate(&rel)),
                            Kind::Wall => s.walls.extend(triangulate(&rel)),
                            Kind::None => {}
                        }
                    }
                    if !s.roof.is_empty() && s.centroid().is_some_and(|c| keep.contains(&c)) {
                        out.push(s);
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    out
}

/// Download and parse German state LoD2 CityGML tiles (AdV profile, ETRS89 / UTM 32N)
/// of `size` km over `window`; `url(e, n)` gives the URL and cache path of the tile
/// whose south-west corner is at `e`, `n` km. A missing tile is empty.
fn adv_tiles(
    cache: &Cache,
    window: &Bbox,
    proj: &Projection,
    state: &State,
) -> anyhow::Result<Vec<Surveyed>> {
    let size = state.size;
    let crs = Crs::from_epsg(state.epsg).expect("ETRS89 / UTM");
    let corners = [
        crs.forward(window.min_lon, window.min_lat),
        crs.forward(window.min_lon, window.max_lat),
        crs.forward(window.max_lon, window.min_lat),
        crs.forward(window.max_lon, window.max_lat),
    ];
    // South-west tile corner in km; eastings of odd-easting grids are shifted by 1.
    let km2 = |v: f64, shift: i64| ((v / 1000.0).floor() as i64 - shift).div_euclid(size) * size + shift;
    let se = i64::from(state.odd_e);
    let (e0, e1) = (
        km2(corners.iter().map(|c| c.0).fold(f64::MAX, f64::min), se),
        km2(corners.iter().map(|c| c.0).fold(f64::MIN, f64::max), se),
    );
    let (n0, n1) = (
        km2(corners.iter().map(|c| c.1).fold(f64::MAX, f64::min), 0),
        km2(corners.iter().map(|c| c.1).fold(f64::MIN, f64::max), 0),
    );
    let pre = projected_window(&corners, 100.0);
    let tiles: Vec<(i64, i64)> = (e0..=e1)
        .step_by(size as usize)
        .flat_map(|e| (n0..=n1).step_by(size as usize).map(move |n| (e, n)))
        .collect();
    let to_local = Affine::fit(window, crs, proj);
    let keep = keep_rect(window, proj);
    let parts: Vec<anyhow::Result<Vec<Surveyed>>> = tiles
        .par_iter()
        .map(|(e, n)| {
            let url = state.url.replace("{e}", &e.to_string()).replace("{n}", &n.to_string());
            let zipped = url.contains(".zip");
            let rel = format!("lod2/{}/{e}_{n}.{}", state.id, if zipped { "zip" } else { "gml" });
            let p = match cache.fetch(&url, &rel, TTL) {
                Ok(p) => p,
                Err(tm_cache::CacheError::NotFound(_)) => return Ok(Vec::new()),
                Err(err) => return Err(err.into()),
            };
            if !zipped {
                let f = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(&p)?);
                return Ok(parse_citygml(f, &to_local, &keep, pre, None));
            }
            // Some servers answer a missing tile with a page instead of a 404.
            let mut zip = match zip::ZipArchive::new(std::fs::File::open(&p)?) {
                Ok(z) => z,
                Err(err) => {
                    tracing::warn!(source = state.id, tile = %rel, error = %err, "LoD2 tile is not a zip, skipped");
                    return Ok(Vec::new());
                }
            };
            let mut out = Vec::new();
            for i in 0..zip.len() {
                let entry = zip.by_index(i)?;
                let name = entry.name().to_ascii_lowercase();
                if name.ends_with(".gml") || name.ends_with(".xml") {
                    let r = std::io::BufReader::with_capacity(1 << 20, entry);
                    out.extend(parse_citygml(r, &to_local, &keep, pre, None));
                }
            }
            Ok(out)
        })
        .collect();
    let mut out = Vec::new();
    for p in parts {
        out.extend(p?);
    }
    Ok(out)
}

/// Bounds of projected corners grown by `pad` metres.
fn projected_window(c: &[(f64, f64); 4], pad: f64) -> [f64; 4] {
    [
        c.iter().map(|p| p.0).fold(f64::MAX, f64::min) - pad,
        c.iter().map(|p| p.1).fold(f64::MAX, f64::min) - pad,
        c.iter().map(|p| p.0).fold(f64::MIN, f64::max) + pad,
        c.iter().map(|p| p.1).fold(f64::MIN, f64::max) + pad,
    ]
}

/// swissBUILDINGS3D 3.0 (CityGML per map sheet, LV95, zipped) over `window`;
/// the newest edition of each sheet, streamed from the zip.
fn swiss(cache: &Cache, window: &Bbox, proj: &Projection) -> anyhow::Result<Vec<Surveyed>> {
    let crs = Crs::Lv95;
    let corners = [
        crs.forward(window.min_lon, window.min_lat),
        crs.forward(window.min_lon, window.max_lat),
        crs.forward(window.max_lon, window.min_lat),
        crs.forward(window.max_lon, window.max_lat),
    ];
    let pre = projected_window(&corners, 100.0);
    let url = format!(
        "https://data.geo.admin.ch/api/stac/v0.9/collections/ch.swisstopo.swissbuildings3d_3_0/items?bbox={:.5},{:.5},{:.5},{:.5}&limit=100",
        window.min_lon, window.min_lat, window.max_lon, window.max_lat
    );
    let key = format!(
        "lod2/swiss/index/{:.5}_{:.5}_{:.5}_{:.5}.json",
        window.min_lon, window.min_lat, window.max_lon, window.max_lat
    );
    let index: serde_json::Value = serde_json::from_slice(&std::fs::read(cache.fetch(&url, &key, TTL)?)?)?;
    // Newest CityGML per sheet: item ids are swissbuildings3d_3_0_{year}_{sheet}.
    let mut sheets: std::collections::BTreeMap<String, (String, String)> = Default::default();
    for f in index["features"].as_array().into_iter().flatten() {
        let Some(id) = f["id"].as_str() else { continue };
        let mut parts = id.rsplitn(2, '_');
        let (Some(sheet), Some(rest)) = (parts.next(), parts.next()) else {
            continue;
        };
        let Some(year) = rest.rsplit('_').next() else {
            continue;
        };
        let Some(href) = f["assets"]
            .as_object()
            .and_then(|a| a.iter().find(|(k, _)| k.ends_with(".citygml.zip")))
            .and_then(|(_, a)| a["href"].as_str())
        else {
            continue;
        };
        let e = sheets
            .entry(sheet.to_string())
            .or_insert((String::new(), String::new()));
        if year > e.0.as_str() {
            *e = (year.to_string(), href.to_string());
        }
    }
    let to_local = Affine::fit(window, crs, proj);
    let keep = keep_rect(window, proj);
    let terrain = match swiss_terrain(cache, window) {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!(error = %e, "swissALTI3D unavailable, LoD2 ground surfaces used");
            None
        }
    };
    let parts: Vec<anyhow::Result<Vec<Surveyed>>> = sheets
        .par_iter()
        .map(|(sheet, (year, href))| {
            let p = cache.fetch(href, &format!("lod2/swiss/{year}_{sheet}.citygml.zip"), TTL)?;
            let mut zip = zip::ZipArchive::new(std::fs::File::open(&p)?)?;
            let mut out = Vec::new();
            for i in 0..zip.len() {
                let entry = zip.by_index(i)?;
                if entry.name().ends_with(".gml") {
                    let r = std::io::BufReader::with_capacity(1 << 20, entry);
                    out.extend(parse_citygml(r, &to_local, &keep, pre, terrain.as_ref()));
                }
            }
            Ok(out)
        })
        .collect();
    let mut out = Vec::new();
    for p in parts {
        out.extend(p?);
    }
    Ok(out)
}

/// swissALTI3D terrain (2 m COG per km, LV95, same height datum as swissBUILDINGS3D)
/// over `window`, the newest year per tile.
fn swiss_terrain(cache: &Cache, window: &Bbox) -> anyhow::Result<Option<Surface>> {
    let url = format!(
        "https://data.geo.admin.ch/api/stac/v0.9/collections/ch.swisstopo.swissalti3d/items?bbox={:.5},{:.5},{:.5},{:.5}&limit=100",
        window.min_lon, window.min_lat, window.max_lon, window.max_lat
    );
    let key = format!(
        "lod2/swiss/alti/{:.5}_{:.5}_{:.5}_{:.5}.json",
        window.min_lon, window.min_lat, window.max_lon, window.max_lat
    );
    let index: serde_json::Value = serde_json::from_slice(&std::fs::read(cache.fetch(&url, &key, TTL)?)?)?;
    // Tile ("2680-1248") -> (year, 2 m GeoTIFF URL); ids are swissalti3d_{year}_{tile}.
    let mut tiles: std::collections::BTreeMap<String, (String, String)> = Default::default();
    for f in index["features"].as_array().into_iter().flatten() {
        let Some(id) = f["id"].as_str() else { continue };
        let mut parts = id.rsplitn(3, '_');
        let (Some(tile), Some(year)) = (parts.next(), parts.next()) else {
            continue;
        };
        let Some(href) = f["assets"]
            .as_object()
            .and_then(|a| a.iter().find(|(k, _)| k.ends_with("_2_2056_5728.tif")))
            .and_then(|(_, a)| a["href"].as_str())
        else {
            continue;
        };
        let e = tiles
            .entry(tile.to_string())
            .or_insert((String::new(), String::new()));
        if year > e.0.as_str() {
            *e = (year.to_string(), href.to_string());
        }
    }
    let mut parts = Vec::new();
    for (tile, (year, href)) in &tiles {
        let p = cache.fetch(href, &format!("lod2/swiss/alti/{year}_{tile}_2m.tif"), TTL)?;
        if let Some(s) = tm_elevation::surface::read_surface(&p, window, Some(2056))? {
            parts.push(s);
        }
    }
    Ok(tm_elevation::surface::mosaic(parts))
}

fn keep_rect(window: &Bbox, proj: &Projection) -> geo::Rect<f64> {
    let a = proj.forward(LatLon {
        lat: window.min_lat,
        lon: window.min_lon,
    });
    let b = proj.forward(LatLon {
        lat: window.max_lat,
        lon: window.max_lon,
    });
    geo::Rect::new(Coord { x: a.x, y: a.y }, Coord { x: b.x, y: b.y })
}

/// Download and parse the 3DBAG tiles over `window`.
fn bag3d(cache: &Cache, window: &Bbox, proj: &Projection) -> anyhow::Result<Vec<Surveyed>> {
    let crs = Crs::RdNew;
    let corners = [
        crs.forward(window.min_lon, window.min_lat),
        crs.forward(window.min_lon, window.max_lat),
        crs.forward(window.max_lon, window.min_lat),
        crs.forward(window.max_lon, window.max_lat),
    ];
    let x0 = corners.iter().map(|c| c.0).fold(f64::MAX, f64::min).floor();
    let x1 = corners.iter().map(|c| c.0).fold(f64::MIN, f64::max).ceil();
    let y0 = corners.iter().map(|c| c.1).fold(f64::MAX, f64::min).floor();
    let y1 = corners.iter().map(|c| c.1).fold(f64::MIN, f64::max).ceil();
    let index_url = format!(
        "https://data.3dbag.nl/api/BAG3D/wfs?service=WFS&version=2.0.0&request=GetFeature&typeNames=BAG3D:tiles&outputFormat=application/json&bbox={x0},{y0},{x1},{y1}"
    );
    let path = cache.fetch(
        &index_url,
        &format!("lod2/3dbag/index/{x0}_{y0}_{x1}_{y1}.json"),
        TTL,
    )?;
    let index: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
    let tiles: Vec<(String, String)> = index["features"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let p = &f["properties"];
            Some((
                p["tile_id"].as_str()?.replace('/', "-"),
                p["cj_download"].as_str()?.to_string(),
            ))
        })
        .collect();
    let to_local = Affine::fit(window, crs, proj);
    let keep = keep_rect(window, proj);
    let parts: Vec<anyhow::Result<Vec<Surveyed>>> = tiles
        .par_iter()
        .map(|(id, url)| {
            let p = cache.fetch(url, &format!("lod2/3dbag/tiles/{id}.city.json"), TTL)?;
            let json =
                gunzip(&std::fs::read(&p)?).ok_or_else(|| anyhow::anyhow!("3DBAG tile {id}: bad gzip"))?;
            Ok(parse_tile(&json, &to_local, &keep))
        })
        .collect();
    let mut out = Vec::new();
    for p in parts {
        out.extend(p?);
    }
    Ok(out)
}

/// Replace matched OSM buildings' geometry with surveyed LoD2 surfaces.
pub fn apply(map: &mut MapData, cache: &Cache, bbox: &Bbox, proj: &Projection) -> Option<Applied> {
    let mut picked = None;
    for source in Source::for_area(bbox) {
        // Parsed buildings per source and area (the Swiss sheets are GBs of XML).
        let key = format!(
            "{}_{:.6}_{:.6}_{:.6}_{:.6}_v3",
            source.id(),
            bbox.min_lon,
            bbox.min_lat,
            bbox.max_lon,
            bbox.max_lat
        );
        let got = match cache.get_derived::<Vec<Surveyed>>("lod2", &key) {
            Some(s) => Ok(s),
            None => {
                let got = match source {
                    Source::Bag3d => bag3d(cache, bbox, proj),
                    Source::Adv(s) => adv_tiles(cache, bbox, proj, s),
                    Source::Swiss => swiss(cache, bbox, proj),
                };
                if let Ok(s) = &got
                    && let Err(e) = cache.put_derived("lod2", &key, s)
                {
                    tracing::debug!(error = %e, "LoD2 cache not written");
                }
                got
            }
        };
        match got {
            Ok(s) if !s.is_empty() => {
                picked = Some((source, s));
                break;
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, ?source, "LoD2 buildings unavailable"),
        }
    }
    let (source, mut surveyed) = picked?;
    let found = surveyed.len();
    // OSM outline that contains a point (grid index on outline bounds).
    let cell = 50.0;
    let mut grid: std::collections::HashMap<(i64, i64), Vec<usize>> = Default::default();
    for (k, b) in map.buildings.iter().enumerate() {
        if let Some(r) = geo::BoundingRect::bounding_rect(&b.outline) {
            for gx in (r.min().x / cell).floor() as i64..=(r.max().x / cell).floor() as i64 {
                for gy in (r.min().y / cell).floor() as i64..=(r.max().y / cell).floor() as i64 {
                    grid.entry((gx, gy)).or_default().push(k);
                }
            }
        }
    }
    let owner = |c: Coord<f64>| -> Option<usize> {
        grid.get(&((c.x / cell).floor() as i64, (c.y / cell).floor() as i64))?
            .iter()
            .copied()
            .find(|&k| map.buildings[k].outline.contains(&c))
    };
    // Global shift: median offset of one-to-one footprint matches.
    let mut dx = Vec::new();
    let mut dy = Vec::new();
    for s in &surveyed {
        let Some(c) = s.centroid() else { continue };
        let Some(k) = owner(c) else { continue };
        let o = &map.buildings[k].outline;
        let ratio = s.area() / o.unsigned_area().max(1e-9);
        if (0.85..1.18).contains(&ratio)
            && let Some(oc) = o.centroid()
        {
            dx.push(oc.x() - c.x);
            dy.push(oc.y() - c.y);
        }
    }
    let median = |v: &mut Vec<f64>| {
        if v.len() < 5 {
            return 0.0;
        }
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let mut shift = (median(&mut dx), median(&mut dy));
    if shift.0.hypot(shift.1) > 5.0 {
        shift = (0.0, 0.0);
    }
    for s in &mut surveyed {
        for p in &mut s.ground {
            geo::Translate::translate_mut(p, shift.0, shift.1);
        }
        for t in s.roof.iter_mut().chain(s.walls.iter_mut()) {
            for p in t.iter_mut() {
                p[0] += shift.0;
                p[1] += shift.1;
            }
        }
    }
    // Group surveyed buildings by the OSM building they stand in.
    let mut by_osm: std::collections::HashMap<usize, Vec<usize>> = Default::default();
    for (i, s) in surveyed.iter().enumerate() {
        if let Some(k) = s.centroid().and_then(owner) {
            by_osm.entry(k).or_default().push(i);
        }
    }
    let mut matched = 0;
    let mut done = vec![false; map.buildings.len()];
    for (k, ids) in by_osm {
        let b = &mut map.buildings[k];
        let area: f64 = ids.iter().map(|&i| surveyed[i].area()).sum();
        let ratio = area / b.outline.unsigned_area().max(1e-9);
        if !(0.7..1.4).contains(&ratio) || b.masses.is_empty() {
            continue;
        }
        let mut l = Lod2::default();
        for &i in &ids {
            l.roof.extend_from_slice(&surveyed[i].roof);
            l.walls.extend_from_slice(&surveyed[i].walls);
        }
        let mut zs: Vec<f64> = l.roof.iter().flat_map(|t| t.iter().map(|p| p[2])).collect();
        zs.sort_by(f64::total_cmp);
        let (eave, top) = (zs[zs.len() / 10].max(1.0), zs[zs.len() - 1].max(1.0));
        let mut m = b.masses.swap_remove(0);
        b.masses.clear();
        m.footprint = b.outline.clone();
        m.base = 0.0;
        m.wall_top = eave;
        m.roof.height = (top - eave).max(0.0);
        m.height_source = tm_mapdata::Provenance::Measured;
        m.lod2 = Some(Box::new(l));
        b.masses.push(m);
        matched += 1;
        done[k] = true;
    }
    let heights = transfer_heights(map, &surveyed, &done);
    Some(Applied {
        source,
        buildings: found,
        matched,
        heights,
        shift,
    })
}

/// OSM masses whose building got no LoD2 geometry (OSM and the LoD2 split the block
/// differently) and that have no measured height yet take their height from the
/// surveyed building covering most of their footprint (at least half): the 90th
/// percentile of its roof points over the footprint, with the OSM roof shape kept,
/// as in the surface-model measurement (ADR 0021).
fn transfer_heights(map: &mut MapData, surveyed: &[Surveyed], done: &[bool]) -> usize {
    use geo::{BooleanOps, BoundingRect};
    let cell = 50.0;
    let mut grid: std::collections::HashMap<(i64, i64), Vec<usize>> = Default::default();
    for (i, s) in surveyed.iter().enumerate() {
        for p in &s.ground {
            if let Some(r) = p.bounding_rect() {
                for gx in (r.min().x / cell).floor() as i64..=(r.max().x / cell).floor() as i64 {
                    for gy in (r.min().y / cell).floor() as i64..=(r.max().y / cell).floor() as i64 {
                        let v = grid.entry((gx, gy)).or_default();
                        if v.last() != Some(&i) {
                            v.push(i);
                        }
                    }
                }
            }
        }
    }
    let mut n = 0;
    for (k, b) in map.buildings.iter_mut().enumerate() {
        if done[k] {
            continue;
        }
        for m in &mut b.masses {
            if m.height_source == tm_mapdata::Provenance::Measured || m.base > 0.0 {
                continue;
            }
            let Some(r) = m.footprint.bounding_rect() else {
                continue;
            };
            let area = m.footprint.unsigned_area();
            if area < 1.0 {
                continue;
            }
            let mut cand: Vec<usize> = Vec::new();
            for gx in (r.min().x / cell).floor() as i64..=(r.max().x / cell).floor() as i64 {
                for gy in (r.min().y / cell).floor() as i64..=(r.max().y / cell).floor() as i64 {
                    cand.extend(grid.get(&(gx, gy)).into_iter().flatten());
                }
            }
            cand.sort_unstable();
            cand.dedup();
            let best = cand
                .iter()
                .map(|&i| {
                    let a: f64 = surveyed[i]
                        .ground
                        .iter()
                        .map(|g| g.intersection(&m.footprint).unsigned_area())
                        .sum();
                    (i, a)
                })
                .max_by(|x, y| x.1.total_cmp(&y.1).then(y.0.cmp(&x.0)));
            let Some((i, a)) = best else { continue };
            if a < 0.5 * area {
                continue;
            }
            // Roof points over the footprint (triangle centres), else the whole roof.
            let over: Vec<f64> = surveyed[i]
                .roof
                .iter()
                .filter(|t| {
                    let c = Coord {
                        x: (t[0][0] + t[1][0] + t[2][0]) / 3.0,
                        y: (t[0][1] + t[1][1] + t[2][1]) / 3.0,
                    };
                    m.footprint.contains(&c)
                })
                .flat_map(|t| t.iter().map(|p| p[2]))
                .collect();
            let mut zs = if over.len() >= 3 {
                over
            } else {
                surveyed[i]
                    .roof
                    .iter()
                    .flat_map(|t| t.iter().map(|p| p[2]))
                    .collect()
            };
            if zs.is_empty() {
                continue;
            }
            zs.sort_by(f64::total_cmp);
            let total = zs[((zs.len() as f64 * 0.9) as usize).min(zs.len() - 1)];
            if !(2.0..=500.0).contains(&total) {
                continue;
            }
            if m.roof.height > 0.6 * total {
                m.roof.height = 0.4 * total;
            }
            m.wall_top = total - m.roof.height;
            m.height_source = tm_mapdata::Provenance::Measured;
            n += 1;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangulates_a_sloped_quad_in_its_plane() {
        let ring = vec![[0.0, 0.0, 3.0], [4.0, 0.0, 3.0], [4.0, 2.0, 5.0], [0.0, 2.0, 5.0]];
        let t = triangulate(&[ring]);
        assert_eq!(t.len(), 2);
        for tri in &t {
            for p in tri {
                assert!((p[2] - (3.0 + p[1])).abs() < 1e-9);
            }
            // Same orientation as the ring (normal with +z component).
            let u = [tri[1][0] - tri[0][0], tri[1][1] - tri[0][1]];
            let v = [tri[2][0] - tri[0][0], tri[2][1] - tri[0][1]];
            assert!(u[0] * v[1] - u[1] * v[0] > 0.0);
        }
    }

    #[test]
    fn triangulates_a_vertical_wall() {
        let ring = vec![[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [5.0, 0.0, 3.0], [0.0, 0.0, 3.0]];
        assert_eq!(triangulate(&[ring]).len(), 2);
    }
}
