use serde::{Deserialize, Serialize};

use crate::geo::Local;

/// Index of a chunk in the grid. Chunk (0, 0) has its south-west corner at the
/// projection origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ChunkId {
    pub x: i32,
    pub y: i32,
}

/// A square grid in local metres. Chunks are processed independently and in
/// parallel; each one is exported with its own origin.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ChunkGrid {
    pub size: f64,
}

impl Default for ChunkGrid {
    fn default() -> Self {
        Self { size: 256.0 }
    }
}

impl ChunkGrid {
    pub fn new(size: f64) -> Self {
        assert!(size > 0.0 && size.is_finite(), "chunk size must be positive");
        Self { size }
    }

    pub fn chunk_of(&self, p: Local) -> ChunkId {
        ChunkId {
            x: (p.x / self.size).floor() as i32,
            y: (p.y / self.size).floor() as i32,
        }
    }

    /// South-west corner of a chunk, which is also its export origin.
    pub fn origin(&self, id: ChunkId) -> Local {
        Local::new(id.x as f64 * self.size, id.y as f64 * self.size)
    }

    /// All chunks touching the rectangle `[min, max]`, sorted for deterministic order.
    pub fn covering(&self, min: Local, max: Local) -> Vec<ChunkId> {
        let a = self.chunk_of(min);
        // A max exactly on a border belongs to the lower chunk.
        let b = self.chunk_of(Local::new(max.x - 1e-9, max.y - 1e-9));
        let mut out = Vec::with_capacity(((b.x - a.x + 1) * (b.y - a.y + 1)).max(0) as usize);
        for y in a.y..=b.y {
            for x in a.x..=b.x {
                out.push(ChunkId { x, y });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_lookup_and_cover() {
        let g = ChunkGrid::default();
        assert_eq!(g.chunk_of(Local::new(-0.1, 0.0)), ChunkId { x: -1, y: 0 });
        assert_eq!(g.chunk_of(Local::new(255.9, 256.0)), ChunkId { x: 0, y: 1 });
        let c = g.covering(Local::new(-300.0, -10.0), Local::new(256.0, 10.0));
        assert_eq!(c.len(), 3 * 2);
        assert_eq!(c[0], ChunkId { x: -2, y: -1 });
        assert_eq!(g.origin(ChunkId { x: -2, y: 1 }), Local::new(-512.0, 256.0));
    }
}
