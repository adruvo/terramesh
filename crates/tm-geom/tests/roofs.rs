//! Golden tests for every roof shape and a time-boxed fuzzer.
//!
//! Golden: `cargo test -p tm-geom --test roofs`; after an intended change,
//! `UPDATE_GOLDEN=1 cargo test -p tm-geom --test roofs` rewrites
//! `tests/golden/roofs.txt` (review the diff).
//!
//! Fuzz: `TERRAMESH_FUZZ_SECS=3600 cargo test --release -p tm-geom --test roofs fuzz -- --ignored --nocapture`.

use geo::{Area, Coord, LineString, Polygon, polygon};
use geo_straight_skeleton::Skeleton;
use tm_core::Local;
use tm_geom::building::mass_meshes;
use tm_geom::roof::{radial_roof, skeleton_roof};
use tm_mapdata::{Mass, Roof, RoofShape};

const SHAPES: [RoofShape; 12] = [
    RoofShape::Flat,
    RoofShape::Skillion,
    RoofShape::Gabled,
    RoofShape::HalfHipped,
    RoofShape::Hipped,
    RoofShape::Pyramidal,
    RoofShape::Gambrel,
    RoofShape::Mansard,
    RoofShape::Saltbox,
    RoofShape::Dome,
    RoofShape::Onion,
    RoofShape::Round,
];

fn footprints() -> Vec<(&'static str, Polygon<f64>)> {
    let octagon: Vec<(f64, f64)> = (0..8)
        .map(|i| {
            let a = i as f64 * std::f64::consts::FRAC_PI_4 + 0.3;
            (8.0 * a.cos(), 8.0 * a.sin())
        })
        .collect();
    vec![
        (
            "rect",
            polygon![(x: 0.0, y: 0.0), (x: 16.0, y: 0.0), (x: 16.0, y: 9.0), (x: 0.0, y: 9.0)],
        ),
        (
            "l",
            polygon![(x: 0.0, y: 0.0), (x: 20.0, y: 0.0), (x: 20.0, y: 8.0), (x: 8.0, y: 8.0), (x: 8.0, y: 20.0), (x: 0.0, y: 20.0)],
        ),
        (
            "t",
            polygon![(x: 0.0, y: 10.0), (x: 8.0, y: 10.0), (x: 8.0, y: 0.0), (x: 16.0, y: 0.0), (x: 16.0, y: 10.0), (x: 24.0, y: 10.0), (x: 24.0, y: 18.0), (x: 0.0, y: 18.0)],
        ),
        ("octagon", Polygon::new(LineString::from(octagon), vec![])),
        (
            "courtyard",
            Polygon::new(
                LineString::from(vec![(0.0, 0.0), (40.0, 0.0), (40.0, 30.0), (0.0, 30.0)]),
                vec![LineString::from(vec![
                    (12.0, 10.0),
                    (12.0, 20.0),
                    (28.0, 20.0),
                    (28.0, 10.0),
                ])],
            ),
        ),
    ]
}

fn mass(fp: Polygon<f64>, shape: RoofShape) -> Mass {
    Mass {
        osm_id: 1,
        footprint: fp,
        base: 0.0,
        wall_top: 6.0,
        roof: Roof {
            shape,
            height: if shape == RoofShape::Flat { 0.0 } else { 4.0 },
            direction: None,
            across: None,
            colour: None,
            material: None,
            tagged: true,
            colour_source: Default::default(),
        },
        colour: None,
        material: None,
        levels: None,
        height_source: Default::default(),
        lod2: None,
    }
}

/// Stable summary of a mesh: triangle count, covered area, top, roof volume proxy.
fn summary(m: &tm_geom::mesh::Mesh) -> String {
    let mut area = 0.0f64;
    let mut vol = 0.0f64;
    let mut top = f32::MIN;
    for t in m.indices.chunks(3) {
        let p = |i: u32| m.positions[i as usize];
        let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
        let cross = ((b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2])) as f64 / 2.0;
        area += cross.abs();
        vol += cross.abs() * ((a[1] + b[1] + c[1]) / 3.0 - 6.0) as f64;
        top = top.max(a[1]).max(b[1]).max(c[1]);
    }
    format!(
        "tris {} area {:.1} top {:.2} vol {:.0}",
        m.indices.len() / 3,
        area,
        top,
        vol
    )
}

