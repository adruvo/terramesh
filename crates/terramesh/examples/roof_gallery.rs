//! Writes a GLB with every roof shape on several footprints, for screenshots
//! and visual review: `cargo run --release --example roof_gallery -- out.glb`.
//! Rows: rectangle, L, T, octagon, courtyard; columns: the roof shapes.
//! A second argument `l` writes only the L footprint with the pitched shapes
//! (the known failure case of other generators).

use geo::{LineString, Polygon, polygon};
use tm_core::Local;
use tm_export::{GlbBuilder, MaterialDesc};
use tm_geom::building::mass_meshes;
use tm_mapdata::{Mass, Roof, RoofShape};

fn main() -> anyhow::Result<()> {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "roof_gallery.glb".into());
    let shapes = [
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
    let octagon: Vec<(f64, f64)> = (0..8)
        .map(|i| {
            let a = i as f64 * std::f64::consts::FRAC_PI_4 + 0.3;
            (10.0 + 9.0 * a.cos(), 10.0 + 9.0 * a.sin())
        })
        .collect();
    let footprints: Vec<Polygon<f64>> = vec![
        polygon![(x: 0.0, y: 4.0), (x: 20.0, y: 4.0), (x: 20.0, y: 15.0), (x: 0.0, y: 15.0)],
        polygon![(x: 0.0, y: 0.0), (x: 20.0, y: 0.0), (x: 20.0, y: 8.0), (x: 8.0, y: 8.0), (x: 8.0, y: 20.0), (x: 0.0, y: 20.0)],
        polygon![(x: 0.0, y: 12.0), (x: 6.0, y: 12.0), (x: 6.0, y: 0.0), (x: 14.0, y: 0.0), (x: 14.0, y: 12.0), (x: 20.0, y: 12.0), (x: 20.0, y: 20.0), (x: 0.0, y: 20.0)],
        Polygon::new(LineString::from(octagon), vec![]),
        Polygon::new(
            LineString::from(vec![(0.0, 0.0), (22.0, 0.0), (22.0, 20.0), (0.0, 20.0)]),
            vec![LineString::from(vec![
                (7.0, 7.0),
                (7.0, 13.0),
                (15.0, 13.0),
                (15.0, 7.0),
            ])],
        ),
    ];
    let only_l = std::env::args().nth(2).as_deref() == Some("l");
    let (shapes, footprints): (Vec<RoofShape>, Vec<Polygon<f64>>) = if only_l {
        (
            vec![
                RoofShape::Gabled,
                RoofShape::HalfHipped,
                RoofShape::Hipped,
                RoofShape::Gambrel,
                RoofShape::Mansard,
            ],
            vec![footprints[1].clone()],
        )
    } else {
        (shapes.to_vec(), footprints)
    };
    let mut glb = GlbBuilder::new();
    let wall = glb.add_material(&MaterialDesc::matte("wall", [0.88, 0.84, 0.74, 1.0]));
    let roof = glb.add_material(&MaterialDesc::matte("roof", [0.62, 0.27, 0.2, 1.0]));
    let ground = glb.add_material(&MaterialDesc::matte("ground", [0.55, 0.6, 0.5, 1.0]));
    let (cols, rows) = (shapes.len(), footprints.len());
    let mut base = tm_geom::mesh::Mesh::default();
    let (w, h) = (cols as f32 * 30.0 + 10.0, rows as f32 * 30.0 + 10.0);
    base.push_tri(
        [[-10.0, -0.01, 10.0], [w, -0.01, 10.0], [w, -0.01, -h]],
        [[0.0; 2]; 3],
        [0.0, 1.0, 0.0],
    );
    base.push_tri(
        [[-10.0, -0.01, 10.0], [w, -0.01, -h], [-10.0, -0.01, -h]],
        [[0.0; 2]; 3],
        [0.0, 1.0, 0.0],
    );
    let gm = glb.add_mesh("ground", &base, ground);
    glb.add_node("ground", gm, [0.0; 3], None);
    for (r, fp) in footprints.iter().enumerate() {
        for (c, &shape) in shapes.iter().enumerate() {
            let m = Mass {
                osm_id: 1,
                footprint: fp.clone(),
                base: 0.0,
                wall_top: 6.0,
                roof: Roof {
                    shape,
                    height: if shape == RoofShape::Flat { 0.0 } else { 5.0 },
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
            };
            let (walls, top) = mass_meshes(&m, 0.0, Local::new(0.0, 0.0));
            let name = format!("{shape:?}_{r}");
            let mesh = glb.add_mesh_multi(&name, &[(&walls, wall), (&top, roof)]);
            glb.add_node(&name, mesh, [c as f64 * 30.0, 0.0, -(r as f64) * 30.0], None);
        }
    }
    glb.write(std::path::Path::new(&out), "terramesh roof gallery", "")?;
    println!("wrote {out}");
    Ok(())
}
