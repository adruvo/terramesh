//! Triangle mesh in chunk-local coordinates.
//!
//! Axes follow glTF: x east, y up, z south (so north is -z). Positions are
//! relative to the chunk origin and stored as f32.

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Linear RGB vertex colours, empty when unused.
    pub colors: Vec<[f32; 3]>,
    /// Texture coordinates, empty when unused.
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// Axis-aligned bounds of the positions.
    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for p in &self.positions {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo, hi)
    }
}

/// Map a local point (x east, y north) and height to chunk-local glTF axes.
#[inline]
pub fn to_gltf(x: f64, y: f64, h: f64, origin_x: f64, origin_y: f64) -> [f32; 3] {
    [(x - origin_x) as f32, h as f32, -(y - origin_y) as f32]
}

/// Map a normal (x east, y north, z up) to glTF axes.
#[inline]
pub fn normal_to_gltf(n: [f32; 3]) -> [f32; 3] {
    [n[0], n[2], -n[1]]
}
