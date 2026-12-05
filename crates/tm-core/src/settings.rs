use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Target engine profile; decides formats, collision naming and extensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    #[default]
    Godot,
    Unity,
    Unreal,
    Blender,
}

impl std::str::FromStr for Profile {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        match s.to_ascii_lowercase().as_str() {
            "godot" => Ok(Self::Godot),
            "unity" => Ok(Self::Unity),
            "unreal" => Ok(Self::Unreal),
            "blender" => Ok(Self::Blender),
            other => Err(Error::InvalidSetting(format!("unknown profile {other}"))),
        }
    }
}

/// Quality preset: trades generation time for detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Fast,
    #[default]
    Normal,
    High,
}

impl std::str::FromStr for Quality {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        match s.to_ascii_lowercase().as_str() {
            "fast" => Ok(Self::Fast),
            "normal" => Ok(Self::Normal),
            "high" => Ok(Self::High),
            other => Err(Error::InvalidSetting(format!("unknown quality {other}"))),
        }
    }
}

/// Everything that changes the generated output. Part of cache keys, so it
/// must stay serialisable and deterministic.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub profile: Profile,
    pub quality: Quality,
    /// Chunk edge length in metres.
    pub chunk_size: f64,
    /// Extra data loaded around the area so features at the edge are complete.
    pub buffer_m: f64,
    /// Terrain grid spacing in metres.
    pub terrain_spacing_m: f64,
    /// Seed for every random choice (vegetation, texture variants).
    pub seed: u64,
    pub buildings: bool,
    pub roads: bool,
    pub water: bool,
    pub vegetation: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            profile: Profile::default(),
            quality: Quality::default(),
            chunk_size: 256.0,
            buffer_m: 200.0,
            terrain_spacing_m: 2.0,
            seed: 0,
            buildings: true,
            roads: true,
            water: true,
            vegetation: true,
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<()> {
        if !(16.0..=4096.0).contains(&self.chunk_size) {
            return Err(Error::InvalidSetting("chunk_size must be 16..4096 m".into()));
        }
        if !(0.25..=64.0).contains(&self.terrain_spacing_m) {
            return Err(Error::InvalidSetting(
                "terrain_spacing_m must be 0.25..64 m".into(),
            ));
        }
        if !(0.0..=5000.0).contains(&self.buffer_m) {
            return Err(Error::InvalidSetting("buffer_m must be 0..5000 m".into()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        Settings::default().validate().unwrap();
        let bad = Settings {
            chunk_size: 1.0,
            ..Settings::default()
        };
        assert!(bad.validate().is_err());
        assert_eq!("Unreal".parse::<Profile>().unwrap(), Profile::Unreal);
    }
}
