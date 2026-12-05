//! Procedural textures written by Terramesh itself (no third-party assets).
//!
//! Facades are one window bay by one storey; walls are near white so the
//! material colour tints them. Roof textures are one tile of 4 x 4 m.
//! All outputs are 8-bit sRGB RGB, row 0 at the top.

pub const SIZE: usize = 128;

fn noise(x: usize, y: usize, seed: u64) -> f32 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ seed;
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    (h & 0xFFFF) as f32 / 65535.0
}

fn put(img: &mut [u8], x: usize, y: usize, c: [f32; 3]) {
    let i = (y * SIZE + x) * 3;
    for k in 0..3 {
        img[i + k] = (c[k].clamp(0.0, 1.0) * 255.0).round() as u8;
    }
}

/// Wall with one window. `window` is (x0, x1, y0, y1) in 0..1 (y from the top),
/// `glass` the glass colour.
fn facade(window: (f32, f32, f32, f32), glass: [f32; 3], wall: f32, frame: f32, seed: u64) -> Vec<u8> {
    let mut img = vec![0u8; SIZE * SIZE * 3];
    let (x0, x1, y0, y1) = window;
    let f = 3.0 / SIZE as f32;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (u, v) = (x as f32 / SIZE as f32, y as f32 / SIZE as f32);
            let n = (noise(x, y, seed) - 0.5) * 0.05;
            let inside = u >= x0 && u < x1 && v >= y0 && v < y1;
            let in_frame = u >= x0 - f && u < x1 + f && v >= y0 - f && v < y1 + f * 2.0;
            let c = if inside {
                // Vertical gradient and a mullion.
                let mullion = ((u - (x0 + x1) / 2.0).abs() < f * 0.6)
                    || ((v - (y0 + (y1 - y0) * 0.35)).abs() < f * 0.6);
                if mullion {
                    [frame; 3]
                } else {
                    let g = 1.0 + (v - y0) / (y1 - y0) * 0.25;
                    glass.map(|c| c * g + n)
                }
            } else if in_frame {
                [frame + n; 3]
            } else {
                [wall + n; 3]
            };
            put(&mut img, x, y, c);
        }
    }
    img
}

pub fn facade_residential() -> Vec<u8> {
    facade((0.3, 0.7, 0.28, 0.78), [0.16, 0.2, 0.24], 0.92, 0.95, 1)
}

pub fn facade_commercial() -> Vec<u8> {
    facade((0.06, 0.94, 0.12, 0.86), [0.2, 0.28, 0.34], 0.9, 0.55, 2)
}

pub fn facade_industrial() -> Vec<u8> {
    // Vertical panels and a small high window.
    let mut img = facade((0.4, 0.6, 0.18, 0.36), [0.2, 0.24, 0.27], 0.88, 0.8, 3);
    for y in 0..SIZE {
        for x in (0..SIZE).step_by(SIZE / 4) {
            put(&mut img, x, y, [0.72; 3]);
        }
    }
    img
}

pub fn facade_stone() -> Vec<u8> {
    let mut img = facade((0.36, 0.64, 0.22, 0.8), [0.14, 0.16, 0.18], 0.9, 0.78, 4);
    // Block joints outside the window.
    for y in 0..SIZE {
        for x in 0..SIZE {
            let row = y / 16;
            let joint = y % 16 == 0 || (x + row % 2 * 16) % 32 == 0;
            let (u, v) = (x as f32 / SIZE as f32, y as f32 / SIZE as f32);
            let window = (0.33..0.67).contains(&u) && (0.19..0.83).contains(&v);
            if joint && !window {
                put(&mut img, x, y, [0.74; 3]);
            }
        }
    }
    img
}

pub fn roof_tiles() -> Vec<u8> {
    let mut img = vec![0u8; SIZE * SIZE * 3];
    // 16 rows of tiles per 4 m, staggered.
    for y in 0..SIZE {
        for x in 0..SIZE {
            let row = y / 8;
            let in_row = (y % 8) as f32 / 8.0;
            let col = (x + row % 2 * 8) / 16;
            let shade = 0.78 + in_row * 0.2 + (noise(col, row, 9) - 0.5) * 0.12;
            let edge = (x + row % 2 * 8) % 16 == 0;
            put(&mut img, x, y, [if edge { 0.6 } else { shade }; 3]);
        }
    }
    img
}

pub fn roof_flat() -> Vec<u8> {
    let mut img = vec![0u8; SIZE * SIZE * 3];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let n = 0.86 + (noise(x, y, 11) - 0.5) * 0.12 + (noise(x / 8, y / 8, 12) - 0.5) * 0.06;
            put(&mut img, x, y, [n; 3]);
        }
    }
    img
}

#[cfg(test)]
mod tests {
    #[test]
    fn sizes() {
        for img in [
            super::facade_residential(),
            super::facade_industrial(),
            super::roof_tiles(),
            super::roof_flat(),
        ] {
            assert_eq!(img.len(), super::SIZE * super::SIZE * 3);
        }
    }
}
