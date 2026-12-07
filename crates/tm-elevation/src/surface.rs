//! Local surface models (DSM) in projected coordinates, for measured building
//! heights (plan-fidelity.md M20, ADR 0021).
//!
//! National lidar surface models come in national grids: S-JTSK Krovak in
//! Slovakia and Czechia, UTM in Germany and elsewhere. This module reads the
//! window of such a GeoTIFF that covers an area and samples it by lon/lat. The
//! projections are implemented here (no PROJ dependency); the datum shift to
//! S-JTSK uses the 7-parameter Helmert transformation, about 1 m accurate,
//! which is enough to sample roofs inside footprints shrunk by 1 m.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use tiff::decoder::Decoder;
use tiff::tags::Tag;
use tm_core::Bbox;

use crate::raster::{read_pixels, tiff_err};
use crate::{ElevationError, Result};

/// Supported coordinate reference systems.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Crs {
    /// Longitude / latitude in degrees (EPSG:4326, 4258).
    Geographic,
    /// Transverse Mercator on WGS84/GRS80 (UTM and ETRS89-TM zones).
    TransverseMercator { lon0: f64, k0: f64, false_e: f64 },
    /// S-JTSK Krovak East North (EPSG:5514, 8353).
    KrovakEastNorth,
    /// Amersfoort / RD New (EPSG:28992; 7415 with NAP heights): oblique
    /// stereographic on Bessel 1841.
    RdNew,
    /// Swiss LV95 (EPSG:2056) by swisstopo's approximate formulas (about 1 m).
    Lv95,
    /// ETRS89-extended / LAEA Europe (EPSG:3035), ellipsoidal Lambert azimuthal
    /// equal-area (Snyder), GRS80 taken as WGS84.
    LaeaEurope,
}

impl Crs {
    /// The CRS for an EPSG code, if supported.
    pub fn from_epsg(code: u32) -> Option<Crs> {
        let utm = |zone: u32| Crs::TransverseMercator {
            lon0: -183.0 + 6.0 * zone as f64,
            k0: 0.9996,
            false_e: 500_000.0,
        };
        match code {
            4326 | 4258 => Some(Crs::Geographic),
            5514 | 8353 | 2065 => Some(Crs::KrovakEastNorth),
            28992 | 7415 => Some(Crs::RdNew),
            2056 => Some(Crs::Lv95),
            // SWEREF99 TM and ETRS-TM35FIN: UTM 33 and 35 on GRS80.
            3006 => Some(utm(33)),
            3067 => Some(utm(35)),
            3035 => Some(Crs::LaeaEurope),
            32601..=32660 => Some(utm(code - 32600)),
            25828..=25838 => Some(utm(code - 25800)),
            3040..=3049 => Some(utm(code - 3040 + 28)),
            _ => None,
        }
    }

    /// Project WGS84 lon/lat (degrees) to this CRS.
    pub fn forward(&self, lon: f64, lat: f64) -> (f64, f64) {
        match *self {
            Crs::Geographic => (lon, lat),
            Crs::TransverseMercator { lon0, k0, false_e } => tm_forward(lon, lat, lon0, k0, false_e),
            Crs::Lv95 => {
                // swisstopo, "Approximate formulas for the transformation between Swiss
                // projection coordinates and WGS84".
                let p = (lat * 3600.0 - 169_028.66) / 10_000.0;
                let l = (lon * 3600.0 - 26_782.5) / 10_000.0;
                let e =
                    2_600_072.37 + 211_455.93 * l - 10_938.51 * l * p - 0.36 * l * p * p - 44.54 * l.powi(3);
                let n = 1_200_147.07 + 308_807.95 * p + 3_745.25 * l * l + 76.63 * p * p - 194.56 * l * l * p
                    + 119.79 * p.powi(3);
                (e, n)
            }
            Crs::LaeaEurope => laea_europe(lon, lat),
            Crs::RdNew => {
                let (blon, blat) = wgs84_to_bessel(lon, lat, &RD_HELMERT);
                oblique_stereographic(blon, blat)
            }
            Crs::KrovakEastNorth => {
                let (blon, blat) = wgs84_to_bessel(lon, lat, &SJTSK_HELMERT);
                let (south, west) = krovak(blon, blat);
                (-west, -south)
            }
        }
    }
}

