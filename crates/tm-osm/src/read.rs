//! Reading an area out of a `.osm.pbf` file.
//!
//! The file is read in up to five passes; only the first decodes every blob:
//!
//! 1. all blobs: node positions inside the area, tagged nodes, and an index of
//!    which blobs hold ways or relations and which node-id range each node blob covers;
//! 2. way blobs: ways with at least one node inside the area;
//! 3. relation blobs: multipolygon and building relations using such ways;
//! 4. way blobs, only if needed: relation member ways that lie outside the area;
//! 5. node blobs whose id range holds missing nodes: positions of nodes outside
//!    the area that kept ways reference, so geometry crossing the edge stays whole.
//!
//! Raw blobs are read sequentially and decoded in parallel batches with rayon.

use std::path::Path;

use osmpbf::{BlobDecode, BlobReader, ByteOffset, Element, PrimitiveBlock, RelMemberType};
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};
use tm_core::{Bbox, LatLon};

use crate::Result;
use crate::model::{Member, MemberKind, Node, OsmData, Relation, Way};
use crate::tags::Tags;

const BATCH: usize = 64;

/// What pass 1 learns from one blob.
type Scan = (BlobInfo, Vec<(i64, LatLon)>, Vec<Node>);

#[derive(Debug, Clone, Copy, Default)]
struct BlobInfo {
    offset: u64,
    min_node: i64,
    max_node: i64,
    has_nodes: bool,
    has_ways: bool,
    has_relations: bool,
}

