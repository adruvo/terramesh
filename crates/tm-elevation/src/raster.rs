//! Reading geographic (lon/lat) GeoTIFF rasters, whole or a window of them.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use tiff::decoder::{ChunkType, Decoder, DecodingResult};
use tiff::tags::Tag;
use tm_core::Bbox;

use crate::{ElevationError, Result};

/// A raster in lon/lat degrees. Pixel `(c, r)` has its centre at
/// `(lon0 + c * dlon, lat0 - r * dlat)`; row 0 is the northern edge.
#[derive(Debug, Clone)]
pub struct GeoRaster {
    pub width: usize,
    pub height: usize,
    pub lon0: f64,
    pub lat0: f64,
    pub dlon: f64,
    pub dlat: f64,
    pub data: Vec<f32>,
}

impl GeoRaster {
    pub fn covers(&self, lon: f64, lat: f64) -> bool {
        let c = (lon - self.lon0) / self.dlon;
        let r = (self.lat0 - lat) / self.dlat;
        c >= -0.5 && r >= -0.5 && c <= self.width as f64 - 0.5 && r <= self.height as f64 - 0.5
    }

    /// Bilinear value at lon/lat; NaN where any neighbour is missing.
    pub fn sample(&self, lon: f64, lat: f64) -> f32 {
        let c = ((lon - self.lon0) / self.dlon).clamp(0.0, (self.width - 1) as f64);
        let r = ((self.lat0 - lat) / self.dlat).clamp(0.0, (self.height - 1) as f64);
        let (c0, r0) = (c.floor() as usize, r.floor() as usize);
        let (c1, r1) = ((c0 + 1).min(self.width - 1), (r0 + 1).min(self.height - 1));
        let (tx, ty) = ((c - c0 as f64) as f32, (r - r0 as f64) as f32);
        let v = |c: usize, r: usize| self.data[r * self.width + c];
        let a = v(c0, r0) * (1.0 - tx) + v(c1, r0) * tx;
        let b = v(c0, r1) * (1.0 - tx) + v(c1, r1) * tx;
        a * (1.0 - ty) + b * ty
    }

    /// Morphological opening (3x3 minimum, then 3x3 maximum). Removes peaks
    /// narrower than about two pixels, such as buildings in a surface model,
    /// while keeping hills and valleys.
    pub fn open3(&mut self) {
        open3_grid(self.width, self.height, &mut self.data);
    }
}

/// Morphological opening of a `w` x `h` grid (3x3 minimum, then 3x3 maximum), NaN ignored.
pub fn open3_grid(w: usize, h: usize, data: &mut Vec<f32>) {
    let pass = |src: &[f32], take_min: bool| -> Vec<f32> {
        let mut out = vec![0.0f32; src.len()];
        for r in 0..h {
            for c in 0..w {
                let mut acc = src[r * w + c];
                for rr in r.saturating_sub(1)..=(r + 1).min(h - 1) {
                    for cc in c.saturating_sub(1)..=(c + 1).min(w - 1) {
                        let v = src[rr * w + cc];
                        if v.is_nan() {
                            continue;
                        }
                        acc = if acc.is_nan() {
                            v
                        } else if take_min {
                            acc.min(v)
                        } else {
                            acc.max(v)
                        };
                    }
                }
                out[r * w + c] = acc;
            }
        }
        out
    };
    let eroded = pass(data, true);
    *data = pass(&eroded, false);
}

pub(crate) fn tiff_err(e: tiff::TiffError) -> ElevationError {
    ElevationError::Tiff(e.to_string())
}

