use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use tm_core::{Bbox, LatLon};

use crate::tags::Tags;

/// A tagged node (tree, lamp, crossing...).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: i64,
    pub pos: LatLon,
    pub tags: Tags,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Way {
    pub id: i64,
    pub refs: Vec<i64>,
    pub tags: Tags,
}

impl Way {
    pub fn is_closed(&self) -> bool {
        self.refs.len() >= 4 && self.refs.first() == self.refs.last()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MemberKind {
    Node,
    Way,
    Relation,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub id: i64,
    pub kind: MemberKind,
    pub role: Box<str>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Relation {
    pub id: i64,
    pub members: Vec<Member>,
    pub tags: Tags,
}

/// Everything read for one area. Elements are sorted by id, so iteration
/// order and therefore output are deterministic.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OsmData {
    /// Area that was requested, including its buffer.
    pub bbox: Option<Bbox>,
    /// Coordinates of every node referenced by a kept way.
    pub coords: FxHashMap<i64, LatLon>,
    /// Tagged nodes inside the area.
    pub nodes: Vec<Node>,
    pub ways: Vec<Way>,
    pub relations: Vec<Relation>,
}

impl OsmData {
    pub fn sort(&mut self) {
        self.nodes.sort_by_key(|n| n.id);
        self.ways.sort_by_key(|w| w.id);
        self.relations.sort_by_key(|r| r.id);
    }

    /// Coordinates of a way, skipping nodes we have no position for.
    pub fn way_coords(&self, w: &Way) -> Vec<LatLon> {
        w.refs
            .iter()
            .filter_map(|id| self.coords.get(id).copied())
            .collect()
    }

    /// Lookup table from way id to index.
    pub fn way_index(&self) -> FxHashMap<i64, usize> {
        self.ways.iter().enumerate().map(|(i, w)| (w.id, i)).collect()
    }

    pub fn summary(&self) -> String {
        format!(
            "{} coords, {} tagged nodes, {} ways, {} relations",
            self.coords.len(),
            self.nodes.len(),
            self.ways.len(),
            self.relations.len()
        )
    }
}
