//! Default values for missing tags, loaded from `assets/styles/default.toml`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

const DEFAULT: &str = include_str!("../../../assets/styles/default.toml");

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Style {
    pub building: BuildingStyle,
    pub roof: RoofStyle,
    pub road: BTreeMap<String, RoadStyle>,
    pub sidewalk: SidewalkStyle,
    pub waterway: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildingStyle {
    pub level_height: f64,
    pub ground_extra: f64,
    pub default_levels: u32,
    pub min_height: f64,
    #[serde(default)]
    pub levels: BTreeMap<String, u32>,
    #[serde(default)]
    pub heights: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoofStyle {
    pub pitched_types: Vec<String>,
    pub pitched_max_area: f64,
    /// Larger untagged buildings of a pitched type still get a hipped roof when
    /// the footprint is nearly rectangular, narrow and not too tall.
    pub pitched_max_short_side: f64,
    pub pitched_min_rectangularity: f64,
    /// Non-rectangular blocks up to this area (m²) also get pitched roofs.
    pub pitched_max_block_area: f64,
    pub pitched_max_levels: f64,
    pub pitched_shape: String,
    pub roof_level_height: f64,
    pub default_pitched_height: f64,
    pub default_angle: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoadStyle {
    pub lanes: u32,
    pub lane_width: f64,
    #[serde(default)]
    pub shoulder: f64,
    #[serde(default)]
    pub sidewalk: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SidewalkStyle {
    pub width: f64,
}

#[derive(Debug, thiserror::Error)]
#[error("invalid style: {0}")]
pub struct StyleError(String);

impl Default for Style {
    fn default() -> Self {
        Style::parse(DEFAULT).expect("built-in style is valid")
    }
}

impl Style {
    pub fn parse(text: &str) -> Result<Style, StyleError> {
        let s: Style = toml::from_str(text).map_err(|e| StyleError(e.to_string()))?;
        if !s.road.contains_key("other") {
            return Err(StyleError("road.other is required".into()));
        }
        Ok(s)
    }

    pub fn road(&self, class: &str) -> &RoadStyle {
        self.road.get(class).unwrap_or(&self.road["other"])
    }

    pub fn waterway_width(&self, kind: &str) -> f64 {
        self.waterway
            .get(kind)
            .or_else(|| self.waterway.get("other"))
            .copied()
            .unwrap_or(2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_style_loads() {
        let s = Style::default();
        assert_eq!(s.road("residential").lanes, 2);
        assert_eq!(s.road("nonsense").lane_width, 3.0);
        assert!(s.building.heights["church"] > 10.0);
        assert!(Style::parse("x = 1").is_err());
    }
}
