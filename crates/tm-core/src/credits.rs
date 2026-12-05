//! Registry of the data sources used in a run, turned into attribution text.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// A data source whose licence requires attribution.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DataSource {
    OpenStreetMap,
    CopernicusGlo30,
    EsaWorldCover,
    AwsTerrainTiles,
    OvertureMaps,
    /// A source with its own attribution line, e.g. one of Mapterhorn's national surveys.
    Other {
        name: String,
        attribution: String,
    },
}

impl DataSource {
    pub fn attribution(&self) -> String {
        match self {
            Self::OpenStreetMap => {
                "Map data © OpenStreetMap contributors, ODbL - https://www.openstreetmap.org/copyright".into()
            }
            Self::CopernicusGlo30 => "Produced using Copernicus WorldDEM-30 © DLR e.V. 2010-2014 and © Airbus Defence and Space GmbH 2014-2018 provided under COPERNICUS by the European Union and ESA; all rights reserved".into(),
            Self::EsaWorldCover => "© ESA WorldCover project 2021 / Contains modified Copernicus Sentinel data (2021) processed by ESA WorldCover consortium, CC BY 4.0".into(),
            Self::AwsTerrainTiles => "Elevation: Terrain Tiles (Mapzen / Linux Foundation), see https://github.com/tilezen/joerd/blob/master/docs/attribution.md".into(),
            Self::OvertureMaps => "© OpenStreetMap contributors, Overture Maps Foundation".into(),
            Self::Other { name, attribution } => format!("{name}: {attribution}"),
        }
    }
}

/// The set of sources actually used, in a stable order.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Credits {
    sources: BTreeSet<DataSource>,
}

impl Credits {
    pub fn add(&mut self, s: DataSource) {
        self.sources.insert(s);
    }

    pub fn merge(&mut self, other: &Credits) {
        self.sources.extend(other.sources.iter().cloned());
    }

    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    pub fn lines(&self) -> Vec<String> {
        self.sources.iter().map(DataSource::attribution).collect()
    }

    /// Full text for CREDITS.txt.
    pub fn text(&self) -> String {
        let mut s = String::from("Generated with Terramesh. This level contains data from:\n\n");
        for l in self.lines() {
            s.push_str("- ");
            s.push_str(&l);
            s.push('\n');
        }
        s
    }

    /// Short single-line form for glTF `asset.copyright`.
    pub fn short(&self) -> String {
        self.lines().join("; ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credits_are_unique_and_ordered() {
        let mut c = Credits::default();
        c.add(DataSource::EsaWorldCover);
        c.add(DataSource::OpenStreetMap);
        c.add(DataSource::OpenStreetMap);
        assert_eq!(c.lines().len(), 2);
        assert!(c.lines()[0].contains("OpenStreetMap"));
        assert!(c.text().contains("ESA WorldCover"));
    }
}