const WGS84_A: f64 = 6_378_137.0;
const WGS84_F: f64 = 1.0 / 298.257_223_563;

fn tm_forward(lon: f64, lat: f64, lon0: f64, k0: f64, false_e: f64) -> (f64, f64) {
    let e2 = WGS84_F * (2.0 - WGS84_F);
    let ep2 = e2 / (1.0 - e2);
    let (phi, dl) = (lat.to_radians(), (lon - lon0).to_radians());
    let (s, c) = phi.sin_cos();
    let n = WGS84_A / (1.0 - e2 * s * s).sqrt();
    let t = (s / c).powi(2);
    let cc = ep2 * c * c;
    let a = dl * c;
    let (e4, e6) = (e2 * e2, e2 * e2 * e2);
    let m = WGS84_A
        * ((1.0 - e2 / 4.0 - 3.0 * e4 / 64.0 - 5.0 * e6 / 256.0) * phi
            - (3.0 * e2 / 8.0 + 3.0 * e4 / 32.0 + 45.0 * e6 / 1024.0) * (2.0 * phi).sin()
            + (15.0 * e4 / 256.0 + 45.0 * e6 / 1024.0) * (4.0 * phi).sin()
            - (35.0 * e6 / 3072.0) * (6.0 * phi).sin());
    let x = k0
        * n
        * (a + (1.0 - t + cc) * a.powi(3) / 6.0
            + (5.0 - 18.0 * t + t * t + 72.0 * cc - 58.0 * ep2) * a.powi(5) / 120.0);
    let y = k0
        * (m + n
            * (s / c)
            * (a * a / 2.0
                + (5.0 - t + 9.0 * cc + 4.0 * cc * cc) * a.powi(4) / 24.0
                + (61.0 - 58.0 * t + t * t + 600.0 * cc - 330.0 * ep2) * a.powi(6) / 720.0));
    let false_n = if lat < 0.0 { 10_000_000.0 } else { 0.0 };
    (x + false_e, y + false_n)
}

/// EPSG:3035: centre 52 N 10 E, false easting 4 321 000 m, northing 3 210 000 m.
fn laea_europe(lon: f64, lat: f64) -> (f64, f64) {
    let e2 = WGS84_F * (2.0 - WGS84_F);
    let e = e2.sqrt();
    let q = |phi: f64| {
        let s = phi.sin();
        (1.0 - e2) * (s / (1.0 - e2 * s * s) - (1.0 / (2.0 * e)) * ((1.0 - e * s) / (1.0 + e * s)).ln())
    };
    let qp = q(std::f64::consts::FRAC_PI_2);
    let rq = WGS84_A * (qp / 2.0).sqrt();
    let phi0 = 52f64.to_radians();
    let beta0 = (q(phi0) / qp).asin();
    let d = WGS84_A * phi0.cos() / ((1.0 - e2 * phi0.sin().powi(2)).sqrt() * rq * beta0.cos());
    let beta = (q(lat.to_radians()) / qp).asin();
    let dl = (lon - 10.0).to_radians();
    let b = rq * (2.0 / (1.0 + beta0.sin() * beta.sin() + beta0.cos() * beta.cos() * dl.cos())).sqrt();
    let x = 4_321_000.0 + b * d * beta.cos() * dl.sin();
    let y = 3_210_000.0 + (b / d) * (beta0.cos() * beta.sin() - beta0.sin() * beta.cos() * dl.cos());
    (x, y)
}

const BESSEL_A: f64 = 6_377_397.155;
const BESSEL_F: f64 = 1.0 / 299.152_812_8;

/// 7-parameter Helmert, Bessel datum to WGS84, position-vector convention:
/// translation (m), rotation (arc seconds), scale (ppm).
struct Helmert {
    t: [f64; 3],
    r: [f64; 3],
    s: f64,
}

/// S-JTSK to WGS84 as used for Slovakia.
const SJTSK_HELMERT: Helmert = Helmert {
    t: [485.021, 169.465, 483.839],
    r: [7.786_342, 4.397_554, 4.102_655],
    s: 0.0,
};

