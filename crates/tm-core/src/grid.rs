//! Regular height grid in local metres.

use serde::{Deserialize, Serialize};

use crate::Local;

/// Heights on a regular grid. Sample `(ix, iy)` sits at
/// `origin + (ix * spacing, iy * spacing)`; row 0 is the southern edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Heightfield {
    pub origin: Local,
    pub spacing: f64,
    pub nx: usize,
    pub ny: usize,
    pub data: Vec<f32>,
}

impl Heightfield {
    pub fn new(origin: Local, spacing: f64, nx: usize, ny: usize, value: f32) -> Self {
        Heightfield {
            origin,
            spacing,
            nx,
            ny,
            data: vec![value; nx * ny],
        }
    }

    #[inline]
    pub fn idx(&self, ix: usize, iy: usize) -> usize {
        iy * self.nx + ix
    }

    #[inline]
    pub fn get(&self, ix: usize, iy: usize) -> f32 {
        self.data[iy * self.nx + ix]
    }

    #[inline]
    pub fn set(&mut self, ix: usize, iy: usize, v: f32) {
        let i = self.idx(ix, iy);
        self.data[i] = v;
    }

    /// Position of a sample.
    pub fn pos(&self, ix: usize, iy: usize) -> Local {
        Local::new(
            self.origin.x + ix as f64 * self.spacing,
            self.origin.y + iy as f64 * self.spacing,
        )
    }

    /// Bilinear height at a local position, clamped to the grid.
    pub fn sample(&self, p: Local) -> f32 {
        let fx = ((p.x - self.origin.x) / self.spacing).clamp(0.0, (self.nx - 1) as f64);
        let fy = ((p.y - self.origin.y) / self.spacing).clamp(0.0, (self.ny - 1) as f64);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.nx - 1), (y0 + 1).min(self.ny - 1));
        let (tx, ty) = ((fx - x0 as f64) as f32, (fy - y0 as f64) as f32);
        let a = self.get(x0, y0) * (1.0 - tx) + self.get(x1, y0) * tx;
        let b = self.get(x0, y1) * (1.0 - tx) + self.get(x1, y1) * tx;
        a * (1.0 - ty) + b * ty
    }

    /// Surface normal (x east, y north, z up) from central differences.
    pub fn normal(&self, ix: usize, iy: usize) -> [f32; 3] {
        let l = self.get(ix.saturating_sub(1), iy);
        let r = self.get((ix + 1).min(self.nx - 1), iy);
        let d = self.get(ix, iy.saturating_sub(1));
        let u = self.get(ix, (iy + 1).min(self.ny - 1));
        let dx = (r - l) / ((ix.min(self.nx - 1 - ix).min(1) + 1) as f32 * self.spacing as f32).max(1e-6);
        let dy = (u - d) / ((iy.min(self.ny - 1 - iy).min(1) + 1) as f32 * self.spacing as f32).max(1e-6);
        let n = [-dx, -dy, 1.0];
        let len = (n[0] * n[0] + n[1] * n[1] + 1.0).sqrt();
        [n[0] / len, n[1] / len, n[2] / len]
    }

    pub fn min_max(&self) -> (f32, f32) {
        self.data
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_and_normal() {
        let mut h = Heightfield::new(Local::new(10.0, 20.0), 2.0, 3, 3, 0.0);
        for iy in 0..3 {
            for ix in 0..3 {
                h.set(ix, iy, ix as f32 * 2.0); // slope 1 m per m eastwards
            }
        }
        assert_eq!(h.sample(Local::new(13.0, 21.0)), 3.0);
        assert_eq!(h.sample(Local::new(-100.0, 21.0)), 0.0);
        let n = h.normal(1, 1);
        assert!((n[0] + std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5 && n[1].abs() < 1e-6);
        assert_eq!(h.min_max(), (0.0, 4.0));
    }
}
