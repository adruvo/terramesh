//! On-disk cache for downloaded and derived data.
//!
//! M0 provides the cache location, size reporting and clearing. Downloads,
//! TTL and derived-data keys follow in M1 (see `docs/plan.md`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Environment variable that overrides the cache location.
pub const CACHE_ENV: &str = "TERRAMESH_CACHE_DIR";

#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    #[error("no cache directory available on this system; set {CACHE_ENV}")]
    NoCacheDir,
    #[error("cache io error at {path}: {source}")]
    Io { path: PathBuf, source: io::Error },
}

/// Root of the cache tree.
#[derive(Debug, Clone)]
pub struct Cache {
    root: PathBuf,
}

/// Size summary of a cache directory.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub files: u64,
    pub bytes: u64,
}

impl Cache {
    /// Cache at an explicit path, or `TERRAMESH_CACHE_DIR`, or the OS cache dir.
    pub fn locate(explicit: Option<&Path>) -> Result<Self, CacheError> {
        let root = match explicit {
            Some(p) => p.to_path_buf(),
            None => match std::env::var_os(CACHE_ENV) {
                Some(v) if !v.is_empty() => PathBuf::from(v),
                _ => dirs::cache_dir().ok_or(CacheError::NoCacheDir)?.join("terramesh"),
            },
        };
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Directory for one kind of data (`osm`, `dem`, `landcover`, `derived`), created on demand.
    pub fn dir(&self, kind: &str) -> Result<PathBuf, CacheError> {
        let d = self.root.join(kind);
        fs::create_dir_all(&d).map_err(|source| CacheError::Io {
            path: d.clone(),
            source,
        })?;
        Ok(d)
    }

    pub fn usage(&self) -> Result<Usage, CacheError> {
        let mut u = Usage::default();
        if self.root.exists() {
            walk(&self.root, &mut u)?;
        }
        Ok(u)
    }

    /// Delete everything in the cache.
    pub fn clear(&self) -> Result<(), CacheError> {
        if self.root.exists() {
            fs::remove_dir_all(&self.root).map_err(|source| CacheError::Io {
                path: self.root.clone(),
                source,
            })?;
        }
        Ok(())
    }
}

fn walk(dir: &Path, u: &mut Usage) -> Result<(), CacheError> {
    let rd = fs::read_dir(dir).map_err(|source| CacheError::Io {
        path: dir.into(),
        source,
    })?;
    for entry in rd {
        let entry = entry.map_err(|source| CacheError::Io {
            path: dir.into(),
            source,
        })?;
        let meta = entry.metadata().map_err(|source| CacheError::Io {
            path: entry.path(),
            source,
        })?;
        if meta.is_dir() {
            walk(&entry.path(), u)?;
        } else {
            u.files += 1;
            u.bytes += meta.len();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_and_clear() {
        let root = std::env::temp_dir().join(format!("tm-cache-test-{}", std::process::id()));
        let c = Cache::locate(Some(&root)).unwrap();
        let d = c.dir("osm").unwrap();
        fs::write(d.join("a.bin"), [0u8; 10]).unwrap();
        assert_eq!(c.usage().unwrap(), Usage { files: 1, bytes: 10 });
        c.clear().unwrap();
        assert_eq!(c.usage().unwrap(), Usage::default());
    }
}
