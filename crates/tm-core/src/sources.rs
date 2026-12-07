//! Registry of every data source Terramesh can use (ADR 0028): where it applies,
//! its licence and credit line. Modules ask the registry whether a source covers
//! an area instead of keeping their own boxes; `terramesh sources` and
//! `docs/coverage.md` are generated from it.

use crate::{Bbox, DataSource};

/// What a source contributes to a level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Map,
    Elevation,
    LandCover,
    Canopy,
    LeafType,
    Trees,
    Buildings,
    RoofColour,
    Fields,
    SurfaceModel,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Map => "map",
            Kind::Elevation => "elevation",
            Kind::LandCover => "land cover",
            Kind::Canopy => "tree heights",
            Kind::LeafType => "leaf type",
            Kind::Trees => "tree register",
            Kind::Buildings => "LoD2 buildings",
            Kind::RoofColour => "roof colours",
            Kind::Fields => "field parcels",
            Kind::SurfaceModel => "building heights",
        }
    }
}

/// How a source's area is tested against the requested box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Match {
    /// Everywhere.
    Global,
    /// The whole requested box lies inside the source's area (tiled national data
    /// whose box is rough: a partial overlap would leave holes).
    Contains,
    /// The centre of the requested box lies inside (one source per area).
    Centre,
    /// Any overlap (the service returns only what exists).
    Overlaps,
}

/// One source. `area` is min lon, min lat, max lon, max lat (rough boxes;
/// what lies outside the real coverage comes back empty).
#[derive(Debug, Clone, Copy)]
pub struct Source {
    pub id: &'static str,
    pub kind: Kind,
    pub region: &'static str,
    pub area: [f64; 4],
    pub matching: Match,
    pub name: &'static str,
    pub licence: &'static str,
    pub attribution: &'static str,
    /// Host the CLI contacts, for the coverage page and `--check`.
    pub host: &'static str,
    /// Environment variables the source needs (keys), if any.
    pub needs: &'static str,
}

const WORLD: [f64; 4] = [-180.0, -90.0, 180.0, 90.0];

