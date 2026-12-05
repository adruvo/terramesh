//! Building and writing the level geometry, one tile (a square of chunks) at
//! a time, so large areas never hold all meshes in memory (ADR 0009).

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;
use rayon::prelude::*;
use tm_core::settings::Profile;
use tm_core::{ChunkGrid, ChunkId, Heightfield};
use tm_export::{GlbBuilder, MaterialDesc};
use tm_geom::{Mesh, building, ground, road, rtin::Rtin, terrain, vegetation, water};
use tm_mapdata::MapData;

use crate::Materials;

pub type RoadData = (Vec<f64>, Vec<road::Profile>, Vec<(usize, road::Profile)>);
pub type WaterData = (
    Vec<(usize, road::Profile)>,
    Vec<water::WaterArea>,
    water::SurfaceIndex,
);

/// Everything the per-chunk builders read; shared by all tiles.
pub struct Inputs<'a> {
    pub map: &'a MapData,
    pub hf: &'a Heightfield,
    pub ground: &'a ground::GroundGrid,
    pub grid: &'a ChunkGrid,
    /// First chunk of the whole level (the heightfield and ground grid start there).
    pub first: ChunkId,
    pub tex_px: usize,
    pub rtin: &'a Rtin,
    pub max_error: f32,
    pub seed: u64,
    pub roads: Option<&'a RoadData>,
    pub water: Option<&'a WaterData>,
    pub instances: &'a [vegetation::Instance],
    pub buildings: bool,
    pub profile: Profile,
}

/// Meshes of one tile.
#[derive(Default)]
pub struct Parts {
    pub ids: Vec<ChunkId>,
    pub terrain: Vec<(Mesh, Vec<u8>)>,
    pub roads: BTreeMap<ChunkId, Vec<(road::RoadMat, Mesh)>>,
    pub water: BTreeMap<ChunkId, Mesh>,
    pub vegetation: BTreeMap<ChunkId, Mesh>,
    pub collision: BTreeMap<ChunkId, Vec<Mesh>>,
    pub buildings: BTreeMap<ChunkId, Vec<(building::MatKey, Mesh)>>,
}

/// Triangle counts per chunk, for the manifest and the summary line.
#[derive(Debug, Clone, Copy, Default)]
pub struct Counts {
    pub terrain: usize,
    pub buildings: usize,
    pub roads: usize,
    pub vegetation: usize,
}

impl Inputs<'_> {
    pub fn build(&self, ids: &[ChunkId]) -> Parts {
        let (h, grid) = (self.hf, self.grid);
        let t0 = std::time::Instant::now();
        let terrain = ids
            .par_iter()
            .map(|id| {
                (
                    terrain::chunk_mesh(h, self.rtin, grid, self.first, *id, self.max_error),
                    ground::chunk_texture(self.ground, grid, self.first, *id, self.tex_px, self.seed),
                )
            })
            .collect();
        let mut p = Parts {
            ids: ids.to_vec(),
            terrain,
            ..Parts::default()
        };
        tracing::debug!(ms = t0.elapsed().as_millis() as u64, "terrain");
        if let Some((nh, rp, rails)) = self.roads {
            p.roads = road::meshes(self.map, nh, rp, rails, h, grid, ids);
        }
        tracing::debug!(ms = t0.elapsed().as_millis() as u64, "roads");
        if let Some((wp, areas, idx)) = self.water {
            p.water = water::meshes(self.map, areas, wp, idx, grid, ids);
        }
        tracing::debug!(ms = t0.elapsed().as_millis() as u64, "water");
        p.vegetation = vegetation::meshes(self.instances, grid, ids);
        tracing::debug!(ms = t0.elapsed().as_millis() as u64, "vegetation");
        if self.buildings && self.profile != Profile::Blender {
            p.collision = building::collision_boxes(&self.map.buildings, h, grid, ids);
        }
        tracing::debug!(ms = t0.elapsed().as_millis() as u64, "collision");
        if self.buildings {
            p.buildings = building::per_chunk(&self.map.buildings, h, grid, ids);
        }
        tracing::debug!(ms = t0.elapsed().as_millis() as u64, "buildings");
        p
    }
}