/// Read the part of a GeoTIFF covering `window` (lon/lat). Only geographic
/// (EPSG:4326-like) rasters are supported; values equal to the nodata value
/// become NaN.
pub fn read_window(path: &Path, window: &Bbox) -> Result<Option<GeoRaster>> {
    let file = File::open(path).map_err(|e| ElevationError::Io(path.display().to_string(), e))?;
    let mut dec = Decoder::new(BufReader::new(file)).map_err(tiff_err)?;
    let (w, h) = dec.dimensions().map_err(tiff_err)?;
    let (w, h) = (w as usize, h as usize);
    let scale = dec.get_tag_f64_vec(Tag::ModelPixelScaleTag).map_err(tiff_err)?;
    let tie = dec.get_tag_f64_vec(Tag::ModelTiepointTag).map_err(tiff_err)?;
    if scale.len() < 2 || tie.len() < 6 {
        return Err(ElevationError::Format("missing GeoTIFF georeferencing".into()));
    }
    // GTRasterTypeGeoKey (1025): 1 = pixel is area (tie point at the corner), 2 = point.
    let mut pixel_is_point = false;
    if let Ok(keys) = dec.get_tag_u16_vec(Tag::GeoKeyDirectoryTag) {
        for k in keys.chunks(4).skip(1) {
            if k.len() == 4 && k[0] == 1025 {
                pixel_is_point = k[3] == 2;
            }
        }
    }
    let nodata: Option<f32> = dec
        .get_tag_ascii_string(Tag::GdalNodata)
        .ok()
        .and_then(|s| s.trim_matches(char::from(0)).trim().parse().ok());
    let (dlon, dlat) = (scale[0], scale[1]);
    let half = if pixel_is_point { 0.0 } else { 0.5 };
    let lon0 = tie[3] - tie[0] * dlon + half * dlon;
    let lat0 = tie[4] + tie[1] * dlat - half * dlat;
    if !(-360.0..=360.0).contains(&lon0) || !(-90.0..=90.0).contains(&lat0) {
        return Err(ElevationError::Format(
            "only geographic (lon/lat) GeoTIFFs are supported".into(),
        ));
    }

    // Pixel window, with one pixel of margin for interpolation and filtering.
    let c_min = ((window.min_lon - lon0) / dlon).floor() as i64 - 2;
    let c_max = ((window.max_lon - lon0) / dlon).ceil() as i64 + 2;
    let r_min = ((lat0 - window.max_lat) / dlat).floor() as i64 - 2;
    let r_max = ((lat0 - window.min_lat) / dlat).ceil() as i64 + 2;
    let c_min = c_min.clamp(0, w as i64 - 1) as usize;
    let c_max = c_max.clamp(0, w as i64 - 1) as usize;
    let r_min = r_min.clamp(0, h as i64 - 1) as usize;
    let r_max = r_max.clamp(0, h as i64 - 1) as usize;
    if c_min >= c_max || r_min >= r_max {
        return Ok(None);
    }
    let (ow, oh) = (c_max - c_min + 1, r_max - r_min + 1);
    let data = read_pixels(&mut dec, w, h, (c_min, c_max, r_min, r_max), nodata)?;
    debug_assert_eq!(data.len(), ow * oh);
    Ok(Some(GeoRaster {
        width: ow,
        height: oh,
        lon0: lon0 + c_min as f64 * dlon,
        lat0: lat0 - r_min as f64 * dlat,
        dlon,
        dlat,
        data,
    }))
}

/// Decode the pixels `c_min..=c_max`, `r_min..=r_max` of the first image from
/// the tiles or strips that cover them; nodata and absurd values become NaN.
pub(crate) fn read_pixels<R: std::io::Read + std::io::Seek>(
    dec: &mut Decoder<R>,
    w: usize,
    #[allow(unused_variables)] h: usize,
    (c_min, c_max, r_min, r_max): (usize, usize, usize, usize),
    nodata: Option<f32>,
) -> Result<Vec<f32>> {
    let (ow, oh) = (c_max - c_min + 1, r_max - r_min + 1);
    let mut data = vec![f32::NAN; ow * oh];

    let (cw, ch) = dec.chunk_dimensions();
    let (cw, ch) = (cw as usize, ch as usize);
    let across = match dec.get_chunk_type() {
        ChunkType::Tile => w.div_ceil(cw),
        ChunkType::Strip => 1,
    };
    let (tc0, tc1) = (c_min / cw, c_max / cw);
    let (tr0, tr1) = (r_min / ch, r_max / ch);
    for tr in tr0..=tr1 {
        for tc in tc0..=tc1.min(across - 1) {
            let index = (tr * across + tc) as u32;
            let (dw, dh) = dec.chunk_data_dimensions(index);
            let values: Vec<f32> = match dec.read_chunk(index).map_err(tiff_err)? {
                DecodingResult::F32(v) => v,
                DecodingResult::F64(v) => v.into_iter().map(|x| x as f32).collect(),
                DecodingResult::I16(v) => v.into_iter().map(f32::from).collect(),
                DecodingResult::U16(v) => v.into_iter().map(f32::from).collect(),
                DecodingResult::I32(v) => v.into_iter().map(|x| x as f32).collect(),
                _ => return Err(ElevationError::Format("unsupported sample type".into())),
            };
            // Decoded chunk rows are `dw` wide (edge tiles may be padded to `cw`).
            let stride = if values.len() >= cw * dh as usize && dec.get_chunk_type() == ChunkType::Tile {
                cw
            } else {
                dw as usize
            };
            let (bx, by) = (tc * cw, tr * ch);
            for yy in 0..dh as usize {
                let r = by + yy;
                if r < r_min || r > r_max {
                    continue;
                }
                for xx in 0..dw as usize {
                    let c = bx + xx;
                    if c < c_min || c > c_max {
                        continue;
                    }
                    let mut v = values[yy * stride + xx];
                    if nodata.is_some_and(|nd| v == nd) || v < -1000.0 || v > 9000.0 {
                        v = f32::NAN;
                    }
                    data[(r - r_min) * ow + (c - c_min)] = v;
                }
            }
        }
    }
    Ok(data)
}