pub const SOURCES: &[Source] = &[
    Source {
        id: "osm",
        kind: Kind::Map,
        region: "World",
        area: WORLD,
        matching: Match::Global,
        name: "OpenStreetMap",
        licence: "ODbL 1.0",
        attribution: "",
        host: "download.geofabrik.de",
        needs: "",
    },
    Source {
        id: "mapterhorn",
        kind: Kind::Elevation,
        region: "World (national lidar where Mapterhorn has it)",
        area: WORLD,
        matching: Match::Global,
        name: "Mapterhorn terrain",
        licence: "per national source (CC BY, CC0, OGL ...)",
        attribution: "",
        host: "download.mapterhorn.com",
        needs: "",
    },
    Source {
        id: "glo30",
        kind: Kind::Elevation,
        region: "World (fallback)",
        area: WORLD,
        matching: Match::Global,
        name: "Copernicus GLO-30 DEM",
        licence: "Copernicus DEM licence",
        attribution: "",
        host: "copernicus-dem-30m.s3.amazonaws.com",
        needs: "",
    },
    Source {
        id: "worldcover",
        kind: Kind::LandCover,
        region: "World",
        area: WORLD,
        matching: Match::Global,
        name: "ESA WorldCover 2021",
        licence: "CC BY 4.0",
        attribution: "",
        host: "esa-worldcover.s3.eu-central-1.amazonaws.com",
        needs: "",
    },
    Source {
        id: "chmv2",
        kind: Kind::Canopy,
        region: "World",
        area: WORLD,
        matching: Match::Global,
        name: "Meta and WRI canopy height (CHMv2)",
        licence: "CC BY 4.0",
        attribution: "Meta and World Resources Institute (WRI) - 2026. Version 2 High Resolution Canopy Height Maps (CHMv2). Source imagery for CHM © 2016 Vantor. CC BY 4.0",
        host: "dataforgood-fb-data.s3.amazonaws.com",
        needs: "",
    },
    Source {
        id: "hrl-dlt",
        kind: Kind::LeafType,
        region: "Europe (EEA38 + UK)",
        area: [-31.5, 27.5, 45.0, 71.5],
        matching: Match::Overlaps,
        name: "Copernicus HRL Dominant Leaf Type 2024",
        licence: "Copernicus Land, free and open",
        attribution: "Copernicus Land Monitoring Service, High Resolution Layer Dominant Leaf Type 2024 (European Union, EEA)",
        host: "eodata.dataspace.copernicus.eu",
        needs: "CDSE_S3_ACCESS_KEY, CDSE_S3_SECRET_KEY",
    },
    Source {
        id: "wien-trees",
        kind: Kind::Trees,
        region: "Vienna",
        area: [16.18, 48.11, 16.58, 48.33],
        matching: Match::Overlaps,
        name: "Vienna tree register",
        licence: "CC BY 4.0",
        attribution: "Stadt Wien - data.wien.gv.at, Baumkataster (CC BY 4.0)",
        host: "data.wien.gv.at",
        needs: "",
    },
    Source {
        id: "nl-3dbag",
        kind: Kind::Buildings,
        region: "Netherlands",
        area: [3.2, 50.7, 7.3, 53.6],
        matching: Match::Contains,
        name: "3DBAG",
        licence: "CC BY 4.0",
        attribution: "© 3DBAG by tudelft3d and 3DGI (CC BY 4.0, https://docs.3dbag.nl/en/copyright)",
        host: "data.3dbag.nl",
        needs: "",
    },
    Source {
        id: "ch-swissbuildings3d",
        kind: Kind::Buildings,
        region: "Switzerland",
        area: [5.9, 45.8, 10.5, 47.85],
        matching: Match::Contains,
        name: "swissBUILDINGS3D 3.0",
        licence: "swisstopo open geodata",
        attribution: "© swisstopo, swissBUILDINGS3D 3.0",
        host: "data.geo.admin.ch",
        needs: "",
    },
    Source {
        id: "by-lod2",
        kind: Kind::Buildings,
        region: "Bavaria",
        area: [8.9, 47.2, 13.9, 50.6],
        matching: Match::Contains,
        name: "Bavarian LoD2 buildings",
        licence: "CC BY 4.0",
        attribution: "Bayerische Vermessungsverwaltung - www.geodaten.bayern.de, 3D-Gebäudemodelle LoD2 (CC BY 4.0)",
        host: "download1.bayernwolke.de",
        needs: "",
    },
    Source {
        id: "nrw-lod2",
        kind: Kind::Buildings,
        region: "North Rhine-Westphalia",
        area: [5.86, 50.32, 9.47, 52.53],
        matching: Match::Contains,
        name: "NRW 3D-Gebäudemodell LoD2",
        licence: "dl-de/zero-2.0",
        attribution: "Land NRW (2026), Datenlizenz Deutschland - Zero - Version 2.0, 3D-Gebäudemodell LoD2",
        host: "www.opengeodata.nrw.de",
        needs: "",
    },
    Source {
        id: "be-lod2",
        kind: Kind::Buildings,
        region: "Berlin",
        area: [13.08, 52.33, 13.77, 52.68],
        matching: Match::Contains,
        name: "Berlin 3D-Gebäudemodelle LoD2",
        licence: "dl-de/zero-2.0",
        attribution: "Geoportal Berlin, 3D-Gebäudemodelle im Level of Detail 2 (LoD 2)",
        host: "gdi.berlin.de",
        needs: "",
    },
    Source {
        id: "bb-lod2",
        kind: Kind::Buildings,
        region: "Brandenburg",
        area: [11.26, 51.35, 14.77, 53.56],
        matching: Match::Contains,
        name: "Brandenburg 3D-Gebäudemodelle LoD2",
        licence: "dl-de/by-2.0",
        attribution: "© GeoBasis-DE/LGB, dl-de/by-2.0",
        host: "data.geobasis-bb.de",
        needs: "",
    },
    Source {
        id: "sn-lod2",
        kind: Kind::Buildings,
        region: "Saxony",
        area: [11.87, 50.17, 15.04, 51.69],
        matching: Match::Contains,
        name: "Saxony 3D-Stadtmodell LoD2",
        licence: "dl-de/by-2.0",
        attribution: "© GeoSN, dl-de/by-2.0",
        host: "geocloud.landesvermessung.sachsen.de",
        needs: "",
    },
    Source {
        id: "mv-lod2",
        kind: Kind::Buildings,
        region: "Mecklenburg-Vorpommern",
        area: [10.59, 53.11, 14.42, 54.69],
        matching: Match::Contains,
        name: "Mecklenburg-Vorpommern 3D-Gebäudemodelle LoD2",
        licence: "CC BY 4.0",
        attribution: "© GeoBasis-DE/M-V 2026, CC BY 4.0",
        host: "www.geodaten-mv.de",
        needs: "",
    },
    Source {
        id: "bw-lod2",
        kind: Kind::Buildings,
        region: "Baden-Württemberg",
        area: [7.51, 47.53, 10.50, 49.79],
        matching: Match::Contains,
        name: "Baden-Württemberg 3D-Gebäudemodell LoD2",
        licence: "dl-de/by-2.0",
        attribution: "LGL, www.lgl-bw.de, dl-de/by-2.0",
        host: "opengeodata.lgl-bw.de",
        needs: "",
    },
    Source {
        id: "rp-lod2",
        kind: Kind::Buildings,
        region: "Rhineland-Palatinate",
        area: [6.11, 48.96, 8.51, 50.94],
        matching: Match::Contains,
        name: "Rhineland-Palatinate 3D-Gebäudemodell LoD2",
        licence: "dl-de/by-2.0",
        attribution: "© GeoBasis-DE / LVermGeoRP 2026, dl-de/by-2.0",
        host: "geobasis-rlp.de",
        needs: "",
    },
    Source {
        id: "ni-lod2",
        kind: Kind::Buildings,
        region: "Lower Saxony",
        area: [6.65, 51.29, 11.60, 53.89],
        matching: Match::Contains,
        name: "Lower Saxony 3D-Gebäudemodelle LoD2",
        licence: "CC BY 4.0",
        attribution: "© LGLN 2026, CC BY 4.0",
        host: "lod2.s3.eu-de.cloud-object-storage.appdomain.cloud",
        needs: "",
    },
    Source {
        id: "sk-zbgis",
        kind: Kind::RoofColour,
        region: "Slovakia",
        area: [16.83, 47.73, 22.57, 49.61],
        matching: Match::Centre,
        name: "Orthophoto Slovakia (ZBGIS)",
        licence: "CC BY 4.0",
        attribution: "© GKÚ Bratislava, ÚGKK SR, CC BY 4.0",
        host: "zbgisws.skgeodesy.sk",
        needs: "",
    },
    Source {
        id: "cz-cuzk",
        kind: Kind::RoofColour,
        region: "Czech Republic",
        area: [12.09, 48.55, 18.86, 51.06],
        matching: Match::Centre,
        name: "Orthophoto Czechia (ČÚZK)",
        licence: "CC BY 4.0",
        attribution: "© ČÚZK, CC BY 4.0",
        host: "ags.cuzk.gov.cz",
        needs: "",
    },
    Source {
        id: "at-basemap",
        kind: Kind::RoofColour,
        region: "Austria",
        area: [9.53, 46.37, 17.16, 49.02],
        matching: Match::Centre,
        name: "Orthophoto Austria (basemap.at)",
        licence: "CC BY 4.0",
        attribution: "Datenquelle: basemap.at, CC BY 4.0",
        host: "mapsneu.wien.gv.at",
        needs: "",
    },
    Source {
        id: "ch-swissimage",
        kind: Kind::RoofColour,
        region: "Switzerland",
        area: [5.95, 45.82, 10.49, 47.81],
        matching: Match::Centre,
        name: "SWISSIMAGE (swisstopo)",
        licence: "swisstopo open geodata",
        attribution: "© swisstopo",
        host: "wmts.geo.admin.ch",
        needs: "",
    },
    Source {
        id: "nl-pdok",
        kind: Kind::RoofColour,
        region: "Netherlands",
        area: [3.2, 50.75, 7.22, 53.7],
        matching: Match::Centre,
        name: "Luchtfoto (PDOK, Beeldmateriaal Nederland)",
        licence: "CC BY 4.0",
        attribution: "© Beeldmateriaal Nederland, CC BY 4.0",
        host: "service.pdok.nl",
        needs: "",
    },
    Source {
        id: "fr-ign",
        kind: Kind::RoofColour,
        region: "France",
        area: [-5.2, 41.3, 9.6, 51.1],
        matching: Match::Centre,
        name: "BD ORTHO (IGN)",
        licence: "Licence Ouverte 2.0",
        attribution: "© IGN, BD ORTHO, Licence Ouverte 2.0",
        host: "data.geopf.fr",
        needs: "",
    },
    Source {
        id: "es-pnoa",
        kind: Kind::RoofColour,
        region: "Spain",
        area: [-9.4, 35.9, 4.4, 43.8],
        matching: Match::Centre,
        name: "PNOA máxima actualidad (IGN España)",
        licence: "CC BY 4.0",
        attribution: "CC BY 4.0 scne.es",
        host: "www.ign.es",
        needs: "",
    },
    Source {
        id: "at-invekos",
        kind: Kind::Fields,
        region: "Austria",
        area: [9.5, 46.35, 17.2, 49.05],
        matching: Match::Overlaps,
        name: "INVEKOS Schläge (AMA)",
        licence: "CC BY 4.0 AT",
        attribution: "INVEKOS Schläge, Agrarmarkt Austria (AMA), CC BY 4.0 AT",
        host: "gis.lfrz.gv.at",
        needs: "",
    },
    Source {
        id: "hfd-sk",
        kind: Kind::Fields,
        region: "Slovakia",
        area: [16.8, 47.7, 22.6, 49.7],
        matching: Match::Overlaps,
        name: "LPIS Slovakia, crop fields",
        licence: "CC0 1.0",
        attribution: "Pôdohospodárska platobná agentúra (APA), LPIS (via Fields of The World harmonized field data)",
        host: "data.source.coop",
        needs: "",
    },
    Source {
        id: "hfd-cz",
        kind: Kind::Fields,
        region: "Czech Republic",
        area: [12.0, 48.5, 18.9, 51.1],
        matching: Match::Overlaps,
        name: "LPIS Czech Republic, crop fields",
        licence: "CC0 1.0",
        attribution: "Ministerstvo zemědělství ČR, LPIS (via Fields of The World harmonized field data)",
        host: "data.source.coop",
        needs: "",
    },
    Source {
        id: "hfd-nl",
        kind: Kind::Fields,
        region: "Netherlands",
        area: [3.3, 50.7, 7.3, 53.6],
        matching: Match::Overlaps,
        name: "BRP Gewaspercelen",
        licence: "CC0 1.0",
        attribution: "RVO / PDOK, Basisregistratie Gewaspercelen (via Fields of The World harmonized field data)",
        host: "data.source.coop",
        needs: "",
    },
    Source {
        id: "hfd-dk",
        kind: Kind::Fields,
        region: "Denmark",
        area: [8.0, 54.5, 15.2, 57.8],
        matching: Match::Overlaps,
        name: "Marker (Danish crop fields)",
        licence: "CC0 1.0",
        attribution: "Landbrugsstyrelsen (Danish Agricultural Agency) (via Fields of The World harmonized field data)",
        host: "data.source.coop",
        needs: "",
    },
    Source {
        id: "hfd-se",
        kind: Kind::Fields,
        region: "Sweden",
        area: [11.0, 55.3, 24.2, 69.1],
        matching: Match::Overlaps,
        name: "Jordbruksskiften",
        licence: "CC0 1.0",
        attribution: "Jordbruksverket (via Fields of The World harmonized field data)",
        host: "data.source.coop",
        needs: "",
    },
    Source {
        id: "hfd-be_wal",
        kind: Kind::Fields,
        region: "Wallonia (Belgium)",
        area: [2.8, 49.5, 6.4, 50.8],
        matching: Match::Overlaps,
        name: "Parcellaire Agricole Anonyme",
        licence: "CC BY 4.0",
        attribution: "SPW Wallonie, Parcellaire Agricole Anonyme; European Commission JRC, EuroCrops (via Fields of The World harmonized field data)",
        host: "data.source.coop",
        needs: "",
    },
    Source {
        id: "hfd-de_by",
        kind: Kind::Fields,
        region: "Bavaria",
        area: [9.0, 47.3, 13.9, 50.6],
        matching: Match::Overlaps,
        name: "Bavarian field boundaries",
        licence: "CC BY 4.0",
        attribution: "Datenquelle: Bayerische Vermessungsverwaltung - www.geodaten.bayern.de (via Fields of The World harmonized field data)",
        host: "data.source.coop",
        needs: "",
    },
    Source {
        id: "hfd-de_nrw",
        kind: Kind::Fields,
        region: "North Rhine-Westphalia",
        area: [5.9, 50.3, 9.5, 52.6],
        matching: Match::Overlaps,
        name: "NRW field blocks",
        licence: "dl-de/by-2.0",
        attribution: "Land NRW / Open.NRW, dl-de/by-2.0 (via Fields of The World harmonized field data)",
        host: "data.source.coop",
        needs: "",
    },
    Source {
        id: "hfd-de_bb",
        kind: Kind::Fields,
        region: "Berlin and Brandenburg",
        area: [11.2, 51.3, 14.8, 53.6],
        matching: Match::Overlaps,
        name: "Brandenburg field boundaries",
        licence: "dl-de/by-2.0",
        attribution: "Land Brandenburg, dl-de/by-2.0 (via Fields of The World harmonized field data)",
        host: "data.source.coop",
        needs: "",
    },
    Source {
        id: "hfd-de_nds",
        kind: Kind::Fields,
        region: "Lower Saxony, Bremen, Hamburg",
        area: [6.6, 51.3, 11.7, 53.9],
        matching: Match::Overlaps,
        name: "Lower Saxony crop fields",
        licence: "dl-de/by-2.0",
        attribution: "© ML/SLA Niedersachsen, dl-de/by-2.0, Daten bearbeitet (via Fields of The World harmonized field data)",
        host: "data.source.coop",
        needs: "",
    },
    Source {
        id: "hfd-de_thuenen",
        kind: Kind::Fields,
        region: "Germany (crop type map)",
        area: [5.8, 47.2, 15.1, 55.1],
        matching: Match::Overlaps,
        name: "Thünen crop type map of Germany",
        licence: "CC BY 4.0",
        attribution: "Thünen-Institut, Tetteh et al. (2024), National-scale crop type maps for Germany (via Fields of The World harmonized field data)",
        host: "data.source.coop",
        needs: "",
    },
    Source {
        id: "hfd-lt",
        kind: Kind::Fields,
        region: "Lithuania",
        area: [21.0, 53.8, 26.9, 56.5],
        matching: Match::Overlaps,
        name: "Lithuanian crop fields",
        licence: "CC BY 4.0",
        attribution: "Nacionalinė mokėjimo agentūra prie Žemės ūkio ministerijos (via Fields of The World harmonized field data)",
        host: "data.source.coop",
        needs: "",
    },
    Source {
        id: "hfd-fi",
        kind: Kind::Fields,
        region: "Finland",
        area: [19.3, 59.7, 31.6, 70.1],
        matching: Match::Overlaps,
        name: "Maatalousmaa (Finnish crop fields)",
        licence: "CC BY 4.0",
        attribution: "Finnish Food Authority (Ruokavirasto) (via Fields of The World harmonized field data)",
        host: "data.source.coop",
        needs: "",
    },
    Source {
        id: "hfd-ie",
        kind: Kind::Fields,
        region: "Ireland",
        area: [-10.7, 51.4, -5.9, 55.4],
        matching: Match::Overlaps,
        name: "Geospatial aid application (GSAA)",
        licence: "CC BY 4.0",
        attribution: "Department of Agriculture, Food and the Marine, Ireland (via Fields of The World harmonized field data)",
        host: "data.source.coop",
        needs: "",
    },
    Source {
        id: "hfd-es",
        kind: Kind::Fields,
        region: "Spain",
        area: [-18.2, 27.6, 4.4, 43.9],
        matching: Match::Overlaps,
        name: "Cultivos Declarados SIGPAC",
        licence: "CC BY 4.0",
        attribution: "© FEGA / Ministerio de Agricultura, Pesca y Alimentación (via Fields of The World harmonized field data)",
        host: "data.source.coop",
        needs: "",
    },
    Source {
        id: "hfd-it_1",
        kind: Kind::Fields,
        region: "Tuscany (Italy)",
        area: [9.6, 42.2, 12.4, 44.5],
        matching: Match::Overlaps,
        name: "Tuscany crop fields (EuroCrops V2)",
        licence: "CC BY 4.0",
        attribution: "European Commission, Joint Research Centre - EuroCropsV2 (via Fields of The World harmonized field data)",
        host: "data.source.coop",
        needs: "",
    },
    Source {
        id: "nrw-dom1",
        kind: Kind::SurfaceModel,
        region: "North Rhine-Westphalia",
        area: [5.86, 50.32, 9.46, 52.53],
        matching: Match::Overlaps,
        name: "DOM1 surface model NRW (lidar, 1 m)",
        licence: "dl-de/zero-2.0",
        attribution: "Geobasis NRW, Digitales Oberflächenmodell 1 m (dl-de/zero-2.0)",
        host: "www.opengeodata.nrw.de",
        needs: "",
    },
    Source {
        id: "cz-dmp1g",
        kind: Kind::SurfaceModel,
        region: "Czech Republic",
        area: [12.09, 48.55, 18.86, 51.06],
        matching: Match::Overlaps,
        name: "DMP 1G surface model (ČÚZK)",
        licence: "ČÚZK open data, no conditions",
        attribution: "© ČÚZK, Digitální model povrchu ČR 1. generace (DMP 1G)",
        host: "openzu.cuzk.cz",
        needs: "",
    },
    Source {
        id: "ch-swisssurface3d",
        kind: Kind::SurfaceModel,
        region: "Switzerland",
        area: [5.9, 45.8, 10.5, 47.85],
        matching: Match::Overlaps,
        name: "swissSURFACE3D Raster (lidar, 0.5 m)",
        licence: "swisstopo open geodata",
        attribution: "© swisstopo, swissSURFACE3D Raster",
        host: "data.geo.admin.ch",
        needs: "",
    },
    Source {
        id: "at-als-dsm",
        kind: Kind::SurfaceModel,
        region: "Austria",
        area: [9.5, 46.37, 17.17, 49.02],
        matching: Match::Overlaps,
        name: "BEV ALS DSM (lidar, 1 m)",
        licence: "CC BY 4.0",
        attribution: "Datenquelle: BEV, ALS DSM",
        host: "data.bev.gv.at",
        needs: "",
    },
    Source {
        id: "ftw",
        kind: Kind::Fields,
        region: "World (predicted boundaries, no crops)",
        area: WORLD,
        matching: Match::Global,
        name: "Fields of The World, global predictions 2nd edition",
        licence: "CC BY 4.0",
        attribution: "Fields of The World (fieldsofthe.world), global field boundary predictions, 2nd edition, CC BY 4.0",
        host: "data.source.coop",
        needs: "",
    },
];

