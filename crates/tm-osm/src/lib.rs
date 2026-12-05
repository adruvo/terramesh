//! OpenStreetMap input for Terramesh.
//!
//! - [`read::extract_bbox`] reads a `.osm.pbf` file and keeps only what touches
//!   an area, in a few parallel passes over the file (see that module).
//! - [`multipolygon`] assembles relation rings into polygons.
//! - [`geofabrik`] picks and downloads the smallest regional extract covering an area.
//! - [`overpass`] is an optional client for a user-configured Overpass server.

pub mod geofabrik;
pub mod model;
pub mod multipolygon;
pub mod overpass;
pub mod read;
pub mod tags;

pub use model::{Member, MemberKind, Node, OsmData, Relation, Way};
pub use tags::Tags;

#[derive(Debug, thiserror::Error)]
pub enum OsmError {
    #[error("pbf error: {0}")]
    Pbf(#[from] osmpbf::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("download error: {0}")]
    Download(String),
    #[error("no Geofabrik extract covers {0}")]
    NoExtract(String),
    #[error("bad data: {0}")]
    BadData(String),
}

pub type Result<T> = std::result::Result<T, OsmError>;
