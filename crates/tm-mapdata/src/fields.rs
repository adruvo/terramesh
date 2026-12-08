//! Surveyed agricultural parcels with their crop (ADR 0026): real field borders
//! and a colour per crop instead of one farmland colour.

use geo::Polygon;
use serde::{Deserialize, Serialize};

/// Crop groups that look different from above in early summer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Crop {
    Grassland,
    Fallow,
    Cereal,
    Maize,
    Oilseed,
    Legume,
    Root,
    Vegetable,
    Vineyard,
    Orchard,
    Other,
    /// A predicted field boundary without a crop (ADR 0029): keeps the colour of
    /// the ground class under it.
    Unknown,
}

impl Crop {
    /// From an Austrian AMA crop name (`snar_bezeichnung`, upper case German).
    pub fn from_ama(name: &str) -> Crop {
        let n = name.to_uppercase();
        let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
        if has(&["WEIN"]) {
            Crop::Vineyard
        } else if has(&[
            "OBST", "APFEL", "BIRNE", "MARILLE", "KIRSCH", "HOLUNDER", "NUSS", "ZWETSCH", "PFIRSICH",
        ]) {
            Crop::Orchard
        } else if has(&["BRACHE"]) {
            Crop::Fallow
        } else if has(&["MAIS"]) {
            Crop::Maize
        } else if has(&["ÖLKÜRBIS", "RAPS", "SONNENBLUME", "MOHN", "LEIN", "SENF"]) {
            Crop::Oilseed
        } else if has(&["SOJA", "ERBSE", "BOHNE", "LINSE", "LUPINE", "WICKE"]) {
            Crop::Legume
        } else if has(&[
            "WEIZEN",
            "GERSTE",
            "ROGGEN",
            "TRITICALE",
            "HAFER",
            "DINKEL",
            "EMMER",
            "GETREIDE",
            "HIRSE",
            "BUCHWEIZEN",
        ]) {
            Crop::Cereal
        } else if has(&["KARTOFFEL", "RÜBE", "RUEBE"]) {
            Crop::Root
        } else if has(&[
            "GEMÜSE", "GEMUESE", "ZWIEBEL", "KRAUT", "SPARGEL", "KÜRBIS", "ERDBEER", "KAROTTE",
        ]) {
            Crop::Vegetable
        } else if has(&[
            "WIESE",
            "WEIDE",
            "GRÜNLAND",
            "GRUENLAND",
            "ALM",
            "KLEE",
            "LUZERNE",
            "FELDFUTTER",
            "GRAS",
        ]) {
            Crop::Grassland
        } else {
            Crop::Other
        }
    }

    /// From a HCAT crop name (Harmonised Crop Classification, `hcat:name`, lower
    /// case English words joined by `_`, e.g. `grain_maize_corn_popcorn`).
    pub fn from_hcat(name: &str) -> Crop {
        let n = name.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
        if has(&["vine", "grape"]) {
            Crop::Vineyard
        } else if has(&[
            "orchard", "olive", "nut", "citrus", "apple", "pear", "cherr", "plum", "tree",
        ]) {
            Crop::Orchard
        } else if has(&["fallow"]) {
            Crop::Fallow
        } else if has(&[
            "grass", "pasture", "meadow", "clover", "alfalfa", "lucerne", "hay",
        ]) {
            Crop::Grassland
        } else if has(&["maize", "corn"]) {
            Crop::Maize
        } else if has(&[
            "wheat",
            "barley",
            "rye",
            "oat",
            "triticale",
            "spelt",
            "cereal",
            "rice",
            "millet",
            "sorghum",
            "buckwheat",
            "grain",
        ]) {
            Crop::Cereal
        } else if has(&["rape", "sunflower", "soy", "oil", "linseed", "flax", "hemp"]) {
            Crop::Oilseed
        } else if has(&[
            "legume", "pea", "bean", "lupin", "lentil", "chickpea", "pulse", "vetch",
        ]) {
            Crop::Legume
        } else if has(&["potato", "beet", "root", "tuber", "cassava"]) {
            Crop::Root
        } else if has(&[
            "vegetable",
            "tomato",
            "onion",
            "cabbage",
            "carrot",
            "asparagus",
            "pumpkin",
            "strawberr",
            "lettuce",
            "garlic",
        ]) {
            Crop::Vegetable
        } else {
            Crop::Other
        }
    }

    /// Grass-like crops become meadow ground, the rest farmland.
    pub fn is_grass(self) -> bool {
        matches!(self, Crop::Grassland | Crop::Fallow)
    }

    /// sRGB colour from above in early summer (cereals ripening, maize and roots
    /// green, rape after flowering).
    pub fn colour(self) -> [u8; 3] {
        match self {
            Crop::Grassland => [112, 146, 70],
            Crop::Fallow => [138, 146, 88],
            Crop::Cereal => [192, 174, 104],
            Crop::Maize => [74, 114, 50],
            Crop::Oilseed => [124, 132, 66],
            Crop::Legume => [98, 132, 60],
            Crop::Root => [86, 124, 56],
            Crop::Vegetable => [126, 132, 84],
            Crop::Vineyard => [116, 122, 74],
            Crop::Orchard => [96, 128, 64],
            Crop::Other => [150, 140, 96],
            Crop::Unknown => [0, 0, 0],
        }
    }
}

/// One parcel in local metres.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Field {
    pub id: i64,
    pub polygon: Polygon<f64>,
    pub crop: Crop,
    /// Median sRGB colour measured from an orthophoto (ADR 0032); set after
    /// loading, never cached.
    #[serde(skip)]
    pub colour: Option<[u8; 3]>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hcat_names() {
        assert_eq!(Crop::from_hcat("grain_maize_corn_popcorn"), Crop::Maize);
        assert_eq!(Crop::from_hcat("pasture_meadow_grassland_grass"), Crop::Grassland);
        assert_eq!(Crop::from_hcat("winter_rapeseed_rape"), Crop::Oilseed);
        assert_eq!(Crop::from_hcat("winter_common_soft_wheat"), Crop::Cereal);
        assert_eq!(
            Crop::from_hcat("legumes_dried_pulses_protein_crops"),
            Crop::Legume
        );
        assert_eq!(Crop::from_hcat("sugar_beet"), Crop::Root);
        assert_eq!(
            Crop::from_hcat("vineyards_wine_vine_rebland_grapes"),
            Crop::Vineyard
        );
        assert_eq!(Crop::from_hcat("fallow_land_not_crop"), Crop::Fallow);
        assert_eq!(Crop::from_hcat("something_else"), Crop::Other);
    }

    #[test]
    fn ama_names() {
        assert_eq!(Crop::from_ama("WECHSELWIESE"), Crop::Grassland);
        assert_eq!(Crop::from_ama("GRÜNBRACHE"), Crop::Fallow);
        assert_eq!(Crop::from_ama("WINTERWEICHWEIZEN"), Crop::Cereal);
        assert_eq!(Crop::from_ama("KÖRNERMAIS"), Crop::Maize);
        assert_eq!(Crop::from_ama("ÖLKÜRBIS"), Crop::Oilseed);
        assert_eq!(Crop::from_ama("SPEISEKÜRBIS"), Crop::Vegetable);
        assert_eq!(Crop::from_ama("WEINGARTEN"), Crop::Vineyard);
        assert_eq!(Crop::from_ama("ZUCKERRÜBEN"), Crop::Root);
        assert_eq!(Crop::from_ama("SOJABOHNEN"), Crop::Legume);
    }
}