/// The source with this id. Panics on an unknown id (a programming error).
pub fn get(id: &str) -> &'static Source {
    SOURCES
        .iter()
        .find(|s| s.id == id)
        .unwrap_or_else(|| panic!("unknown source {id}"))
}

impl Source {
    /// Whether the source applies to `b` under its matching rule.
    pub fn covers(&self, b: &Bbox) -> bool {
        let a = self.area;
        match self.matching {
            Match::Global => true,
            Match::Contains => {
                b.min_lon >= a[0] && b.max_lon <= a[2] && b.min_lat >= a[1] && b.max_lat <= a[3]
            }
            Match::Centre => {
                let (x, y) = ((b.min_lon + b.max_lon) / 2.0, (b.min_lat + b.max_lat) / 2.0);
                x >= a[0] && x <= a[2] && y >= a[1] && y <= a[3]
            }
            Match::Overlaps => a[0] < b.max_lon && a[2] > b.min_lon && a[1] < b.max_lat && a[3] > b.min_lat,
        }
    }

    /// Keys it needs are set (or it needs none).
    pub fn has_keys(&self) -> bool {
        self.needs
            .split(',')
            .map(str::trim)
            .filter(|k| !k.is_empty())
            .all(|k| std::env::var(k).is_ok_and(|v| !v.is_empty()))
    }