/// Write one tile as a GLB; returns the manifest entry and counts per chunk.
pub fn write(
    p: &Parts,
    grid: &ChunkGrid,
    profile: Profile,
    tex_px: u32,
    path: &Path,
    generator: &str,
    copyright: &str,
) -> Result<Vec<(serde_json::Value, Counts)>> {
    let mut glb = GlbBuilder::new();
    let mut mats = Materials::default();
    let root = glb.add_node("terramesh_level", None, [0.0; 3], None);
    let mut out = Vec::new();
    for (id, (mesh, tex)) in p.ids.iter().zip(&p.terrain) {
        let o = grid.origin(*id);
        let name = format!("chunk_{}_{}", id.x, id.y);
        let node = glb.add_node(&name, None, [o.x, 0.0, -o.y], Some(root));
        let t = glb.add_texture_rgb(&format!("{name}_ground"), tex, tex_px, tex_px);
        let mut mat = MaterialDesc::matte(&format!("{name}_ground"), [1.0, 1.0, 1.0, 1.0]);
        mat.texture = Some(t);
        let mat = glb.add_material(&mat);
        let m = glb.add_mesh(&format!("{name}_terrain"), mesh, mat);
        // Godot builds a static trimesh body from the `-col` suffix.
        let terrain_node = if profile == Profile::Godot {
            "terrain-col"
        } else {
            "terrain"
        };
        glb.add_node(terrain_node, m, [0.0; 3], Some(node));
        if let Some(boxes) = p.collision.get(id) {
            let cmat = mats.collision(&mut glb);
            match profile {
                Profile::Godot | Profile::Unity => {
                    let mut all = Mesh::default();
                    for b in boxes {
                        all.append(b);
                    }
                    let cm = glb.add_mesh(&format!("{name}_building_collision"), &all, cmat);
                    let n = if profile == Profile::Godot {
                        "buildings-colonly".to_string()
                    } else {
                        format!("{name}_collision")
                    };
                    glb.add_node(&n, cm, [0.0; 3], Some(node));
                }
                Profile::Unreal => {
                    for (k, b) in boxes.iter().enumerate() {
                        let n = format!("UCX_{name}_buildings_{k:02}");
                        let cm = glb.add_mesh(&n, b, cmat);
                        glb.add_node(&n, cm, [0.0; 3], Some(node));
                    }
                }
                Profile::Blender => {}
            }
        }
        let mut c = Counts {
            terrain: mesh.triangle_count(),
            ..Counts::default()
        };
        if let Some(parts) = p.roads.get(id) {
            let list: Vec<(&Mesh, usize)> = parts.iter().map(|(k, m)| (m, mats.road(&mut glb, *k))).collect();
            c.roads = parts.iter().map(|(_, m)| m.triangle_count()).sum();
            let rm = glb.add_mesh_multi(&format!("{name}_roads"), &list);
            glb.add_node("roads", rm, [0.0; 3], Some(node));
        }
        if let Some(wm) = p.water.get(id) {
            let mat = mats.water(&mut glb);
            let m = glb.add_mesh(&format!("{name}_water"), wm, mat);
            glb.add_node("water", m, [0.0; 3], Some(node));
        }
        if let Some(vm) = p.vegetation.get(id) {
            c.vegetation = vm.triangle_count();
            let mat = mats.vegetation(&mut glb);
            let m = glb.add_mesh(&format!("{name}_vegetation"), vm, mat);
            glb.add_node("vegetation", m, [0.0; 3], Some(node));
        }
        if let Some(parts) = p.buildings.get(id) {
            let list: Vec<(&Mesh, usize)> = parts.iter().map(|(k, m)| (m, mats.get(&mut glb, *k))).collect();
            c.buildings = parts.iter().map(|(_, m)| m.triangle_count()).sum();
            let bm = glb.add_mesh_multi(&format!("{name}_buildings"), &list);
            glb.add_node("buildings", bm, [0.0; 3], Some(node));
        }
        out.push((
            serde_json::json!({
                "id": [id.x, id.y],
                "origin": [o.x, o.y],
                "terrain_triangles": c.terrain,
                "building_triangles": c.buildings,
                "road_triangles": c.roads,
                "vegetation_triangles": c.vegetation,
            }),
            c,
        ));
    }
    glb.write(path, generator, copyright)?;
    Ok(out)
}

/// Split the level's chunks into tiles of `n x n` chunks (`n = 0`: one tile).
/// Tiles are keyed by their index from the level's south-west corner.
pub fn tiles(ids: &[ChunkId], n: u32) -> Vec<((i32, i32), Vec<ChunkId>)> {
    if n == 0 || ids.is_empty() {
        return vec![((0, 0), ids.to_vec())];
    }
    let first = ids[0];
    let mut map: BTreeMap<(i32, i32), Vec<ChunkId>> = BTreeMap::new();
    for id in ids {
        let k = ((id.x - first.x) / n as i32, (id.y - first.y) / n as i32);
        map.entry(k).or_default().push(*id);
    }
    map.into_iter().collect()
}

/// Tile size used for `--tile-chunks auto`: one file up to 576 chunks
/// (about 38 km² at 256 m chunks), otherwise 16 x 16 chunk tiles.
pub fn auto_tile_chunks(chunks: usize) -> u32 {
    if chunks <= 576 { 0 } else { 16 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_cover_every_chunk_once() {
        let ids: Vec<ChunkId> = (0..5)
            .flat_map(|y| (0..7).map(move |x| ChunkId { x: x - 3, y: y - 2 }))
            .collect();
        let t = tiles(&ids, 4);
        assert_eq!(t.len(), 4);
        let n: usize = t.iter().map(|(_, v)| v.len()).sum();
        assert_eq!(n, ids.len());
        assert_eq!(tiles(&ids, 0).len(), 1);
    }
}
