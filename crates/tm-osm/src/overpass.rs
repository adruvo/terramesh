//! Optional Overpass API client.
//!
//! Only used when the user gives a server URL: the public servers ban bulk
//! clients (Arnis was banned twice), so local `.osm.pbf` extracts stay the default.

use rustc_hash::FxHashSet;
use serde_json::Value;
use tm_core::{Bbox, LatLon};

use crate::model::{Member, MemberKind, Node, OsmData, Relation, Way};
use crate::tags::Tags;
use crate::{OsmError, Result};

/// Overpass QL for everything in the box plus the nodes and member ways it uses.
pub fn query(bbox: &Bbox) -> String {
    format!(
        "[out:json][timeout:180];(nwr({s},{w},{n},{e}););(._;>;);out body;",
        s = bbox.min_lat,
        w = bbox.min_lon,
        n = bbox.max_lat,
        e = bbox.max_lon
    )
}

/// Run the query against `server` (e.g. `https://overpass.example.org/api/interpreter`).
pub fn fetch(server: &str, bbox: &Bbox) -> Result<OsmData> {
    let resp = ureq::post(server)
        .header("User-Agent", tm_cache::user_agent())
        .send_form([("data", query(bbox).as_str())])
        .map_err(|e| OsmError::Download(e.to_string()))?;
    let body = resp
        .into_body()
        .with_config()
        .limit(2 << 30)
        .read_to_string()
        .map_err(|e| OsmError::Download(e.to_string()))?;
    parse(&body, bbox)
}

/// Turn an Overpass JSON answer into [`OsmData`].
pub fn parse(json: &str, bbox: &Bbox) -> Result<OsmData> {
    let v: Value = serde_json::from_str(json).map_err(|e| OsmError::BadData(e.to_string()))?;
    let elements = v["elements"]
        .as_array()
        .ok_or_else(|| OsmError::BadData("no elements".into()))?;
    let tags_of = |e: &Value| {
        e["tags"]
            .as_object()
            .map(|m| Tags::from_pairs(m.iter().filter_map(|(k, v)| Some((k.as_str(), v.as_str()?)))))
            .unwrap_or_default()
    };
    let mut d = OsmData {
        bbox: Some(*bbox),
        ..Default::default()
    };
    let mut member_ways = FxHashSet::default();
    let mut all_ways = Vec::new();
    for e in elements {
        let id = e["id"].as_i64().unwrap_or(0);
        match e["type"].as_str() {
            Some("node") => {
                let (Some(lat), Some(lon)) = (e["lat"].as_f64(), e["lon"].as_f64()) else {
                    continue;
                };
                let p = LatLon::new(lat, lon);
                d.coords.insert(id, p);
                let tags = tags_of(e);
                if tags.is_feature() && bbox.contains(p) {
                    d.nodes.push(Node { id, pos: p, tags });
                }
            }
            Some("way") => {
                let refs = e["nodes"]
                    .as_array()
                    .map(|a| a.iter().filter_map(Value::as_i64).collect());
                all_ways.push(Way {
                    id,
                    refs: refs.unwrap_or_default(),
                    tags: tags_of(e),
                });
            }
            Some("relation") => {
                let tags = tags_of(e);
                if !matches!(tags.get("type"), Some("multipolygon") | Some("building")) {
                    continue;
                }
                let members: Vec<Member> = e["members"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|m| {
                                let kind = match m["type"].as_str()? {
                                    "node" => MemberKind::Node,
                                    "way" => MemberKind::Way,
                                    _ => MemberKind::Relation,
                                };
                                Some(Member {
                                    id: m["ref"].as_i64()?,
                                    kind,
                                    role: m["role"].as_str().unwrap_or("").into(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                member_ways.extend(members.iter().filter(|m| m.kind == MemberKind::Way).map(|m| m.id));
                d.relations.push(Relation { id, members, tags });
            }
            _ => {}
        }
    }
    d.ways = all_ways
        .into_iter()
        .filter(|w| w.tags.is_feature() || member_ways.contains(&w.id))
        .collect();
    d.sort();
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_overpass_json() {
        let json = r#"{"elements":[
          {"type":"node","id":1,"lat":48.1,"lon":17.1,"tags":{"natural":"tree","name":"x"}},
          {"type":"node","id":2,"lat":48.1,"lon":17.2},
          {"type":"node","id":3,"lat":48.2,"lon":17.2},
          {"type":"way","id":10,"nodes":[1,2,3],"tags":{"highway":"residential"}},
          {"type":"way","id":11,"nodes":[1,2,3,1]},
          {"type":"way","id":12,"nodes":[1,3]},
          {"type":"relation","id":20,"members":[{"type":"way","ref":11,"role":"outer"}],"tags":{"type":"multipolygon","landuse":"forest"}}
        ]}"#;
        let bbox: Bbox = "17.0,48.0,17.3,48.3".parse().unwrap();
        let d = parse(json, &bbox).unwrap();
        assert_eq!(d.coords.len(), 3);
        assert_eq!(d.nodes.len(), 1);
        assert!(!d.nodes[0].tags.has("name"));
        assert_eq!(d.ways.iter().map(|w| w.id).collect::<Vec<_>>(), vec![10, 11]);
        assert_eq!(d.relations.len(), 1);
        assert!(query(&bbox).contains("nwr(48,17,48.3,17.3)"));
    }
}
