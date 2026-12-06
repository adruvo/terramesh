//! Open national orthophotos as a colour reference (plan-fidelity.md M22,
//! ADR 0022). Only derived colours go into a level, never imagery.
//!
//! Each source is served as Web Mercator tiles (XYZ or WMS GetMap in
//! EPSG:3857); tiles are fetched only where they are needed and cached.

use std::collections::HashMap;
use std::time::Duration;

use rayon::prelude::*;
use tm_cache::Cache;
use tm_core::{Bbox, DataSource};

const TTL: Duration = Duration::from_secs(365 * 24 * 3600);
/// Zoom of the colour tiles: about 0.4 m per pixel in Central Europe.
pub const ZOOM: u8 = 18;
const TILE: usize = 256;

enum Url {
    /// `{z}`, `{x}`, `{y}` template.
    Xyz(&'static str),
    /// WMS 1.3.0 GetMap base URL and layer, asked for EPSG:3857 tiles.
    Wms(&'static str, &'static str),
}

/// One orthophoto source.
pub struct Source {
    pub id: &'static str,
    url: Url,
}

/// Sources with a licence that allows derived data in a redistributed level
/// (research-fidelity.md section 3). First match wins.
pub const SOURCES: &[Source] = &[
    Source {
        id: "sk-zbgis",
        url: Url::Wms(
            "https://zbgisws.skgeodesy.sk/zbgis_ortofoto_wms/service.svc/get",
            "1",
        ),
    },
    Source {
        id: "cz-cuzk",
        url: Url::Xyz("https://ags.cuzk.gov.cz/arcgis1/rest/services/ORTOFOTO_WM/MapServer/tile/{z}/{y}/{x}"),
    },
    Source {
        id: "at-basemap",
        url: Url::Xyz(
            "https://mapsneu.wien.gv.at/basemap/bmaporthofoto30cm/normal/google3857/{z}/{y}/{x}.jpeg",
        ),
    },
    Source {
        id: "ch-swissimage",
        url: Url::Xyz(
            "https://wmts.geo.admin.ch/1.0.0/ch.swisstopo.swissimage/default/current/3857/{z}/{x}/{y}.jpeg",
        ),
    },
    Source {
        id: "nl-pdok",
        url: Url::Xyz(
            "https://service.pdok.nl/hwh/luchtfotorgb/wmts/v1_0/Actueel_orthoHR/EPSG:3857/{z}/{x}/{y}.jpeg",
        ),
    },
    Source {
        id: "fr-ign",
        url: Url::Xyz(
            "https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetTile&VERSION=1.0.0&LAYER=ORTHOIMAGERY.ORTHOPHOTOS&STYLE=normal&TILEMATRIXSET=PM&TILEMATRIX={z}&TILEROW={y}&TILECOL={x}&FORMAT=image/jpeg",
        ),
    },
    Source {
        id: "es-pnoa",
        url: Url::Xyz(
            "https://www.ign.es/wmts/pnoa-ma?service=WMTS&request=GetTile&version=1.0.0&layer=OI.OrthoimageCoverage&style=default&tilematrixset=GoogleMapsCompatible&tilematrix={z}&tilerow={y}&tilecol={x}&format=image/jpeg",
        ),
    },
];

impl Source {
    /// The source the registry picks for `bbox` (the one covering its centre).
    pub fn for_area(bbox: &Bbox) -> Option<&'static Source> {
        let r = tm_core::sources::for_area(tm_core::sources::Kind::RoofColour, bbox);
        let first = r.first()?;
        SOURCES.iter().find(|s| s.id == first.id)
    }

    pub fn credit(&self) -> DataSource {
        tm_core::sources::get(self.id).credit()
    }

    fn url(&self, x: u32, y: u32) -> String {
        let z = ZOOM;
        match self.url {
            Url::Xyz(t) => t
                .replace("{z}", &z.to_string())
                .replace("{x}", &x.to_string())
                .replace("{y}", &y.to_string()),
            Url::Wms(base, layer) => {
                let r = 20_037_508.342_789_244;
                let s = 2.0 * r / f64::from(1u32 << z);
                let (x0, y1) = (-r + f64::from(x) * s, r - f64::from(y) * s);
                format!(
                    "{base}?SERVICE=WMS&REQUEST=GetMap&VERSION=1.3.0&LAYERS={layer}&STYLES=&CRS=EPSG:3857&BBOX={:.3},{:.3},{:.3},{:.3}&WIDTH=256&HEIGHT=256&FORMAT=image/jpeg",
                    x0,
                    y1 - s,
                    x0 + s,
                    y1
                )
            }
        }
    }
}

/// Global pixel coordinates at [`ZOOM`] (Web Mercator).
pub fn pixel(lon: f64, lat: f64) -> (f64, f64) {
    let n = f64::from(1u32 << ZOOM) * TILE as f64;
    let y = (1.0 - lat.to_radians().tan().asinh() / std::f64::consts::PI) / 2.0 * n;
    ((lon + 180.0) / 360.0 * n, y)
}

/// Decoded RGB tiles of one source.
pub struct Ortho {
    pub source: &'static Source,
    tiles: HashMap<(u32, u32), Vec<u8>>,
}

impl Ortho {
    /// Fetch the tiles (x, y at [`ZOOM`]), at most 8 requests at a time; tiles
    /// that fail or are empty are left out.
    pub fn fetch(cache: &Cache, source: &'static Source, tiles: &[(u32, u32)]) -> Ortho {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(8).build();
        let get = |&(x, y): &(u32, u32)| -> Option<((u32, u32), Vec<u8>)> {
            let rel = format!("ortho/{}/{}/{x}/{y}.jpg", source.id, ZOOM);
            let path = cache.fetch(&source.url(x, y), &rel, TTL).ok()?;
            let bytes = std::fs::read(path).ok()?;
            let mut dec = zune_jpeg::JpegDecoder::new(&bytes);
            let px = dec.decode().ok()?;
            let info = dec.info()?;
            if usize::from(info.width) != TILE
                || usize::from(info.height) != TILE
                || px.len() != TILE * TILE * 3
            {
                return None;
            }
            // Empty tiles outside the coverage are one flat colour.
            let flat = px.as_chunks::<3>().0.iter().all(|c| c[..] == px[..3]);
            (!flat).then_some(((x, y), px))
        };
        let tiles: HashMap<_, _> = match pool {
            Ok(p) => p.install(|| tiles.par_iter().filter_map(get).collect()),
            Err(_) => tiles.iter().filter_map(get).collect(),
        };
        Ortho { source, tiles }
    }

    pub fn tile_count(&self) -> usize {
        self.tiles.len()
    }

    /// Colour at global pixel coordinates (see [`pixel`]).
    pub fn rgb(&self, px: f64, py: f64) -> Option<[u8; 3]> {
        let (x, y) = (px.floor() as i64, py.floor() as i64);
        if x < 0 || y < 0 {
            return None;
        }
        let t = self
            .tiles
            .get(&((x / TILE as i64) as u32, (y / TILE as i64) as u32))?;
        let i = ((y as usize % TILE) * TILE + x as usize % TILE) * 3;
        Some([t[i], t[i + 1], t[i + 2]])
    }
}
