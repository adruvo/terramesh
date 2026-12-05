//! Mesh generation for Terramesh.
//!
//! - [`mesh::Mesh`]: the engine-independent triangle mesh handed to the exporter.
//! - [`rtin`]: terrain meshing per chunk (right-triangulated irregular network).
//! - [`ground`]: ground classes rasterised from map areas, used for colours.

pub mod building;
pub mod ground;
pub mod mesh;
pub mod road;
pub mod roof;
pub mod rtin;
pub mod terrain;
pub mod vegetation;
pub mod water;

pub use mesh::Mesh;