/// Amersfoort to WGS84 (EPSG:15739 as in PROJ's +towgs84 for RD New).
const RD_HELMERT: Helmert = Helmert {
    t: [565.417, 50.3319, 465.552],
    r: [-0.398_957, 0.343_988, -1.877_4],
    s: 4.0725,
};

/// WGS84 to Bessel 1841 by the inverse of a position-vector Helmert.
fn wgs84_to_bessel(lon: f64, lat: f64, hp: &Helmert) -> (f64, f64) {
    let (t, r, s) = (hp.t, hp.r.map(|a: f64| (a / 3600.0).to_radians()), hp.s);
    let e2w = WGS84_F * (2.0 - WGS84_F);
    let (p, l) = (lat.to_radians(), lon.to_radians());
    let n = WGS84_A / (1.0 - e2w * p.sin().powi(2)).sqrt();
    let xw = [
        n * p.cos() * l.cos(),
        n * p.cos() * l.sin(),
        n * (1.0 - e2w) * p.sin(),
    ];
    // Inverse: X_b = R^T (X_w - T) / (1 + s), R in position-vector form.
    let d = [xw[0] - t[0], xw[1] - t[1], xw[2] - t[2]];
    let k = 1.0 / (1.0 + s * 1e-6);
    let xb = [
        k * (d[0] + r[2] * d[1] - r[1] * d[2]),
        k * (-r[2] * d[0] + d[1] + r[0] * d[2]),
        k * (r[1] * d[0] - r[0] * d[1] + d[2]),
    ];
    let e2 = BESSEL_F * (2.0 - BESSEL_F);
    let pr = xb[0].hypot(xb[1]);
    let mut phi = (xb[2] / (pr * (1.0 - e2))).atan();
    for _ in 0..6 {
        let nb = BESSEL_A / (1.0 - e2 * phi.sin().powi(2)).sqrt();
        let h = pr / phi.cos() - nb;
        phi = (xb[2] / (pr * (1.0 - e2 * nb / (nb + h)))).atan();
    }
    (xb[1].atan2(xb[0]).to_degrees(), phi.to_degrees())
}

/// RD New: oblique stereographic (EPSG method 9809) on Bessel 1841.
fn oblique_stereographic(lon: f64, lat: f64) -> (f64, f64) {
    let e2 = BESSEL_F * (2.0 - BESSEL_F);
    let e = e2.sqrt();
    let phi0 = (52.0 + 9.0 / 60.0 + 22.178 / 3600.0_f64).to_radians();
    let lam0 = (5.0 + 23.0 / 60.0 + 15.5 / 3600.0_f64).to_radians();
    let (k0, fe, fn_) = (0.999_907_9, 155_000.0, 463_000.0);
    let s0 = phi0.sin();
    let rho0 = BESSEL_A * (1.0 - e2) / (1.0 - e2 * s0 * s0).powf(1.5);
    let nu0 = BESSEL_A / (1.0 - e2 * s0 * s0).sqrt();
    let r = (rho0 * nu0).sqrt();
    let n = (1.0 + e2 * phi0.cos().powi(4) / (1.0 - e2)).sqrt();
    let w = |phi: f64| {
        let s = phi.sin();
        ((1.0 + s) / (1.0 - s) * ((1.0 - e * s) / (1.0 + e * s)).powf(e)).powf(n)
    };
    let w1 = w(phi0);
    let sin_chi00 = (w1 - 1.0) / (w1 + 1.0);
    let c = (n + s0) * (1.0 - sin_chi00) / ((n - s0) * (1.0 + sin_chi00));
    let w2 = c * w1;
    let chi0 = ((w2 - 1.0) / (w2 + 1.0)).asin();
    let (phi, lam) = (lat.to_radians(), lon.to_radians());
    let big_l = n * (lam - lam0);
    let wv = c * w(phi);
    let chi = ((wv - 1.0) / (wv + 1.0)).asin();
    let b = 1.0 + chi.sin() * chi0.sin() + chi.cos() * chi0.cos() * big_l.cos();
    (
        fe + 2.0 * r * k0 * chi.cos() * big_l.sin() / b,
        fn_ + 2.0 * r * k0 * (chi.sin() * chi0.cos() - chi.cos() * chi0.sin() * big_l.cos()) / b,
    )
}

