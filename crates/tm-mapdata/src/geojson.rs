//! GeoJSON dump of [`MapData`] for `terramesh inspect`.
//!
//! Coordinates are converted back to WGS84 so the file opens in QGIS or
//! geojson.io. Only derived attributes are written (class, height, kind),
//! never raw OSM tags.

use geo::{LineString, Polygon};
use serde_json::{Value, json};
use tm_core::{Local, Projection};

use crate::MapData;

fn pt(p: &Projection, x: f64, y: f64) -> Value {
    let ll = p.inverse(Local::new(x, y));
    json!([(ll.lon * 1e7).round() / 1e7, (ll.lat * 1e7).round() / 1e7])
}

fn line(p: &Projection, pts: &[Local]) -> Value {
    Value::Array(pts.iter().map(|l| pt(p, l.x, l.y)).collect())
}

fn ring(p: &Projection, ls: &LineString<f64>) -> Value {
    Value::Array(ls.0.iter().map(|c| pt(p, c.x, c.y)).collect())
}

fn polygon(p: &Projection, poly: &Polygon<f64>) -> Value {
    let mut rings = vec![ring(p, poly.exterior())];
    rings.extend(poly.interiors().iter().map(|r| ring(p, r)));
    json!({"type": "Polygon", "coordinates": rings})
}

fn feature(geometry: Value, properties: Value) -> Value {
    json!({"type": "Feature", "geometry": geometry, "properties": properties})
}

/// Build a FeatureCollection of everything in the map model.
pub fn to_geojson(m: &MapData) -> Value {
    let p = &m.projection;
    let mut f = Vec::new();
    for e in &m.roads.edges {
        f.push(feature(
            json!({"type": "LineString", "coordinates": line(p, &e.points)}),
            json!({"layer": "road", "class": e.class.as_str(), "width": e.width, "lanes": e.lanes,
                   "oneway": e.oneway, "bridge": e.bridge, "tunnel": e.tunnel, "markings": e.markings}),
        ));
    }
    for n in m.roads.nodes.iter().filter(|n| n.degree > 2) {
        f.push(feature(
            json!({"type": "Point", "coordinates": pt(p, n.pos.x, n.pos.y)}),
            json!({"layer": "junction", "degree": n.degree}),
        ));
    }
    for b in &m.buildings {
        for mass in &b.masses {
            f.push(feature(
                polygon(p, &mass.footprint),
                json!({"layer": "building", "kind": b.kind, "base": mass.base, "wall_top": mass.wall_top,
                       "height": mass.total_height(), "roof": format!("{:?}", mass.roof.shape), "height_source": mass.height_source, "levels": mass.levels, "roof_colour_source": mass.roof.colour_source, "lod2": mass.lod2.is_some()}),
            ));
        }
    }
    for a in &m.areas {
        f.push(feature(
            polygon(p, &a.polygon),
            json!({"layer": "area", "kind": format!("{:?}", a.kind)}),
        ));
    }
    for l in &m.lines {
        f.push(feature(
            json!({"type": "LineString", "coordinates": line(p, &l.points)}),
            json!({"layer": "line", "kind": format!("{:?}", l.kind), "size": l.size}),
        ));
    }
    for pnt in &m.points {
        f.push(feature(
            json!({"type": "Point", "coordinates": pt(p, pnt.pos.x, pnt.pos.y)}),
            json!({"layer": "point", "kind": format!("{:?}", pnt.kind)}),
        ));
    }
    json!({"type": "FeatureCollection", "features": f})
}
