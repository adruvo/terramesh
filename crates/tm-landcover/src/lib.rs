//! Land cover from open rasters (ADR 0015): individual trees detected in the
//! Meta / WRI Canopy Height Map v2 (about 1 m, CC BY 4.0), so trees stand
//! where they really grow, with their measured height; and ESA WorldCover
//! 10 m (CC BY 4.0) as the ground under areas OSM does not map.

pub mod canopy;
pub mod cog;
pub mod leaftype;
pub mod ortho;
pub mod registry;
pub mod s3;
pub mod worldcover;

#[derive(Debug, thiserror::Error)]
pub enum LandcoverError {
    #[error("{0}")]
    Cache(#[from] tm_cache::CacheError),
    #[error("unsupported raster: {0}")]
    Format(String),
}

pub type Result<T> = std::result::Result<T, LandcoverError>;