#[test]
fn golden() {
    let mut out = String::new();
    for (name, fp) in footprints() {
        for shape in SHAPES {
            let (walls, roof) = mass_meshes(&mass(fp.clone(), shape), 0.0, Local::new(0.0, 0.0));
            assert!(!roof.is_empty(), "{name} {shape:?}: empty roof");
            // The roof covers the footprint (radial onion roofs overhang).
            let want = fp.unsigned_area();
            let s = summary(&roof);
            let area: f64 = s.split(' ').nth(3).unwrap().parse().unwrap();
            if shape != RoofShape::Onion {
                assert!(
                    (area - want).abs() < want * 0.03 + 1.0,
                    "{name} {shape:?}: area {area} vs {want}"
                );
            }
            out += &format!(
                "{name:9} {:11} roof {s} | walls tris {}\n",
                format!("{shape:?}"),
                walls.indices.len() / 3
            );
        }
    }
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/roofs.txt");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(path, &out).unwrap();
        return;
    }
    let want = std::fs::read_to_string(path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    if want != out {
        for (a, b) in want.lines().zip(out.lines()).filter(|(a, b)| a != b) {
            eprintln!("- {a}\n+ {b}");
        }
        panic!("roof golden output changed; rerun with UPDATE_GOLDEN=1 if intended");
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn n(&mut self, k: usize) -> usize {
        (self.next() % k as u64) as usize
    }
}

/// Random footprints: star-shaped, rectilinear walks, near-degenerate and with holes.
fn random_polygon(r: &mut Rng) -> Polygon<f64> {
    let ring = |r: &mut Rng, cx: f64, cy: f64, rad: f64, n: usize| -> Vec<Coord<f64>> {
        let mut c: Vec<Coord<f64>> = (0..n)
            .map(|i| {
                let a = i as f64 / n as f64 * std::f64::consts::TAU;
                let d = rad * (0.4 + 0.6 * r.f());
                Coord {
                    x: cx + d * a.cos(),
                    y: cy + d * a.sin(),
                }
            })
            .collect();
        c.push(c[0]);
        c
    };
    match r.n(5) {
        0 => {
            let n = 3 + r.n(40);
            Polygon::new(LineString::new(ring(r, 0.0, 0.0, 30.0, n)), vec![])
        }
        1 => {
            // Rectilinear: snap a star to a grid of 1 m, both axes alternating.
            let n = 4 + 2 * r.n(12);
            let mut c = Vec::new();
            let (mut x, mut y) = (0.0f64, 0.0f64);
            for i in 0..n / 2 {
                let a = i as f64 / (n / 2) as f64 * std::f64::consts::TAU;
                let (nx, ny) = (
                    (20.0 * a.cos()).round() + r.n(6) as f64,
                    (20.0 * a.sin()).round() + r.n(6) as f64,
                );
                c.push(Coord { x, y });
                c.push(Coord { x: nx, y });
                x = nx;
                y = ny;
                c.push(Coord { x, y: ny });
            }
            c.push(c[0]);
            Polygon::new(LineString::new(c), vec![])
        }
        2 => {
            // Rectangle with jittered, nearly collinear points along its sides.
            let (w, h) = (5.0 + 40.0 * r.f(), 3.0 + 20.0 * r.f());
            let mut c = Vec::new();
            for (ax, ay, bx, by) in [
                (0.0, 0.0, w, 0.0),
                (w, 0.0, w, h),
                (w, h, 0.0, h),
                (0.0, h, 0.0, 0.0),
            ] {
                let k = r.n(4);
                for j in 0..=k {
                    let f = j as f64 / (k + 1) as f64;
                    let e = (r.f() - 0.5) * 1e-3 * r.n(2) as f64;
                    c.push(Coord {
                        x: ax + (bx - ax) * f + e,
                        y: ay + (by - ay) * f + e,
                    });
                }
            }
            c.push(c[0]);
            Polygon::new(LineString::new(c), vec![])
        }
        3 => {
            let (n, k) = (8 + r.n(20), 3 + r.n(8));
            let outer = ring(r, 0.0, 0.0, 40.0, n);
            let mut hole = ring(r, 0.0, 0.0, 10.0, k);
            hole.reverse();
            Polygon::new(LineString::new(outer), vec![LineString::new(hole)])
        }
        _ => {
            // Large coordinates as in projected city data, tiny buildings.
            let (ox, oy) = (5000.0 * r.f(), 5000.0 * r.f());
            let (rad, n) = (2.0 + 10.0 * r.f(), 4 + r.n(10));
            Polygon::new(LineString::new(ring(r, ox, oy, rad, n)), vec![])
        }
    }
}

#[test]
#[ignore]
fn fuzz() {
    let secs: u64 = std::env::var("TERRAMESH_FUZZ_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);
    let seed: u64 = std::env::var("TERRAMESH_FUZZ_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0x9e37_79b9);
    let start = std::time::Instant::now();
    let mut r = Rng(seed);
    let (mut cases, mut skeleton_ok, mut roofs_ok) = (0u64, 0u64, 0u64);
    while start.elapsed().as_secs() < secs {
        let fp = random_polygon(&mut r);
        let rings: Vec<Vec<[f64; 2]>> = std::iter::once(fp.exterior())
            .chain(fp.interiors())
            .map(|l| l.0.iter().map(|c| [c.x, c.y]).collect())
            .collect();
        // The crate itself must not panic (errors are fine).
        if Skeleton::build(&rings).is_ok() {
            skeleton_ok += 1;
        }
        let shape = SHAPES[r.n(SHAPES.len())];
        let h = 0.5 + 8.0 * r.f();
        if skeleton_roof(&fp, shape, h).is_some() | radial_roof(&fp, shape, h).is_some() {
            roofs_ok += 1;
        }
        let _ = mass_meshes(&mass(fp, shape), 0.0, Local::new(0.0, 0.0));
        cases += 1;
    }
    eprintln!(
        "fuzz: {cases} cases in {secs} s, skeleton ok {skeleton_ok}, roofs built {roofs_ok}, seed {seed}"
    );
}
