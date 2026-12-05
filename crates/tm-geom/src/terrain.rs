//! Terrain mesh per chunk from the global heightfield.

use tm_core::{ChunkGrid, ChunkId, Heightfield};

use crate::mesh::{Mesh, normal_to_gltf, to_gltf};
use crate::rtin::Rtin;

/// Samples per chunk side minus one; chunk size / spacing must equal this.
pub fn cells_per_chunk(grid: &ChunkGrid, spacing: f64) -> Option<usize> {
    let n = grid.size / spacing;
    let r = n.round();
    ((n - r).abs() < 1e-9 && r >= 2.0 && (r as usize).is_power_of_two()).then_some(r as usize)
}

/// Terrain mesh for one chunk. `first` is the chunk whose south-west corner is
/// the heightfield origin. UVs map the chunk square to the unit square with
/// v = 0 at the north edge (image row 0).
pub fn chunk_mesh(
    hf: &Heightfield,
    rtin: &Rtin,
    grid: &ChunkGrid,
    first: ChunkId,
    id: ChunkId,
    max_error: f32,
) -> Mesh {
    let n = rtin.size();
    let cells = n - 1;
    let gx0 = (id.x - first.x) as usize * cells;
    let gy0 = (id.y - first.y) as usize * cells;
    let mut heights = vec![0.0f32; n * n];
    for y in 0..n {
        for x in 0..n {
            heights[y * n + x] = hf.get(gx0 + x, gy0 + y);
        }
    }
    let tris = rtin.triangles(&rtin.errors(&heights), max_error);
    let origin = grid.origin(id);

    let mut remap = vec![u32::MAX; n * n];
    let mut mesh = Mesh::default();
    mesh.indices.reserve(tris.len() * 3);
    for t in &tris {
        // RTIN triangles are counter-clockwise seen from above with y north.
        // After mapping north to -z they stay counter-clockwise seen from +y.
        for &v in t {
            let v = v as usize;
            if remap[v] == u32::MAX {
                remap[v] = mesh.positions.len() as u32;
                let (x, y) = (v % n, v / n);
                let (ix, iy) = (gx0 + x, gy0 + y);
                let p = hf.pos(ix, iy);
                mesh.positions
                    .push(to_gltf(p.x, p.y, hf.get(ix, iy) as f64, origin.x, origin.y));
                mesh.normals.push(normal_to_gltf(hf.normal(ix, iy)));
                mesh.uvs
                    .push([x as f32 / cells as f32, 1.0 - y as f32 / cells as f32]);
            }
            mesh.indices.push(remap[v]);
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use tm_core::Local;

    #[test]
    fn neighbouring_chunks_share_edges() {
        let grid = ChunkGrid::new(32.0);
        let cells = cells_per_chunk(&grid, 2.0).unwrap();
        assert_eq!(cells, 16);
        assert!(cells_per_chunk(&grid, 3.0).is_none());
        let n = cells * 2 + 1;
        let mut hf = Heightfield::new(Local::new(0.0, 0.0), 2.0, n, cells + 1, 0.0);
        for iy in 0..hf.ny {
            for ix in 0..hf.nx {
                hf.set(ix, iy, ((ix * 7 + iy * 3) % 11) as f32);
            }
        }
        let rtin = Rtin::new(cells + 1);
        let first = ChunkId { x: 0, y: 0 };
        let a = chunk_mesh(&hf, &rtin, &grid, first, ChunkId { x: 0, y: 0 }, 0.5);
        let b = chunk_mesh(&hf, &rtin, &grid, first, ChunkId { x: 1, y: 0 }, 0.5);
        // East edge of a (x = 32) and west edge of b (x = 0 in its frame) match.
        let mut ea: Vec<(i32, i32)> = a
            .positions
            .iter()
            .filter(|p| (p[0] - 32.0).abs() < 1e-4)
            .map(|p| ((p[2] * 100.0) as i32, (p[1] * 100.0) as i32))
            .collect();
        let mut eb: Vec<(i32, i32)> = b
            .positions
            .iter()
            .filter(|p| p[0].abs() < 1e-4)
            .map(|p| ((p[2] * 100.0) as i32, (p[1] * 100.0) as i32))
            .collect();
        ea.sort();
        eb.sort();
        assert_eq!(ea.len(), cells + 1);
        assert_eq!(ea, eb);
        // Triangles face up: normal of first triangle has positive y.
        let t = &a.indices[0..3];
        let p = |i: u32| a.positions[i as usize];
        let (p0, p1, p2) = (p(t[0]), p(t[1]), p(t[2]));
        let u = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
        let v = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
        let ny = u[2] * v[0] - u[0] * v[2];
        assert!(ny > 0.0, "triangle faces down");
    }
}
