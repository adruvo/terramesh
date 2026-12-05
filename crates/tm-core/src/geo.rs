use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// A WGS84 position in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LatLon {
    pub lat: f64,
    pub lon: f64,
}

impl LatLon {
    pub const fn new(lat: f64, lon: f64) -> Self {
        Self { lat, lon }
    }
}

/// A position in the local projected plane, metres. `x` points east, `y` north.
///
/// Exporters convert to their own axis convention (glTF: x east, y up, z south).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Local {
    pub x: f64,
    pub y: f64,
}

impl Local {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn distance(self, other: Local) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

/// A geographic bounding box in degrees. Areas crossing the antimeridian are
/// not supported.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bbox {
    pub min_lon: f64,
    pub min_lat: f64,
    pub max_lon: f64,
    pub max_lat: f64,
}

impl Bbox {
    pub fn new(min_lon: f64, min_lat: f64, max_lon: f64, max_lat: f64) -> Result<Self> {
        let b = Self {
            min_lon,
            min_lat,
            max_lon,
            max_lat,
        };
        b.validate()?;
        Ok(b)
    }

    fn validate(&self) -> Result<()> {
        let all = [self.min_lon, self.min_lat, self.max_lon, self.max_lat];
        if all.iter().any(|v| !v.is_finite()) {
            return Err(Error::InvalidBbox("values must be finite".into()));
        }
        if !(-180.0..=180.0).contains(&self.min_lon) || !(-180.0..=180.0).contains(&self.max_lon) {
            return Err(Error::InvalidBbox("longitude must be within -180..180".into()));
        }
        if !(-85.0..=85.0).contains(&self.min_lat) || !(-85.0..=85.0).contains(&self.max_lat) {
            return Err(Error::InvalidBbox("latitude must be within -85..85".into()));
        }
        if self.min_lon >= self.max_lon || self.min_lat >= self.max_lat {
            return Err(Error::InvalidBbox("min must be smaller than max".into()));
        }
        Ok(())
    }

    pub fn center(&self) -> LatLon {
        LatLon::new(
            (self.min_lat + self.max_lat) / 2.0,
            (self.min_lon + self.max_lon) / 2.0,
        )
    }

    pub fn contains(&self, p: LatLon) -> bool {
        p.lon >= self.min_lon && p.lon <= self.max_lon && p.lat >= self.min_lat && p.lat <= self.max_lat
    }

    /// Grow the box by `metres` on every side (spherical approximation, good
    /// enough for buffers of a few hundred metres).
    pub fn buffered(&self, metres: f64) -> Bbox {
        const M_PER_DEG: f64 = 111_320.0;
        let dlat = metres / M_PER_DEG;
        let mid = self.center().lat.to_radians().cos().max(0.01);
        let dlon = metres / (M_PER_DEG * mid);
        Bbox {
            min_lon: (self.min_lon - dlon).max(-180.0),
            min_lat: (self.min_lat - dlat).max(-85.0),
            max_lon: (self.max_lon + dlon).min(180.0),
            max_lat: (self.max_lat + dlat).min(85.0),
        }
    }
}

impl FromStr for Bbox {
    type Err = Error;

    /// Parses `min_lon,min_lat,max_lon,max_lat`.
    fn from_str(s: &str) -> Result<Self> {
        let parts: Vec<f64> = s
            .split(',')
            .map(|p| p.trim().parse::<f64>())
            .collect::<std::result::Result<_, _>>()
            .map_err(|_| Error::InvalidBbox(format!("not four numbers: {s}")))?;
        match parts.as_slice() {
            [a, b, c, d] => Bbox::new(*a, *b, *c, *d),
            _ => Err(Error::InvalidBbox(format!(
                "expected min_lon,min_lat,max_lon,max_lat, got {s}"
            ))),
        }
    }
}

impl fmt::Display for Bbox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{},{},{},{}",
            self.min_lon, self.min_lat, self.max_lon, self.max_lat
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_validates() {
        let b: Bbox = "17.10,48.138,17.118,48.150".parse().unwrap();
        assert_eq!(b.min_lon, 17.10);
        assert!(b.contains(b.center()));
        assert!("17.1,48.1,17.0,48.2".parse::<Bbox>().is_err());
        assert!("17.1,48.1,17.2".parse::<Bbox>().is_err());
        assert!("a,b,c,d".parse::<Bbox>().is_err());
        assert!("0,89,1,89.5".parse::<Bbox>().is_err());
    }

    #[test]
    fn buffer_grows_box() {
        let b: Bbox = "17.10,48.138,17.118,48.150".parse().unwrap();
        let g = b.buffered(200.0);
        assert!(g.min_lon < b.min_lon && g.max_lat > b.max_lat);
        assert_eq!(b.to_string().parse::<Bbox>().unwrap(), b);
    }
}
