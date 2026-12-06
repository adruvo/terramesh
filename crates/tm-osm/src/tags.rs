use serde::{Deserialize, Serialize};

/// Keys (or key prefixes ending in `:`) that any later stage may read. Everything
/// else is dropped while reading, which keeps memory low.
const KEYS: &[&str] = &[
    "area",
    "barrier",
    "bridge",
    "building",
    "building:",
    "colour",
    "covered",
    "crop",
    "cutting",
    "embankment",
    "est_width",
    "footway",
    "height",
    "highway",
    "intermittent",
    "junction",
    "lanes",
    "lanes:",
    "landuse",
    "layer",
    "leaf_cycle",
    "leaf_type",
    "leisure",
    "level",
    "location",
    "man_made",
    "material",
    "min_height",
    "natural",
    "oneway",
    "parking",
    "railway",
    "roof:",
    "service",
    "sidewalk",
    "sidewalk:",
    "sport",
    "surface",
    "tracks",
    "tunnel",
    "type",
    "water",
    "waterway",
    "wetland",
    "width",
    "wood",
    "amenity",
    "shop",
    "tourism",
    "historic",
    "power",
    "place",
    "species",
    "start_date",
    "genus",
    "crossing",
    "crossing:markings",
    "direction",
    "denotation",
    "usage",
    "gauge",
    "turn:",
    "overtaking",
    "lane_markings",
    "kerb",
    "kerb:",
    "shelter",
    "bus",
    "public_transport",
];

/// True when a tag key is needed by Terramesh.
pub fn is_relevant_key(k: &str) -> bool {
    KEYS.iter().any(|p| {
        if p.ends_with(':') {
            k.starts_with(p)
        } else {
            k == *p
        }
    })
}

/// A small sorted tag list. Lookups are linear, which is faster than a map for
/// the handful of tags a feature usually has.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tags(Vec<(Box<str>, Box<str>)>);

impl Tags {
    /// Build from raw pairs, keeping only relevant keys, sorted by key.
    pub fn from_pairs<'a>(it: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let mut v: Vec<(Box<str>, Box<str>)> = it
            .into_iter()
            .filter(|(k, _)| is_relevant_key(k))
            .map(|(k, v)| (k.into(), v.into()))
            .collect();
        v.sort();
        Tags(v)
    }

    /// Build keeping every pair (tests, Overpass input).
    pub fn all<'a>(it: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let mut v: Vec<(Box<str>, Box<str>)> = it.into_iter().map(|(k, v)| (k.into(), v.into())).collect();
        v.sort();
        Tags(v)
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.iter().find(|(k, _)| &**k == key).map(|(_, v)| &**v)
    }

    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    pub fn is(&self, key: &str, value: &str) -> bool {
        self.get(key) == Some(value)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(k, v)| (&**k, &**v))
    }

    /// True when the tags describe something we render.
    pub fn is_feature(&self) -> bool {
        self.iter()
            .any(|(k, _)| k != "type" && k != "area" && k != "layer")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_and_looks_up() {
        let t = Tags::from_pairs([("name", "x"), ("building", "yes"), ("roof:shape", "gabled")]);
        assert_eq!(t.get("building"), Some("yes"));
        assert_eq!(t.get("roof:shape"), Some("gabled"));
        assert!(!t.has("name"));
        assert!(t.is_feature());
        assert!(!Tags::from_pairs([("type", "multipolygon")]).is_feature());
    }
}