/// Krovak (EPSG method 9819) on Bessel 1841: returns (southing, westing).
fn krovak(lon: f64, lat: f64) -> (f64, f64) {
    use std::f64::consts::FRAC_PI_4;
    let e2 = BESSEL_F * (2.0 - BESSEL_F);
    let e = e2.sqrt();
    let phi_c = 49.5_f64.to_radians();
    let lon0 = (24.0 + 50.0 / 60.0_f64).to_radians();
    let alpha_c = (30.0 + 17.0 / 60.0 + 17.303_11 / 3600.0_f64).to_radians();
    let phi_p = 78.5_f64.to_radians();
    let kp = 0.9999;
    let a = BESSEL_A * (1.0 - e2).sqrt() / (1.0 - e2 * phi_c.sin().powi(2));
    let b = (1.0 + e2 * phi_c.cos().powi(4) / (1.0 - e2)).sqrt();
    let g0 = (phi_c.sin() / b).asin();
    let esin = |p: f64| ((1.0 + e * p.sin()) / (1.0 - e * p.sin())).powf(e * b / 2.0);
    let t0 = (FRAC_PI_4 + g0 / 2.0).tan() * esin(phi_c) / (FRAC_PI_4 + phi_c / 2.0).tan().powf(b);
    let n = phi_p.sin();
    let r0 = kp * a / phi_p.tan();
    let (phi, lam) = (lat.to_radians(), lon.to_radians());
    let u = 2.0 * ((t0 * (phi / 2.0 + FRAC_PI_4).tan().powf(b) / esin(phi)).atan() - FRAC_PI_4);
    let v = b * (lon0 - lam);
    let t = (alpha_c.cos() * u.sin() + alpha_c.sin() * u.cos() * v.cos()).asin();
    let d = (u.cos() * v.sin() / t.cos()).asin();
    let theta = n * d;
    let r = r0 * (FRAC_PI_4 + phi_p / 2.0).tan().powf(n) / (t / 2.0 + FRAC_PI_4).tan().powf(n);
    (r * theta.cos(), r * theta.sin())
}

/// A window of a surface model.
pub struct Surface {
    pub crs: Crs,
    /// Projected coordinates of the top-left corner of the first pixel.
    x0: f64,
    y0: f64,
    sx: f64,
    sy: f64,
    w: usize,
    h: usize,
    data: Vec<f32>,
}

/// Samples a surface near one local point through an affine fit of the
/// projection (three exact projections instead of one per sample; the error is
/// millimetres within a few hundred metres).
pub struct LocalSampler<'a> {
    s: &'a Surface,
    at: tm_core::Local,
    a: [f64; 6],
}

impl LocalSampler<'_> {
    /// Surface height at a local point, NaN outside or on nodata.
    pub fn at(&self, p: tm_core::Local) -> f32 {
        let (dx, dy) = (p.x - self.at.x, p.y - self.at.y);
        let a = &self.a;
        self.s
            .pixel(a[0] + a[1] * dx + a[2] * dy, a[3] + a[4] * dx + a[5] * dy)
    }
}

impl Surface {
    /// A surface from a grid: `x0, y0` the projected top-left corner, `sx, sy`
    /// the pixel size, rows from the top, NaN for no data.
    pub fn from_grid(crs: Crs, x0: f64, y0: f64, sx: f64, sy: f64, w: usize, data: Vec<f32>) -> Surface {
        let h = data.len() / w.max(1);
        Surface {
            crs,
            x0,
            y0,
            sx,
            sy,
            w,
            h,
            data,
        }
    }

