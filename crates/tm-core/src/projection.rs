//! Local transverse Mercator projection on the WGS84 ellipsoid.
//!
//! Uses the Krüger series to fourth order in the third flattening `n`, which
//! keeps errors far below a millimetre within a few hundred kilometres of the
//! central meridian. The projection is centred on a point: that point maps to
//! (0, 0), `x` grows east and `y` north, scale factor 1 on the central meridian.

use serde::{Deserialize, Serialize};

use crate::geo::{LatLon, Local};

const A: f64 = 6_378_137.0;
const F: f64 = 1.0 / 298.257_223_563;

/// One projection for a whole run, so all stages agree on coordinates.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(from = "ProjectionSpec", into = "ProjectionSpec")]
pub struct Projection {
    origin: LatLon,
    k: Coefficients,
    /// Northing of the origin on its own meridian, subtracted so origin maps to y = 0.
    y0: f64,
}

/// Serialised form: only the origin, everything else is derived.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct ProjectionSpec {
    kind: String,
    origin: LatLon,
}

impl From<ProjectionSpec> for Projection {
    fn from(s: ProjectionSpec) -> Self {
        Projection::centered(s.origin)
    }
}

impl From<Projection> for ProjectionSpec {
    fn from(p: Projection) -> Self {
        ProjectionSpec {
            kind: "transverse_mercator_wgs84_k1".into(),
            origin: p.origin,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Coefficients {
    big_a: f64,
    sqrt_n_term: f64,
    alpha: [f64; 4],
    beta: [f64; 4],
    delta: [f64; 4],
}

impl Coefficients {
    fn wgs84() -> Self {
        let n = F / (2.0 - F);
        let (n2, n3, n4) = (n * n, n * n * n, n * n * n * n);
        Self {
            big_a: A / (1.0 + n) * (1.0 + n2 / 4.0 + n4 / 64.0),
            sqrt_n_term: 2.0 * n.sqrt() / (1.0 + n),
            alpha: [
                n / 2.0 - 2.0 / 3.0 * n2 + 5.0 / 16.0 * n3 + 41.0 / 180.0 * n4,
                13.0 / 48.0 * n2 - 3.0 / 5.0 * n3 + 557.0 / 1440.0 * n4,
                61.0 / 240.0 * n3 - 103.0 / 140.0 * n4,
                49561.0 / 161280.0 * n4,
            ],
            beta: [
                n / 2.0 - 2.0 / 3.0 * n2 + 37.0 / 96.0 * n3 - 1.0 / 360.0 * n4,
                1.0 / 48.0 * n2 + 1.0 / 15.0 * n3 - 437.0 / 1440.0 * n4,
                17.0 / 480.0 * n3 - 37.0 / 840.0 * n4,
                4397.0 / 161280.0 * n4,
            ],
            delta: [
                2.0 * n - 2.0 / 3.0 * n2 - 2.0 * n3 + 116.0 / 45.0 * n4,
                7.0 / 3.0 * n2 - 8.0 / 5.0 * n3 - 227.0 / 45.0 * n4,
                56.0 / 15.0 * n3 - 136.0 / 35.0 * n4,
                4279.0 / 630.0 * n4,
            ],
        }
    }
}

impl Projection {
    /// A projection centred on `origin`.
    pub fn centered(origin: LatLon) -> Self {
        let mut p = Self {
            origin,
            k: Coefficients::wgs84(),
            y0: 0.0,
        };
        p.y0 = p.raw_forward(origin.lat, origin.lon).1;
        p
    }

    pub fn origin(&self) -> LatLon {
        self.origin
    }

    fn raw_forward(&self, lat: f64, lon: f64) -> (f64, f64) {
        let c = &self.k;
        let phi = lat.to_radians();
        let dl = (lon - self.origin.lon).to_radians();
        let s = phi.sin();
        let t = (s.atanh() - c.sqrt_n_term * (c.sqrt_n_term * s).atanh()).sinh();
        let xi_p = t.atan2(dl.cos());
        let eta_p = (dl.sin() / (1.0 + t * t).sqrt()).atanh();
        let mut xi = xi_p;
        let mut eta = eta_p;
        for (j, a) in c.alpha.iter().enumerate() {
            let k2 = 2.0 * (j as f64 + 1.0);
            xi += a * (k2 * xi_p).sin() * (k2 * eta_p).cosh();
            eta += a * (k2 * xi_p).cos() * (k2 * eta_p).sinh();
        }
        (c.big_a * eta, c.big_a * xi)
    }

    /// Geographic to local metres.
    pub fn forward(&self, p: LatLon) -> Local {
        let (x, y) = self.raw_forward(p.lat, p.lon);
        Local::new(x, y - self.y0)
    }

    /// Local metres back to geographic.
    pub fn inverse(&self, p: Local) -> LatLon {
        let c = &self.k;
        let xi = (p.y + self.y0) / c.big_a;
        let eta = p.x / c.big_a;
        let mut xi_p = xi;
        let mut eta_p = eta;
        for (j, b) in c.beta.iter().enumerate() {
            let k2 = 2.0 * (j as f64 + 1.0);
            xi_p -= b * (k2 * xi).sin() * (k2 * eta).cosh();
            eta_p -= b * (k2 * xi).cos() * (k2 * eta).sinh();
        }
        let chi = (xi_p.sin() / eta_p.cosh()).asin();
        let mut phi = chi;
        for (j, d) in c.delta.iter().enumerate() {
            phi += d * (2.0 * (j as f64 + 1.0) * chi).sin();
        }
        let dl = eta_p.sinh().atan2(xi_p.cos());
        LatLon::new(phi.to_degrees(), self.origin.lon + dl.to_degrees())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Distance between two geographic points via the projection inverse.
    fn roundtrip_error(p: &Projection, q: LatLon) -> f64 {
        let local = p.forward(q);
        let back = p.inverse(local);
        // Convert the angular error to metres.
        let dlat = (back.lat - q.lat).to_radians() * A;
        let dlon = (back.lon - q.lon).to_radians() * A * q.lat.to_radians().cos();
        dlat.hypot(dlon)
    }

    #[test]
    fn origin_maps_to_zero() {
        let p = Projection::centered(LatLon::new(48.144, 17.109));
        let o = p.forward(p.origin());
        assert!(o.x.abs() < 1e-9 && o.y.abs() < 1e-9, "{o:?}");
    }

    #[test]
    fn roundtrip_under_a_millimetre_over_50_km() {
        for origin in [
            LatLon::new(48.144, 17.109),
            LatLon::new(0.0, 0.0),
            LatLon::new(-33.86, 151.21),
            LatLon::new(69.65, 18.96),
        ] {
            let p = Projection::centered(origin);
            for i in -10..=10 {
                for j in -10..=10 {
                    // About +-50 km in each direction.
                    let q = LatLon::new(origin.lat + i as f64 * 0.045, origin.lon + j as f64 * 0.07);
                    let e = roundtrip_error(&p, q);
                    assert!(e < 0.001, "round trip error {e} m at {q:?}");
                }
            }
        }
    }

    #[test]
    fn distances_match_known_scale() {
        // One minute of latitude near 48 deg N is about 1853 m on WGS84.
        let p = Projection::centered(LatLon::new(48.0, 17.0));
        let a = p.forward(LatLon::new(48.0, 17.0));
        let b = p.forward(LatLon::new(48.0 + 1.0 / 60.0, 17.0));
        let d = a.distance(b);
        assert!((d - 1853.3).abs() < 1.0, "got {d}");
        // East is +x and north is +y.
        let e = p.forward(LatLon::new(48.0, 17.01));
        assert!(e.x > 0.0 && e.y.abs() < 1.0);
        assert!(b.y > 0.0);
    }

    #[test]
    fn matches_proj_reference() {
        // Transverse Mercator, central meridian 15 E, k0 0.9996, false easting
        // 500 km. Reference values from PROJ 9 (cs2cs +proj=tmerc ...).
        let p = Projection::centered(LatLon::new(0.0, 15.0));
        for (q, re, rn) in [
            (LatLon::new(48.0, 17.0), 649_187.875, 5_318_235.614),
            (LatLon::new(48.0, 19.0), 798_356.817_7, 5_324_045.786_2),
            (LatLon::new(-33.9, 15.5), 546_228.176_3, -3_751_180.769_8),
        ] {
            let l = p.forward(q);
            let e = 500_000.0 + 0.9996 * l.x;
            let n = 0.9996 * (l.y + p.y0);
            assert!((e - re).abs() < 0.002, "easting {e} vs {re}");
            assert!((n - rn).abs() < 0.002, "northing {n} vs {rn}");
        }
    }
}
