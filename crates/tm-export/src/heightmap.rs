//! Heightmaps and splatmaps for engine terrain systems.
//!
//! - `R16`: raw little-endian unsigned 16-bit, row 0 = north (Unity Terrain,
//!   Godot Terrain3D), size `2^n + 1`.
//! - 16-bit grey PNG, row 0 = north, at Unreal Landscape sizes.
//! - OpenEXR, one 32-bit float channel `Y` in metres, uncompressed scanlines
//!   (Godot Terrain3D, Blender).
//!
//! Every file comes with JSON metadata (size in metres, height range, the
//! Unreal Z scale) written by the caller from [`Meta`]. See ADR 0008.

use std::io::Write;

use rayon::prelude::*;
use serde::Serialize;
use tm_core::{Heightfield, Local};

/// Resampled square height grid, row 0 = north.
pub struct Square {
    pub size: usize,
    pub data: Vec<f32>,
    /// Edge length in metres covered by the grid (south-west corner at `origin`).
    pub extent_m: f64,
    pub origin: Local,
}

/// Resample the heightfield to `size x size` samples covering `extent_m`
/// from its south-west corner (bilinear).
pub fn resample(hf: &Heightfield, size: usize, extent_m: f64) -> Square {
    let step = extent_m / (size - 1) as f64;
    let mut data = vec![0.0f32; size * size];
    data.par_chunks_mut(size).enumerate().for_each(|(row, line)| {
        let y = hf.origin.y + extent_m - row as f64 * step;
        for (col, v) in line.iter_mut().enumerate() {
            *v = hf.sample(Local::new(hf.origin.x + col as f64 * step, y));
        }
    });
    Square {
        size,
        data,
        extent_m,
        origin: hf.origin,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Meta {
    pub file: String,
    pub format: &'static str,
    pub width: usize,
    pub height: usize,
    /// Metres covered by the image edge (first to last sample).
    pub extent_m: f64,
    pub metres_per_pixel: f64,
    /// Heights of 0 and of the maximum code (65535 for 16-bit formats).
    pub min_height_m: f64,
    pub max_height_m: f64,
    /// South-west corner in the level's local metres (x east, y north).
    pub origin_local: [f64; 2],
    /// Unreal Landscape import: scale in centimetres per unit, Z so that the
    /// full 16-bit range spans the height range (Z = range_m * 100 / 512).
    pub unreal_scale_cm: [f64; 3],
    pub row_order: &'static str,
}

fn range(sq: &Square) -> (f32, f32) {
    let lo = sq.data.iter().copied().fold(f32::MAX, f32::min);
    let hi = sq.data.iter().copied().fold(f32::MIN, f32::max);
    (lo, if hi > lo { hi } else { lo + 1.0 })
}

fn quantise(sq: &Square) -> (Vec<u16>, f32, f32) {
    let (lo, hi) = range(sq);
    let k = 65535.0 / (hi - lo);
    (
        sq.data
            .iter()
            .map(|&h| ((h - lo) * k).round().clamp(0.0, 65535.0) as u16)
            .collect(),
        lo,
        hi,
    )
}

pub fn meta(sq: &Square, file: &str, format: &'static str, lo: f32, hi: f32) -> Meta {
    let mpp = sq.extent_m / (sq.size - 1) as f64;
    Meta {
        file: file.into(),
        format,
        width: sq.size,
        height: sq.size,
        extent_m: sq.extent_m,
        metres_per_pixel: mpp,
        min_height_m: lo as f64,
        max_height_m: hi as f64,
        origin_local: [sq.origin.x, sq.origin.y],
        unreal_scale_cm: [mpp * 100.0, mpp * 100.0, (hi - lo) as f64 * 100.0 / 512.0],
        row_order: "row 0 is north",
    }
}

/// Raw 16-bit little-endian.
pub fn write_r16(sq: &Square, out: &mut impl Write) -> std::io::Result<(f32, f32)> {
    let (q, lo, hi) = quantise(sq);
    let mut buf = Vec::with_capacity(q.len() * 2);
    for v in q {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    out.write_all(&buf)?;
    Ok((lo, hi))
}

/// 16-bit greyscale PNG.
pub fn write_png16(sq: &Square, out: impl Write) -> Result<(f32, f32), png::EncodingError> {
    let (q, lo, hi) = quantise(sq);
    let mut enc = png::Encoder::new(out, sq.size as u32, sq.size as u32);
    enc.set_color(png::ColorType::Grayscale);
    enc.set_depth(png::BitDepth::Sixteen);
    enc.set_compression(png::Compression::Fast);
    let mut w = enc.write_header()?;
    let mut buf = Vec::with_capacity(q.len() * 2);
    for v in q {
        buf.extend_from_slice(&v.to_be_bytes());
    }
    w.write_image_data(&buf)?;
    Ok((lo, hi))
}

/// Single channel float EXR, uncompressed scanlines, heights in metres.
pub fn write_exr(sq: &Square, out: &mut impl Write) -> std::io::Result<()> {
    let (w, h) = (sq.size as i32, sq.size as i32);
    let mut hdr: Vec<u8> = Vec::new();
    hdr.extend_from_slice(&20000630u32.to_le_bytes()); // magic
    hdr.extend_from_slice(&2u32.to_le_bytes()); // version 2, scanline
    let attr = |hdr: &mut Vec<u8>, name: &str, ty: &str, val: &[u8]| {
        hdr.extend_from_slice(name.as_bytes());
        hdr.push(0);
        hdr.extend_from_slice(ty.as_bytes());
        hdr.push(0);
        hdr.extend_from_slice(&(val.len() as u32).to_le_bytes());
        hdr.extend_from_slice(val);
    };
    // channels: "Y", FLOAT (2), pLinear 0, reserved, xSampling 1, ySampling 1; list ends with 0.
    let mut ch = Vec::new();
    ch.extend_from_slice(b"Y");
    ch.push(0);
    ch.extend_from_slice(&2i32.to_le_bytes());
    ch.extend_from_slice(&[0, 0, 0, 0]);
    ch.extend_from_slice(&1i32.to_le_bytes());
    ch.extend_from_slice(&1i32.to_le_bytes());
    ch.push(0);
    attr(&mut hdr, "channels", "chlist", &ch);
    attr(&mut hdr, "compression", "compression", &[0]);
    let mut win = Vec::new();
    for v in [0, 0, w - 1, h - 1] {
        win.extend_from_slice(&v.to_le_bytes());
    }
    attr(&mut hdr, "dataWindow", "box2i", &win);
    attr(&mut hdr, "displayWindow", "box2i", &win);
    attr(&mut hdr, "lineOrder", "lineOrder", &[0]);
    attr(&mut hdr, "pixelAspectRatio", "float", &1.0f32.to_le_bytes());
    attr(&mut hdr, "screenWindowCenter", "v2f", &[0u8; 8]);
    attr(&mut hdr, "screenWindowWidth", "float", &1.0f32.to_le_bytes());
    hdr.push(0); // end of header
    let line_bytes = 8 + sq.size * 4;
    let table_start = hdr.len() as u64;
    let first = table_start + 8 * sq.size as u64;
    for row in 0..sq.size as u64 {
        hdr.extend_from_slice(&(first + row * line_bytes as u64).to_le_bytes());
    }
    out.write_all(&hdr)?;
    let mut line = Vec::with_capacity(line_bytes);
    for row in 0..sq.size {
        line.clear();
        line.extend_from_slice(&(row as i32).to_le_bytes());
        line.extend_from_slice(&((sq.size * 4) as u32).to_le_bytes());
        for v in &sq.data[row * sq.size..(row + 1) * sq.size] {
            line.extend_from_slice(&v.to_le_bytes());
        }
        out.write_all(&line)?;
    }
    Ok(())
}

/// Unreal Landscape sizes (one component per section, quads 63 or 127).
pub const UNREAL_SIZES: [usize; 7] = [127, 253, 505, 1009, 2017, 4033, 8129];

/// Smallest `2^n + 1` (Unity) or Unreal size with at least `want` samples.
pub fn engine_size(want: usize, unreal: bool) -> usize {
    if unreal {
        UNREAL_SIZES.iter().copied().find(|&s| s >= want).unwrap_or(8129)
    } else {
        let mut s = 33;
        while s < want && s < 8193 {
            s = (s - 1) * 2 + 1;
        }
        s
    }
}

/// 8-bit RGBA PNG (splatmaps).
pub fn write_png_rgba(rgba: &[u8], size: usize, out: impl Write) -> Result<(), png::EncodingError> {
    let mut enc = png::Encoder::new(out, size as u32, size as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    enc.write_header()?.write_image_data(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> Square {
        let hf = Heightfield::new(Local::new(0.0, 0.0), 1.0, 9, 9, 10.0);
        let mut sq = resample(&hf, 5, 8.0);
        sq.data[0] = 30.0; // north-west corner
        sq
    }

    #[test]
    fn r16_maps_range_to_full_scale() {
        let mut buf = Vec::new();
        let (lo, hi) = write_r16(&square(), &mut buf).unwrap();
        assert_eq!((lo, hi), (10.0, 30.0));
        assert_eq!(u16::from_le_bytes([buf[0], buf[1]]), 65535);
        assert_eq!(u16::from_le_bytes([buf[2], buf[3]]), 0);
    }

    #[test]
    fn png16_and_exr_are_written() {
        let mut png = Vec::new();
        write_png16(&square(), &mut png).unwrap();
        assert_eq!(&png[1..4], b"PNG");
        let mut exr = Vec::new();
        write_exr(&square(), &mut exr).unwrap();
        assert_eq!(u32::from_le_bytes([exr[0], exr[1], exr[2], exr[3]]), 20000630);
        // Last scanline ends the file: header + table + 5 lines of (8 + 20) bytes.
        let line = 8 + 5 * 4;
        let start = exr.len() - 5 * line;
        let first = u64::from_le_bytes(exr[start - 40..start - 32].try_into().unwrap());
        assert_eq!(first as usize, start);
    }

    #[test]
    fn sizes() {
        assert_eq!(engine_size(500, false), 513);
        assert_eq!(engine_size(500, true), 505);
        assert_eq!(engine_size(10, false), 33);
    }
}
