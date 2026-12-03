//! Source data: Natural Earth GeoJSON (public domain).

use anyhow::{Context, Result, bail};
use serde_json::Value;

/// Polygon rings in `[lon, lat]` degrees; the first ring is the outer one.
pub type Polygon = Vec<Vec<[f64; 2]>>;

#[derive(Clone, Debug)]
pub struct CountryShape {
    /// Natural Earth `ADM0_A3`.
    pub code: String,
    pub name: String,
    /// Natural Earth `SUBREGION`, e.g. "Western Europe".
    pub subcontinent: String,
    pub polygons: Vec<Polygon>,
}

#[derive(Clone, Debug)]
pub struct Place {
    pub name: String,
    pub lon: f64,
    pub lat: f64,
    pub population: f64,
}

/// Everything the builder reads.
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    pub countries: Vec<CountryShape>,
    /// Inland water removed from the land mask.
    pub lakes: Vec<Polygon>,
    /// Settlements used as preferred location seeds.
    pub places: Vec<Place>,
}

fn features(json: &str) -> Result<Vec<Value>> {
    let mut v: Value = serde_json::from_str(json).context("invalid GeoJSON")?;
    match v.get_mut("features").map(Value::take) {
        Some(Value::Array(f)) => Ok(f),
        _ => bail!("GeoJSON has no features array"),
    }
}

fn prop_str(f: &Value, key: &str) -> Option<String> {
    f["properties"][key].as_str().map(str::to_owned)
}

fn ring(v: &Value) -> Option<Vec<[f64; 2]>> {
    v.as_array()?
        .iter()
        .map(|p| Some([p.get(0)?.as_f64()?, p.get(1)?.as_f64()?]))
        .collect()
}

fn polygon(v: &Value) -> Option<Polygon> {
    v.as_array()?.iter().map(ring).collect()
}

fn polygons(geometry: &Value) -> Vec<Polygon> {
    let coords = &geometry["coordinates"];
    match geometry["type"].as_str() {
        Some("Polygon") => polygon(coords).into_iter().collect(),
        Some("MultiPolygon") => coords
            .as_array()
            .map(|ps| ps.iter().filter_map(polygon).collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Parses `ne_10m_admin_0_countries.geojson`.
pub fn parse_countries(json: &str) -> Result<Vec<CountryShape>> {
    let mut out = Vec::new();
    for f in features(json)? {
        let code = prop_str(&f, "ADM0_A3").context("country without ADM0_A3")?;
        out.push(CountryShape {
            name: prop_str(&f, "NAME").unwrap_or_else(|| code.clone()),
            subcontinent: prop_str(&f, "SUBREGION").unwrap_or_else(|| "Unknown".into()),
            polygons: polygons(&f["geometry"]),
            code,
        });
    }
    Ok(out)
}

/// Parses `ne_10m_lakes.geojson`.
pub fn parse_lakes(json: &str) -> Result<Vec<Polygon>> {
    Ok(features(json)?
        .iter()
        .flat_map(|f| polygons(&f["geometry"]))
        .collect())
}

/// Parses `ne_10m_populated_places_simple.geojson`.
pub fn parse_places(json: &str) -> Result<Vec<Place>> {
    let mut out = Vec::new();
    for f in features(json)? {
        let c = &f["geometry"]["coordinates"];
        let (Some(lon), Some(lat)) = (c[0].as_f64(), c[1].as_f64()) else {
            continue;
        };
        out.push(Place {
            name: prop_str(&f, "name").unwrap_or_default(),
            lon,
            lat,
            population: f["properties"]["pop_max"].as_f64().unwrap_or(0.0),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multipolygon_country() {
        let json = r#"{"type":"FeatureCollection","features":[{"type":"Feature",
            "properties":{"ADM0_A3":"AAA","NAME":"Aland","SUBREGION":"Somewhere"},
            "geometry":{"type":"MultiPolygon","coordinates":[[[[0,0],[1,0],[1,1],[0,0]]],[[[2,2],[3,2],[3,3],[2,2]]]]}}]}"#;
        let c = parse_countries(json).unwrap();
        assert_eq!(c[0].code, "AAA");
        assert_eq!(c[0].polygons.len(), 2);
        assert_eq!(c[0].polygons[1][0][1], [3.0, 2.0]);
    }
}
