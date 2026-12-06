//! On-disk cache for downloaded and derived data.
//!
//! - raw downloads with resume, time-to-live and cached 404s ([`Cache::fetch`]);
//! - derived data keyed by a hash of its inputs, stored compressed
//!   ([`Cache::put_derived`], [`Cache::get_derived`]).

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Environment variable that overrides the cache location.
pub const CACHE_ENV: &str = "TERRAMESH_CACHE_DIR";

#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    #[error("no cache directory available on this system; set {CACHE_ENV}")]
    NoCacheDir,
    #[error("cache io error at {path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("download of {url} failed: {message}")]
    Download { url: String, message: String },
    #[error("not found (cached 404): {0}")]
    NotFound(String),
    #[error("cache encoding error: {0}")]
    Encoding(String),
}

fn io_err(path: &Path) -> impl FnOnce(io::Error) -> CacheError + '_ {
    move |source| CacheError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// A short stable hash of the given parts, for cache keys.
pub fn key(parts: &[&[u8]]) -> String {
    let mut h = blake3::Hasher::new();
    for p in parts {
        h.update(&(p.len() as u64).to_le_bytes());
        h.update(p);
    }
    h.finalize().to_hex()[..24].to_string()
}

/// User agent for every request; deliberately generic.
/// Whether `https://<host>/` answers at all within 10 s (any HTTP status counts:
/// the service is up). For `terramesh sources --check`.
pub fn reachable(host: &str) -> std::result::Result<u16, String> {
    let r = ureq::head(&format!("https://{host}/"))
        .header("User-Agent", user_agent())
        .config()
        .timeout_global(Some(std::time::Duration::from_secs(10)))
        .http_status_as_error(false)
        .build()
        .call();
    match r {
        Ok(resp) => Ok(resp.status().as_u16()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn user_agent() -> String {
    format!(
        "terramesh/{} (+https://github.com/adruvo/terramesh)",
        env!("CARGO_PKG_VERSION")
    )
}

fn fresh(path: &Path, ttl: Duration) -> bool {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age <= ttl)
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

    /// Path of a cached download (whether or not it exists yet).
    pub fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    /// Download `url` to `rel` inside the cache unless a copy younger than `ttl`
    /// exists. Partial downloads resume. A 404 is remembered for `ttl`.
    pub fn fetch(&self, url: &str, rel: &str, ttl: Duration) -> Result<PathBuf, CacheError> {
        let dest = self.root.join(rel);
        if fresh(&dest, ttl) {
            return Ok(dest);
        }
        let neg = dest.with_extension("404");
        if fresh(&neg, ttl) {
            return Err(CacheError::NotFound(url.to_string()));
        }
        if let Some(dir) = dest.parent() {
            fs::create_dir_all(dir).map_err(io_err(dir))?;
        }
        let part = dest.with_extension("part");
        let have = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        tracing::info!(url, resume_from = have, "downloading");
        let mut req = ureq::get(url).header("User-Agent", user_agent());
        if have > 0 {
            req = req.header("Range", format!("bytes={have}-"));
        }
        let resp = match req.call() {
            Ok(r) => r,
            Err(ureq::Error::StatusCode(404)) => {
                fs::write(&neg, b"404").map_err(io_err(&neg))?;
                return Err(CacheError::NotFound(url.to_string()));
            }
            Err(ureq::Error::StatusCode(416)) if have > 0 => {
                // Already complete.
                fs::rename(&part, &dest).map_err(io_err(&dest))?;
                return Ok(dest);
            }
            Err(e) => {
                return Err(CacheError::Download {
                    url: url.into(),
                    message: e.to_string(),
                });
            }
        };
        let append = have > 0 && resp.status().as_u16() == 206;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(append)
            .truncate(!append)
            .open(&part)
            .map_err(io_err(&part))?;
        let mut reader = resp.into_body().into_reader();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = reader.read(&mut buf).map_err(|e| CacheError::Download {
                url: url.into(),
                message: e.to_string(),
            })?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n]).map_err(io_err(&part))?;
        }
        file.flush().map_err(io_err(&part))?;
        drop(file);
        fs::rename(&part, &dest).map_err(io_err(&dest))?;
        Ok(dest)
    }

    /// Download bytes `start..start + len` of `url` to `rel` (a byte range of a
    /// cloud-optimised file) unless a copy younger than `ttl` exists. A 404 is remembered.
    pub fn fetch_range(
        &self,
        url: &str,
        start: u64,
        len: u64,
        rel: &str,
        ttl: Duration,
    ) -> Result<Vec<u8>, CacheError> {
        self.fetch_range_with(url, start, len, rel, ttl, &[])
    }

    /// [`Cache::fetch_range`] with extra request headers (e.g. a signature).
    /// Errors name the URL without its query, which may hold credentials.
    pub fn fetch_range_with(
        &self,
        url: &str,
        start: u64,
        len: u64,
        rel: &str,
        ttl: Duration,
        headers: &[(String, String)],
    ) -> Result<Vec<u8>, CacheError> {
        let shown = url.split('?').next().unwrap_or(url);
        let dest = self.root.join(rel);
        if fresh(&dest, ttl) {
            return fs::read(&dest).map_err(io_err(&dest));
        }
        let neg = dest.with_extension("404");
        if fresh(&neg, ttl) {
            return Err(CacheError::NotFound(shown.to_string()));
        }
        if let Some(dir) = dest.parent() {
            fs::create_dir_all(dir).map_err(io_err(dir))?;
        }
        let mut req = ureq::get(url)
            .header("User-Agent", user_agent())
            .header("Range", format!("bytes={start}-{}", start + len.max(1) - 1));
        for (k, v) in headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let resp = match req.call() {
            Ok(r) => r,
            Err(ureq::Error::StatusCode(404)) => {
                fs::write(&neg, b"404").map_err(io_err(&neg))?;
                return Err(CacheError::NotFound(shown.to_string()));
            }
            Err(e) => {
                return Err(CacheError::Download {
                    url: shown.into(),
                    message: e.to_string(),
                });
            }
        };
        let whole = resp.status().as_u16() == 200;
        let mut body = Vec::with_capacity(len as usize);
        resp.into_body()
            .into_reader()
            .read_to_end(&mut body)
            .map_err(|e| CacheError::Download {
                url: shown.into(),
                message: e.to_string(),
            })?;
        if whole {
            // Server ignored the range: cut the part out.
            body = body
                .get(start as usize..(start + len) as usize)
                .unwrap_or(&[])
                .to_vec();
        }
        let part = dest.with_extension("part");
        fs::write(&part, &body).map_err(io_err(&part))?;
        fs::rename(&part, &dest).map_err(io_err(&dest))?;
        Ok(body)
    }

    /// Store a derived value under `kind/key` (postcard + lz4).
    pub fn put_derived<T: Serialize>(&self, kind: &str, key: &str, value: &T) -> Result<(), CacheError> {
        let dir = self.dir(&format!("derived/{kind}"))?;
        let bytes = postcard::to_stdvec(value).map_err(|e| CacheError::Encoding(e.to_string()))?;
        let packed = lz4_flex::compress_prepend_size(&bytes);
        let tmp = dir.join(format!("{key}.tmp"));
        fs::write(&tmp, packed).map_err(io_err(&tmp))?;
        let dest = dir.join(format!("{key}.bin"));
        fs::rename(&tmp, &dest).map_err(io_err(&dest))
    }

    /// Load a derived value; `None` when absent or unreadable (e.g. old format).
    pub fn get_derived<T: DeserializeOwned>(&self, kind: &str, key: &str) -> Option<T> {
        let path = self.root.join("derived").join(kind).join(format!("{key}.bin"));
        let packed = fs::read(path).ok()?;
        let bytes = lz4_flex::decompress_size_prepended(&packed).ok()?;
        postcard::from_bytes(&bytes).ok()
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

    #[test]
    fn derived_roundtrip_and_keys() {
        let root = std::env::temp_dir().join(format!("tm-cache-derived-{}", std::process::id()));
        let c = Cache::locate(Some(&root)).unwrap();
        let k = key(&[b"a", b"bc"]);
        assert_ne!(k, key(&[b"ab", b"c"]));
        c.put_derived("test", &k, &vec![1u32, 2, 3]).unwrap();
        assert_eq!(c.get_derived::<Vec<u32>>("test", &k), Some(vec![1, 2, 3]));
        assert_eq!(c.get_derived::<Vec<u32>>("test", "missing"), None);
        c.clear().unwrap();
    }
}
