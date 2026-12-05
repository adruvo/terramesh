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
    /// Bytes this mesh takes in a GLB buffer (f32 attributes, u32 indices at most).
    pub fn glb_bytes(&self) -> usize {
        self.positions.len() * 12
            + self.normals.len() * 12
            + self.colors.len() * 12
            + self.uvs.len() * 8
            + self.indices.len() * 4
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// Append another mesh; attributes missing on either side are dropped.
    pub fn append(&mut self, other: &Mesh) {
        let base = self.positions.len() as u32;
        let keep = |a: bool, b: bool| a && b;
        let had = !self.positions.is_empty();
        let normals = keep(
            !had || self.normals.len() == self.positions.len(),
            other.normals.len() == other.positions.len(),
        );
        let uvs = keep(
            !had || self.uvs.len() == self.positions.len(),
            other.uvs.len() == other.positions.len(),
        );
        let colors = keep(
            !had || self.colors.len() == self.positions.len(),
            other.colors.len() == other.positions.len(),
        );
        self.positions.extend_from_slice(&other.positions);
        if normals {
            self.normals.extend_from_slice(&other.normals)
        } else {
            self.normals.clear()
        }
        if uvs {
            self.uvs.extend_from_slice(&other.uvs)
        } else {
            self.uvs.clear()
        }
        if colors {
            self.colors.extend_from_slice(&other.colors)
        } else {
            self.colors.clear()
        }
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }

    /// Add a triangle with a flat normal; vertices are not shared.
    /// The winding is flipped if needed so the face normal points along `outward`.
    pub fn push_tri(&mut self, p: [[f32; 3]; 3], uv: [[f32; 2]; 3], outward: [f32; 3]) {
        let u = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
        let v = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
        let mut n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len < 1e-9 {
            return;
        }
        n = n.map(|c| c / len);
        let order = if n[0] * outward[0] + n[1] * outward[1] + n[2] * outward[2] < 0.0 {
            n = n.map(|c| -c);
            [0, 2, 1]
        } else {
            [0, 1, 2]
        };
        let base = self.positions.len() as u32;
        for k in order {
            self.positions.push(p[k]);
            self.normals.push(n);
            self.uvs.push(uv[k]);
        }
        self.indices.extend([base, base + 1, base + 2]);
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
