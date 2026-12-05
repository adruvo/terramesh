//! Parsing OSM tag values.

/// A length in metres from values like `12`, `12 m`, `3,5`, `40'` or `10 ft`.
pub fn length(v: &str) -> Option<f64> {
    let s = v.trim().to_ascii_lowercase().replace(',', ".");
    let (num, factor) = if let Some(n) = s.strip_suffix("ft") {
        (n.trim().to_string(), 0.3048)
    } else if let Some(n) = s.strip_suffix('\'') {
        (n.trim().to_string(), 0.3048)
    } else if let Some(n) = s.strip_suffix("km") {
        (n.trim().to_string(), 1000.0)
    } else if let Some(n) = s.strip_suffix('m') {
        (n.trim().to_string(), 1.0)
    } else {
        (s, 1.0)
    };
    let x: f64 = num.parse().ok()?;
    (x.is_finite() && (0.0..2000.0).contains(&x)).then_some(x * factor)
}

/// A plain non-negative number (levels, lanes).
pub fn number(v: &str) -> Option<f64> {
    let x: f64 = v.trim().replace(',', ".").parse().ok()?;
    (x.is_finite() && (0.0..1000.0).contains(&x)).then_some(x)
}

/// A signed integer (`layer`).
pub fn int(v: &str) -> Option<i32> {
    v.trim().parse().ok()
}

/// A direction in degrees, from a number or a compass point (`N`, `NNE`...).
pub fn direction(v: &str) -> Option<f64> {
    if let Ok(x) = v.trim().parse::<f64>() {
        return x.is_finite().then_some(x.rem_euclid(360.0));
    }
    const POINTS: [&str; 16] = [
        "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW", "NW", "NNW",
    ];
    let u = v.trim().to_ascii_uppercase();
    POINTS.iter().position(|p| *p == u).map(|i| i as f64 * 22.5)
}

/// `yes`, `true`, `1` and any value other than `no`/`false`/`0` count as true.
pub fn truthy(v: Option<&str>) -> bool {
    matches!(v, Some(s) if !matches!(s, "no" | "false" | "0"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_values() {
        assert_eq!(length("12"), Some(12.0));
        assert_eq!(length("3,5 m"), Some(3.5));
        assert!((length("10 ft").unwrap() - 3.048).abs() < 1e-9);
        assert_eq!(length("tall"), None);
        assert_eq!(length("-3"), None);
        assert_eq!(number("4"), Some(4.0));
        assert_eq!(int("-1"), Some(-1));
        assert_eq!(direction("SW"), Some(225.0));
        assert_eq!(direction("-90"), Some(270.0));
        assert!(truthy(Some("viaduct")));
        assert!(!truthy(Some("no")));
        assert!(!truthy(None));
    }
}
