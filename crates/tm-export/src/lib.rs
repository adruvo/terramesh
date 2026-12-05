//! Export for Terramesh.
//!
//! [`glb::GlbBuilder`] writes binary glTF 2.0 directly with `serde_json`; the
//! `gltf-json` crate was dropped because it has had no release since 2024 and
//! the subset we write is small (ADR 0003).

pub mod glb;
pub mod heightmap;
pub mod textures;

pub use glb::{GlbBuilder, MaterialDesc};
