//! Right-triangulated irregular network (RTIN) meshing of a square grid of
//! `2^k + 1` samples, after Evans, Kollar and Willis, "Right-triangulated
//! irregular networks" (Algorithmica, 2001). Implemented from the paper.
//!
//! Border midpoints get infinite error, so chunk borders are always at full
//! resolution and neighbouring chunks share exactly the same edge vertices.

/// Precomputed error tree for one grid size.
pub struct Rtin {
    size: usize,
    /// Triangle corner coordinates `(ax, ay, bx, by)` for every triangle in the
    /// implicit binary tree, coarsest first.
    coords: Vec<[u16; 4]>,
}

impl Rtin {
    /// `size` must be `2^k + 1`.
    pub fn new(size: usize) -> Rtin {
        let tile = size - 1;
        assert!(
            tile.is_power_of_two() && tile <= 32768,
            "grid size must be 2^k + 1"
        );
        let count = tile * tile * 2 - 2;
        let mut coords = Vec::with_capacity(count);
        for i in 0..count {
            let mut id = i + 2;
            // Odd ids: a = (0, 0), b = (tile, tile), c = (tile, 0).
            // Even ids: a = (tile, tile), b = (0, 0), c = (0, tile).
            let (mut ax, mut ay, mut bx, mut by, mut cx, mut cy) = if id & 1 == 1 {
                (0, 0, tile, tile, tile, 0)
            } else {
                (tile, tile, 0, 0, 0, tile)
            };
            loop {
                id >>= 1;
                if id <= 1 {
                    break;
                }
                let mx = (ax + bx) >> 1;
                let my = (ay + by) >> 1;
                if id & 1 == 1 {
                    // left half
                    bx = ax;
                    by = ay;
                    ax = cx;
                    ay = cy;
                } else {
                    // right half
                    ax = bx;
                    ay = by;
                    bx = cx;
                    by = cy;
                }
                cx = mx;
                cy = my;
            }
            coords.push([ax as u16, ay as u16, bx as u16, by as u16]);
        }
        Rtin { size, coords }
    }

    pub fn size(&self) -> usize {
        self.size
    }

    /// Error of every possible split vertex for `heights` (row-major,
    /// `size * size`).
    pub fn errors(&self, heights: &[f32]) -> Vec<f32> {
        let size = self.size;
        let tile = size - 1;
        let parents = self.coords.len() - tile * tile;
        let mut err = vec![0.0f32; size * size];
        for i in (0..self.coords.len()).rev() {
            let [ax, ay, bx, by] = self.coords[i].map(usize::from);
            let mx = (ax + bx) >> 1;
            let my = (ay + by) >> 1;
            let cx = mx + my - ay;
            let cy = my + ax - mx;
            let mid = my * size + mx;
            let border = mx == 0 || my == 0 || mx == tile || my == tile;
            let e = if border {
                f32::INFINITY
            } else {
                let interp = (heights[ay * size + ax] + heights[by * size + bx]) * 0.5;
                (interp - heights[mid]).abs()
            };
            let mut m = err[mid].max(e);
            if i < parents {
                let left = ((ay + cy) >> 1) * size + ((ax + cx) >> 1);
                let right = ((by + cy) >> 1) * size + ((bx + cx) >> 1);
                m = m.max(err[left]).max(err[right]);
            }
            err[mid] = m;
        }
        err
    }

    /// Triangles (as grid vertex indices `y * size + x`) for a maximum error.
    /// Triangles are counter-clockwise when x is east and y is north.
    pub fn triangles(&self, errors: &[f32], max_error: f32) -> Vec<[u32; 3]> {
        let tile = (self.size - 1) as i32;
        let mut out = Vec::new();
        let size = self.size as i32;
        let mut stack: Vec<[i32; 6]> = vec![[0, 0, tile, tile, tile, 0], [tile, tile, 0, 0, 0, tile]];
        while let Some([ax, ay, bx, by, cx, cy]) = stack.pop() {
            let mx = (ax + bx) >> 1;
            let my = (ay + by) >> 1;
            if (ax - cx).abs() + (ay - cy).abs() > 1 && errors[(my * size + mx) as usize] > max_error {
                stack.push([cx, cy, ax, ay, mx, my]);
                stack.push([bx, by, cx, cy, mx, my]);
            } else {
                let ia = (ay * size + ax) as u32;
                let ib = (by * size + bx) as u32;
                let ic = (cy * size + cx) as u32;
                // Orient counter-clockwise in (x east, y north).
                let cross = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
                if cross > 0 {
                    out.push([ia, ib, ic]);
                } else {
                    out.push([ia, ic, ib]);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tri_area(t: &[u32; 3], size: usize) -> f64 {
        let p = |i: u32| ((i as usize % size) as f64, (i as usize / size) as f64);
        let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
        ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)) / 2.0
    }

    #[test]
    fn flat_grid_keeps_only_borders_and_covers_area() {
        let size = 17;
        let r = Rtin::new(size);
        let h = vec![5.0f32; size * size];
        let tris = r.triangles(&r.errors(&h), 0.1);
        let area: f64 = tris.iter().map(|t| tri_area(t, size)).sum();
        assert!((area - 256.0).abs() < 1e-9, "area {area}");
        assert!(
            tris.iter().all(|t| tri_area(t, size) > 0.0),
            "all counter-clockwise"
        );
        // Every border vertex is used.
        let used: std::collections::HashSet<u32> = tris.iter().flatten().copied().collect();
        for i in 0..size {
            for (x, y) in [(i, 0), (i, size - 1), (0, i), (size - 1, i)] {
                assert!(used.contains(&((y * size + x) as u32)), "border vertex {x},{y}");
            }
        }
        // Interior is coarse.
        assert!(tris.len() < 200, "{} triangles", tris.len());
    }

    #[test]
    fn bump_is_refined() {
        let size = 33;
        let r = Rtin::new(size);
        let mut h = vec![0.0f32; size * size];
        h[16 * size + 16] = 10.0;
        let e = r.errors(&h);
        let fine = r.triangles(&e, 0.01);
        let used: std::collections::HashSet<u32> = fine.iter().flatten().copied().collect();
        assert!(used.contains(&((16 * size + 16) as u32)));
        let area: f64 = fine.iter().map(|t| tri_area(t, size)).sum();
        assert!((area - 1024.0).abs() < 1e-9);
    }
}