    /// A sampler for local points near `at` (see [`LocalSampler`]).
    pub fn near(&self, proj: &tm_core::Projection, at: tm_core::Local) -> LocalSampler<'_> {
        const D: f64 = 100.0;
        let f = |dx: f64, dy: f64| {
            let ll = proj.inverse(tm_core::Local::new(at.x + dx, at.y + dy));
            self.crs.forward(ll.lon, ll.lat)
        };
        let (o, ex, ey) = (f(0.0, 0.0), f(D, 0.0), f(0.0, D));
        LocalSampler {
            s: self,
            at,
            a: [
                o.0,
                (ex.0 - o.0) / D,
                (ey.0 - o.0) / D,
                o.1,
                (ex.1 - o.1) / D,
                (ey.1 - o.1) / D,
            ],
        }
    }

    /// Surface height at lon/lat (nearest pixel), NaN outside or on nodata.
    pub fn at(&self, lon: f64, lat: f64) -> f32 {
        let (x, y) = self.crs.forward(lon, lat);
        self.pixel(x, y)
    }

    /// Surface height at projected coordinates in this surface's CRS (nearest
    /// pixel), NaN outside or on nodata.
    pub fn at_xy(&self, x: f64, y: f64) -> f32 {
        self.pixel(x, y)
    }

    fn pixel(&self, x: f64, y: f64) -> f32 {
        let c = ((x - self.x0) / self.sx).floor();
        let r = ((self.y0 - y) / self.sy).floor();
        if c < 0.0 || r < 0.0 || c >= self.w as f64 || r >= self.h as f64 {
            return f32::NAN;
        }
        self.data[r as usize * self.w + c as usize]
    }

    /// Pixel size in metres (geographic rasters: approximate).
    pub fn pixel_m(&self) -> f64 {
        match self.crs {
            Crs::Geographic => self.sx * 111_320.0,
            _ => self.sx,
        }
    }
}

/// Read the part of a surface GeoTIFF covering `window`. The CRS comes from the
/// file's ProjectedCSTypeGeoKey / GeographicTypeGeoKey unless `epsg` is given.
pub fn read_surface(path: &Path, window: &Bbox, epsg: Option<u32>) -> Result<Option<Surface>> {
    let file = File::open(path).map_err(|e| ElevationError::Io(path.display().to_string(), e))?;
    let mut dec = Decoder::new(BufReader::new(file)).map_err(tiff_err)?;
    let (w, h) = dec.dimensions().map_err(tiff_err)?;
    let (w, h) = (w as usize, h as usize);
    let scale = dec.get_tag_f64_vec(Tag::ModelPixelScaleTag).map_err(tiff_err)?;
    let tie = dec.get_tag_f64_vec(Tag::ModelTiepointTag).map_err(tiff_err)?;
    if scale.len() < 2 || tie.len() < 6 {
        return Err(ElevationError::Format("missing GeoTIFF georeferencing".into()));
    }
    // The projected CRS wins over the geographic one it is based on.
    let (mut projected, mut geographic, mut pixel_is_point) = (None, None, false);
    if let Ok(keys) = dec.get_tag_u16_vec(Tag::GeoKeyDirectoryTag) {
        for k in keys.chunks(4).skip(1) {
            if k.len() == 4 && k[1] == 0 {
                match k[0] {
                    1025 => pixel_is_point = k[3] == 2,
                    3072 => projected = Some(u32::from(k[3])),
                    2048 => geographic = Some(u32::from(k[3])),
                    _ => {}
                }
            }
        }
    }
    let code = epsg.or(projected).or(geographic);
    let code = code
        .ok_or_else(|| ElevationError::Format("surface model: no EPSG code, pass --surface-epsg".into()))?;
    let crs = Crs::from_epsg(code).ok_or_else(|| {
        ElevationError::Format(format!(
            "surface model: EPSG:{code} is not supported (UTM, ETRS89-TM, S-JTSK Krovak, lon/lat)"
        ))
    })?;
    let nodata: Option<f32> = dec
        .get_tag_ascii_string(Tag::GdalNodata)
        .ok()
        .and_then(|s| s.trim_matches(char::from(0)).trim().parse().ok());
    let (sx, sy) = (scale[0], scale[1]);
    let half = if pixel_is_point { 0.5 } else { 0.0 };
    let x0 = tie[3] - (tie[0] + half) * sx;
    let y0 = tie[4] + (tie[1] + half) * sy;
    // Projected extent of the window: corners and edge midpoints.
    let (mut xmin, mut xmax, mut ymin, mut ymax) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for fx in [0.0, 0.5, 1.0] {
        for fy in [0.0, 0.5, 1.0] {
            let lon = window.min_lon + fx * (window.max_lon - window.min_lon);
            let lat = window.min_lat + fy * (window.max_lat - window.min_lat);
            let (x, y) = crs.forward(lon, lat);
            (xmin, xmax, ymin, ymax) = (xmin.min(x), xmax.max(x), ymin.min(y), ymax.max(y));
        }
    }
    let c_min = (((xmin - x0) / sx).floor() as i64 - 2).clamp(0, w as i64 - 1) as usize;
    let c_max = (((xmax - x0) / sx).ceil() as i64 + 2).clamp(0, w as i64 - 1) as usize;
    let r_min = (((y0 - ymax) / sy).floor() as i64 - 2).clamp(0, h as i64 - 1) as usize;
    let r_max = (((y0 - ymin) / sy).ceil() as i64 + 2).clamp(0, h as i64 - 1) as usize;
    if c_min >= c_max || r_min >= r_max {
        return Ok(None);
    }
    // Decode bands of tile rows in parallel, each with its own decoder.
    let (_, ch) = dec.chunk_dimensions();
    let ch = ch as usize;
    let bands: Vec<(usize, usize)> = (r_min / ch..=r_max / ch)
        .map(|b| ((b * ch).max(r_min), ((b + 1) * ch - 1).min(r_max)))
        .collect();
    let parts: Vec<Result<Vec<f32>>> = {
        use rayon::prelude::*;
        bands
            .par_iter()
            .map(|&(r0, r1)| {
                let file = File::open(path).map_err(|e| ElevationError::Io(path.display().to_string(), e))?;
                let mut dec = Decoder::new(BufReader::new(file)).map_err(tiff_err)?;
                read_pixels(&mut dec, w, h, (c_min, c_max, r0, r1), nodata)
            })
            .collect()
    };
    let mut data = Vec::with_capacity((c_max - c_min + 1) * (r_max - r_min + 1));
    for p in parts {
        data.extend(p?);
    }
    Ok(Some(Surface {
        crs,
        x0: x0 + c_min as f64 * sx,
        y0: y0 - r_min as f64 * sy,
        sx,
        sy,
        w: c_max - c_min + 1,
        h: r_max - r_min + 1,
        data,
    }))
}

