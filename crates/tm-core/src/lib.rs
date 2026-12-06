//! Shared types for Terramesh: geographic coordinates and boxes, the local
//! projection, the chunk grid, generation settings and the credits registry.
//!
//! This crate has no heavy dependencies; every other Terramesh crate builds on it.

pub mod chunk;
pub mod credits;
pub mod error;
pub mod geo;
pub mod grid;
pub mod projection;
pub mod settings;
pub mod sources;

pub use chunk::{ChunkGrid, ChunkId};
pub use credits::{Credits, DataSource};
pub use error::{Error, Result};
pub use geo::{Bbox, LatLon, Local};
pub use grid::Heightfield;
pub use projection::Projection;
pub use settings::Settings;
