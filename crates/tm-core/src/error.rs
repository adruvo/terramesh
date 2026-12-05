use thiserror::Error;

/// Errors raised by the core types.
#[derive(Debug, Error, PartialEq)]
pub enum Error {
    #[error("invalid bbox: {0}")]
    InvalidBbox(String),
    #[error("invalid setting: {0}")]
    InvalidSetting(String),
}

pub type Result<T> = std::result::Result<T, Error>;