/// Read everything relevant to `bbox` (which should already include the buffer).
pub fn extract_bbox(path: &Path, bbox: Bbox) -> Result<OsmData> {
    let _span = tracing::info_span!("extract_bbox", file = %path.display()).entered();

    // Pass 1: every blob.
    let mut infos: Vec<BlobInfo> = Vec::new();
    let mut coords: FxHashMap<i64, LatLon> = FxHashMap::default();
    let mut nodes: Vec<Node> = Vec::new();
    {
        let reader = BlobReader::seekable_from_path(path)?;
        let mut batch = Vec::with_capacity(BATCH);
        let mut flush = |batch: &mut Vec<osmpbf::Blob>| -> Result<()> {
            let results: Vec<Result<Option<Scan>>> = batch.par_iter().map(|b| scan_blob(b, &bbox)).collect();
            for r in results {
                if let Some((info, c, n)) = r? {
                    infos.push(info);
                    coords.extend(c);
                    nodes.extend(n);
                }
            }
            batch.clear();
            Ok(())
        };
        for blob in reader {
            batch.push(blob?);
            if batch.len() == BATCH {
                flush(&mut batch)?;
            }
        }
        flush(&mut batch)?;
    }
    let inside: FxHashSet<i64> = coords.keys().copied().collect();
    tracing::debug!(nodes_inside = inside.len(), blobs = infos.len(), "pass 1 done");

    // Pass 2: ways touching the area.
    let way_blobs: Vec<u64> = infos.iter().filter(|i| i.has_ways).map(|i| i.offset).collect();
    let (mut ways, touching) = map_blobs(path, &way_blobs, |block| {
        let mut kept = Vec::new();
        let mut touch = Vec::new();
        for el in block.elements() {
            if let Element::Way(w) = el
                && w.refs().any(|r| inside.contains(&r))
            {
                touch.push(w.id());
                let tags = Tags::from_pairs(w.tags());
                if tags.is_feature() {
                    kept.push(Way {
                        id: w.id(),
                        refs: w.refs().collect(),
                        tags,
                    });
                }
            }
        }
        (kept, touch)
    })?;
    let touching: FxHashSet<i64> = touching.into_iter().collect();

    // Pass 3: relations using those ways.
    let rel_blobs: Vec<u64> = infos
        .iter()
        .filter(|i| i.has_relations)
        .map(|i| i.offset)
        .collect();
    let (relations, _) = map_blobs(path, &rel_blobs, |block| {
        let mut kept = Vec::new();
        for el in block.elements() {
            if let Element::Relation(r) = el {
                let tags = Tags::from_pairs(r.tags());
                let kind = tags.get("type");
                if !matches!(kind, Some("multipolygon") | Some("building")) {
                    continue;
                }
                let touches = r
                    .members()
                    .any(|m| m.member_type == RelMemberType::Way && touching.contains(&m.member_id));
                if !touches {
                    continue;
                }
                let members = r
                    .members()
                    .map(|m| Member {
                        id: m.member_id,
                        kind: match m.member_type {
                            RelMemberType::Node => MemberKind::Node,
                            RelMemberType::Way => MemberKind::Way,
                            RelMemberType::Relation => MemberKind::Relation,
                        },
                        role: m.role().unwrap_or("").into(),
                    })
                    .collect();
                kept.push(Relation {
                    id: r.id(),
                    members,
                    tags,
                });
            }
        }
        (kept, Vec::<()>::new())
    })?;

    // Pass 4: member ways we do not have yet.
    let have: FxHashSet<i64> = ways.iter().map(|w| w.id).collect();
    let missing_ways: FxHashSet<i64> = relations
        .iter()
        .flat_map(|r| r.members.iter())
        .filter(|m| m.kind == MemberKind::Way && !have.contains(&m.id))
        .map(|m| m.id)
        .collect();
    if !missing_ways.is_empty() {
        let (extra, _) = map_blobs(path, &way_blobs, |block| {
            let mut kept = Vec::new();
            for el in block.elements() {
                if let Element::Way(w) = el
                    && missing_ways.contains(&w.id())
                {
                    kept.push(Way {
                        id: w.id(),
                        refs: w.refs().collect(),
                        tags: Tags::from_pairs(w.tags()),
                    });
                }
            }
            (kept, Vec::<()>::new())
        })?;
        ways.extend(extra);
    }

    // Pass 5: positions of referenced nodes outside the area.
    let mut needed: Vec<i64> = ways
        .iter()
        .flat_map(|w| w.refs.iter().copied())
        .filter(|id| !coords.contains_key(id))
        .collect();
    needed.sort_unstable();
    needed.dedup();
    if !needed.is_empty() {
        let node_blobs: Vec<u64> = infos
            .iter()
            .filter(|i| i.has_nodes && range_hits(&needed, i.min_node, i.max_node))
            .map(|i| i.offset)
            .collect();
        let (found, _) = map_blobs(path, &node_blobs, |block| {
            let mut out = Vec::new();
            for el in block.elements() {
                let (id, lat, lon) = match el {
                    Element::DenseNode(n) => (n.id(), n.lat(), n.lon()),
                    Element::Node(n) => (n.id(), n.lat(), n.lon()),
                    _ => continue,
                };
                if needed.binary_search(&id).is_ok() {
                    out.push((id, LatLon::new(lat, lon)));
                }
            }
            (out, Vec::<()>::new())
        })?;
        coords.extend(found);
    }

    let mut data = OsmData {
        bbox: Some(bbox),
        coords,
        nodes,
        ways,
        relations,
    };
    data.sort();
    tracing::info!(summary = %data.summary(), "osm extract done");
    Ok(data)
}

fn range_hits(sorted: &[i64], lo: i64, hi: i64) -> bool {
    let i = sorted.partition_point(|&x| x < lo);
    i < sorted.len() && sorted[i] <= hi
}