    /// The credit line for `CREDITS.txt`.
    pub fn credit(&self) -> DataSource {
        match self.id {
            "osm" => DataSource::OpenStreetMap,
            "glo30" => DataSource::CopernicusGlo30,
            "worldcover" => DataSource::EsaWorldCover,
            _ => DataSource::Other {
                // The credit names of 3.0, so CREDITS.txt stays byte-identical.
                name: match self.kind {
                    Kind::Buildings => "LoD2 buildings",
                    Kind::Canopy => "Trees",
                    Kind::LeafType => "Leaf type",
                    Kind::Fields if self.id == "ftw" => "Field boundaries",
                    Kind::Fields => "Field parcels",
                    Kind::SurfaceModel => "Building heights",
                    _ => self.name,
                }
                .into(),
                attribution: self.attribution.into(),
            },
        }
    }
}

/// Sources of one kind that cover `b`, in registry order (first is preferred).
pub fn for_area(kind: Kind, b: &Bbox) -> Vec<&'static Source> {
    SOURCES.iter().filter(|s| s.kind == kind && s.covers(b)).collect()
}

/// `docs/coverage.md`: what is surveyed where, generated from the registry.
pub fn coverage_markdown() -> String {
    let mut s = String::from(
        "# Data coverage\n\nGenerated from the source registry (`crates/tm-core/src/sources.rs`, ADR 0028) by\n\
         `terramesh sources --markdown`; do not edit by hand. Every place on Earth gets the global\n\
         sources; the regional ones replace estimates with surveyed data where they cover the area.\n\
         `terramesh sources --bbox ...` shows what a given area uses.\n\n\
         | Data | Source | Where | Licence |\n|---|---|---|---|\n",
    );
    let mut list: Vec<&Source> = SOURCES.iter().collect();
    list.sort_by_key(|x| (x.kind, x.matching != Match::Global, x.region));
    for x in list {
        let keys = if x.needs.is_empty() {
            String::new()
        } else {
            format!(" (needs {})", x.needs)
        };
        s += &format!(
            "| {} | {}{} | {} | {} |\n",
            x.kind.label(),
            x.name,
            keys,
            x.region,
            x.licence
        );
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bbox(a: f64, b: f64, c: f64, d: f64) -> Bbox {
        Bbox {
            min_lon: a,
            min_lat: b,
            max_lon: c,
            max_lat: d,
        }
    }

    #[test]
    fn ids_are_unique() {
        let mut ids: Vec<&str> = SOURCES.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n);
    }

    #[test]
    fn reference_areas() {
        let ids = |b: &Bbox, k: Kind| for_area(k, b).iter().map(|s| s.id).collect::<Vec<_>>();
        let rotterdam = bbox(4.470, 51.918, 4.485, 51.926);
        assert_eq!(ids(&rotterdam, Kind::Buildings), ["nl-3dbag"]);
        assert_eq!(ids(&rotterdam, Kind::RoofColour), ["nl-pdok"]);
        let munich = bbox(11.57, 48.13, 11.58, 48.14);
        assert_eq!(ids(&munich, Kind::Buildings), ["by-lod2"]);
        let cologne = bbox(6.95, 50.93, 6.96, 50.94);
        // The 3DBAG and Rhineland-Palatinate boxes reach Cologne; 3DBAG returns nothing
        // there and NRW comes before Rhineland-Palatinate.
        assert_eq!(
            ids(&cologne, Kind::Buildings),
            ["nl-3dbag", "nrw-lod2", "rp-lod2"]
        );
        let berlin = bbox(13.40, 52.51, 13.41, 52.52);
        assert_eq!(ids(&berlin, Kind::Buildings), ["be-lod2", "bb-lod2"]);
        let stuttgart = bbox(9.17, 48.77, 9.18, 48.78);
        // Inside the Bavarian box too; Bavaria has no tiles there (404) and BW follows.
        assert_eq!(ids(&stuttgart, Kind::Buildings), ["by-lod2", "bw-lod2"]);
        let vienna = bbox(16.350, 48.205, 16.365, 48.215);
        assert_eq!(ids(&vienna, Kind::Trees), ["wien-trees"]);
        assert_eq!(ids(&vienna, Kind::RoofColour), ["at-basemap"]);
        let bratislava = bbox(17.100, 48.138, 17.118, 48.150);
        assert_eq!(ids(&bratislava, Kind::RoofColour)[0], "sk-zbgis");
        assert!(ids(&bratislava, Kind::Buildings).is_empty());
        let nyc = bbox(-74.01, 40.70, -74.00, 40.71);
        assert!(ids(&nyc, Kind::RoofColour).is_empty());
        assert_eq!(ids(&nyc, Kind::Map), ["osm"]);
    }
}