/// One surface from windows of adjacent tiles on the same grid (same CRS and
/// pixel size, edges on whole pixels); gaps stay NaN. `None` for no parts.
pub fn mosaic(parts: Vec<Surface>) -> Option<Surface> {
    let first = parts.first()?;
    let (crs, sx, sy) = (first.crs, first.sx, first.sy);
    let parts: Vec<Surface> = parts
        .into_iter()
        .filter(|p| p.crs == crs && (p.sx - sx).abs() < 1e-9 && (p.sy - sy).abs() < 1e-9)
        .collect();
    let x0 = parts.iter().map(|p| p.x0).fold(f64::MAX, f64::min);
    let y0 = parts.iter().map(|p| p.y0).fold(f64::MIN, f64::max);
    let x1 = parts
        .iter()
        .map(|p| p.x0 + p.w as f64 * sx)
        .fold(f64::MIN, f64::max);
    let y1 = parts
        .iter()
        .map(|p| p.y0 - p.h as f64 * sy)
        .fold(f64::MAX, f64::min);
    let (w, h) = (
        ((x1 - x0) / sx).round() as usize,
        ((y0 - y1) / sy).round() as usize,
    );
    let mut data = vec![f32::NAN; w * h];
    for p in &parts {
        let c0 = ((p.x0 - x0) / sx).round() as usize;
        let r0 = ((y0 - p.y0) / sy).round() as usize;
        for r in 0..p.h.min(h.saturating_sub(r0)) {
            let n = p.w.min(w.saturating_sub(c0));
            let dst = &mut data[(r0 + r) * w + c0..][..n];
            for (d, s) in dst.iter_mut().zip(&p.data[r * p.w..][..n]) {
                if s.is_finite() {
                    *d = *s;
                }
            }
        }
    }
    Some(Surface {
        crs,
        x0,
        y0,
        sx,
        sy,
        w,
        h,
        data,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn krovak_matches_las_coordinates() {
        // ČÚZK DMP 1G sheet BENE09 (EPSG:5514): lon/lat corner 49.7764, 14.6982 lies
        // inside the sheet's LAS bounds x -727500..-725000, y -1080000..-1078000.
        let (x, y) = Crs::from_epsg(5514).unwrap().forward(14.71, 49.786);
        assert!(
            (-727_500.0..-725_000.0).contains(&x) && (-1_080_000.0..-1_078_000.0).contains(&y),
            "{x} {y}"
        );
    }

    #[test]
    fn mosaic_places_tiles() {
        let tile = |x0: f64, v: f32| Surface {
            crs: Crs::Geographic,
            x0,
            y0: 10.0,
            sx: 1.0,
            sy: 1.0,
            w: 2,
            h: 2,
            data: vec![v; 4],
        };
        let m = mosaic(vec![tile(0.0, 1.0), tile(3.0, 2.0)]).unwrap();
        assert_eq!((m.w, m.h), (5, 2));
        assert_eq!(m.data[0], 1.0);
        assert!(m.data[2].is_nan());
        assert_eq!(m.data[4], 2.0);
    }

    use super::*;

    // Reference values from PROJ (pyproj 3.6, EPSG:4326 -> target, always_xy).
    #[test]
    fn utm_matches_proj() {
        let c = Crs::from_epsg(32633).unwrap();
        let (x, y) = c.forward(17.107, 48.144);
        assert!(
            (x - 656_731.004).abs() < 0.01 && (y - 5_334_452.337).abs() < 0.01,
            "{x} {y}"
        );
        let c = Crs::from_epsg(3046).unwrap();
        let (x, y) = c.forward(22.0, 48.9);
        assert!(
            (x - 573_288.34).abs() < 0.01 && (y - 5_416_821.326).abs() < 0.01,
            "{x} {y}"
        );
    }

    #[test]
    fn lv95_matches_proj_within_two_metres() {
        let c = Crs::from_epsg(2056).unwrap();
        let (x, y) = c.forward(8.54, 47.372);
        // pyproj 3.6, EPSG:4326 -> EPSG:2056.
        assert!(
            (x - 2_683_183.165).abs() < 2.0 && (y - 1_247_379.086).abs() < 2.0,
            "{x} {y}"
        );
    }

    #[test]
    fn rd_new_matches_proj_within_a_metre() {
        let c = Crs::from_epsg(28992).unwrap();
        for ((lon, lat), (ex, ey)) in [
            // pyproj 3.6, EPSG:4326 -> EPSG:28992 (always_xy).
            ((4.477, 51.922), (92_386.973, 437_449.632)),
            ((5.387_638_9, 52.156_160_6), (155_029.795, 463_109.959)),
            ((6.566, 53.219), (233_737.039, 582_020.358)),
        ] {
            let (x, y) = c.forward(lon, lat);
            assert!(
                (x - ex).abs() < 1.0 && (y - ey).abs() < 1.0,
                "{lon} {lat}: {x} {y}"
            );
        }
    }

    #[test]
    fn krovak_matches_proj_within_a_metre() {
        let c = Crs::from_epsg(8353).unwrap();
        for ((lon, lat), (ex, ey)) in [
            ((17.107, 48.144), (-573_790.043, -1_280_825.772)),
            ((18.865, 49.175), (-434_562.83, -1_178_226.69)),
            ((22.0, 48.9), (-207_505.64, -1_221_907.329)),
        ] {
            let (x, y) = c.forward(lon, lat);
            assert!((x - ex).hypot(y - ey) < 1.0, "{lon},{lat}: {x} {y} vs {ex} {ey}");
        }
    }

    #[test]
    fn laea_matches_proj() {
        // pyproj 3.6, EPSG:4326 -> EPSG:3035.
        let (x, y) = Crs::from_epsg(3035).unwrap().forward(16.37, 48.21);
        assert!(
            (x - 4_793_982.420).abs() < 0.01 && (y - 2_808_914.514).abs() < 0.01,
            "{x} {y}"
        );
    }
}