fn scan_blob(blob: &osmpbf::Blob, bbox: &Bbox) -> Result<Option<Scan>> {
    let block = match blob.decode()? {
        BlobDecode::OsmData(b) => b,
        _ => return Ok(None),
    };
    let mut info = BlobInfo {
        offset: blob.offset().map(|o| o.0).unwrap_or(0),
        min_node: i64::MAX,
        max_node: i64::MIN,
        ..Default::default()
    };
    let mut coords = Vec::new();
    let mut nodes = Vec::new();
    let mut take = |id: i64, lat: f64, lon: f64, tags: Tags| {
        let p = LatLon::new(lat, lon);
        if bbox.contains(p) {
            coords.push((id, p));
            if tags.is_feature() {
                nodes.push(Node { id, pos: p, tags });
            }
        }
    };
    for el in block.elements() {
        match el {
            Element::DenseNode(n) => {
                info.has_nodes = true;
                info.min_node = info.min_node.min(n.id());
                info.max_node = info.max_node.max(n.id());
                let tags = Tags::from_pairs(n.tags());
                take(n.id(), n.lat(), n.lon(), tags);
            }
            Element::Node(n) => {
                info.has_nodes = true;
                info.min_node = info.min_node.min(n.id());
                info.max_node = info.max_node.max(n.id());
                take(n.id(), n.lat(), n.lon(), Tags::from_pairs(n.tags()));
            }
            Element::Way(_) => info.has_ways = true,
            Element::Relation(_) => info.has_relations = true,
        }
    }
    Ok(Some((info, coords, nodes)))
}

/// Read the blobs at `offsets`, decode them in parallel and collect two lists.
fn map_blobs<A: Send, B: Send>(
    path: &Path,
    offsets: &[u64],
    f: impl Fn(&PrimitiveBlock) -> (Vec<A>, Vec<B>) + Sync,
) -> Result<(Vec<A>, Vec<B>)> {
    let mut out_a = Vec::new();
    let mut out_b = Vec::new();
    if offsets.is_empty() {
        return Ok((out_a, out_b));
    }
    let mut reader = BlobReader::seekable_from_path(path)?;
    for chunk in offsets.chunks(BATCH) {
        let blobs: Vec<osmpbf::Blob> = chunk
            .iter()
            .map(|o| reader.blob_from_offset(ByteOffset(*o)))
            .collect::<std::result::Result<_, _>>()?;
        let results: Vec<Result<(Vec<A>, Vec<B>)>> = blobs
            .par_iter()
            .map(|b| match b.decode()? {
                BlobDecode::OsmData(block) => Ok(f(&block)),
                _ => Ok((Vec::new(), Vec::new())),
            })
            .collect();
        for r in results {
            let (a, b) = r?;
            out_a.extend(a);
            out_b.extend(b);
        }
    }
    Ok((out_a, out_b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(name)
    }

    #[test]
    fn range_hit_check() {
        let v = [3, 10, 20];
        assert!(range_hits(&v, 0, 3));
        assert!(range_hits(&v, 11, 25));
        assert!(!range_hits(&v, 11, 19));
        assert!(!range_hits(&v, 21, 30));
    }

    #[test]
    fn reads_old_town_fixture() {
        let bbox: Bbox = "17.100,48.138,17.118,48.150".parse().unwrap();
        let d = extract_bbox(&fixture("old-town.osm.pbf"), bbox.buffered(200.0)).unwrap();
        let buildings = d.ways.iter().filter(|w| w.tags.has("building")).count();
        let roads = d.ways.iter().filter(|w| w.tags.has("highway")).count();
        assert!(buildings > 500, "buildings {buildings}");
        assert!(roads > 200, "roads {roads}");
        assert!(!d.relations.is_empty());
        // Every kept way has coordinates for all its nodes that exist in the file.
        let complete = d
            .ways
            .iter()
            .filter(|w| w.tags.has("highway"))
            .all(|w| d.way_coords(w).len() == w.refs.len());
        assert!(complete);
        // Deterministic.
        let d2 = extract_bbox(&fixture("old-town.osm.pbf"), bbox.buffered(200.0)).unwrap();
        assert_eq!(d.ways, d2.ways);
        assert_eq!(d.nodes, d2.nodes);
        assert_eq!(d.relations, d2.relations);
    }
}
