//! Map file format written by `map-builder` and read by the game.
//!
//! The map is a `map.ron` file plus a location-ID texture (`locations.png`).
//! In the texture, each land pixel stores its location id in RGB
//! (`id = r | g << 8 | b << 16`) with alpha 255; water and out-of-map pixels
//! are fully transparent.

use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sim_core::AdjacencyCsr;

/// Bumped whenever the file layout changes incompatibly.
pub const MAP_FORMAT_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapFile {
    pub format_version: u32,
    pub meta: MapMeta,
    /// Modern countries from Natural Earth, used only to group locations
    /// geographically. They are not playable countries.
    pub geo_countries: Vec<GeoCountry>,
    pub locations: Vec<LocationDef>,
    /// Parent of a province is an area.
    pub provinces: Vec<GroupDef>,
    /// Parent of an area is a region.
    pub areas: Vec<GroupDef>,
    /// Parent of a region is a subcontinent.
    pub regions: Vec<GroupDef>,
    pub subcontinents: Vec<NamedDef>,
    /// Undirected edges, each listed once with `a < b`, sorted.
    pub adjacency: Vec<EdgeDef>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapMeta {
    pub name: String,
    /// Region extent in degrees: west, south, east, north.
    pub bbox: [f64; 4],
    pub projection: Projection,
    /// Location-ID texture, relative to the map file.
    pub id_texture: String,
    pub width: u32,
    pub height: u32,
    /// Projected x (km) of the left edge of the texture.
    pub x_min_km: f64,
    /// Projected y (km) of the top edge of the texture.
    pub y_max_km: f64,
    pub km_per_px: f64,
}

/// Spherical Lambert azimuthal equal-area projection.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Projection {
    pub lon0: f64,
    pub lat0: f64,
    pub radius_km: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GeoCountry {
    pub id: u32,
    /// Natural Earth `ADM0_A3` code.
    pub code: String,
    pub name: String,
    pub subcontinent: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocationDef {
    pub id: u32,
    /// Name of the settlement the location was seeded from, if any.
    pub name: Option<String>,
    pub province: u32,
    pub geo_country: u32,
    /// Seed point as `[lon, lat]` in degrees.
    pub seed: [f64; 2],
    /// Centroid in texture pixels as `[x, y]`.
    pub centroid_px: [f32; 2],
    pub area_km2: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroupDef {
    pub id: u32,
    pub name: String,
    pub parent: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NamedDef {
    pub id: u32,
    pub name: String,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EdgeKind {
    /// The two locations share a land border.
    Land,
    /// The two locations face each other across a short stretch of water.
    Strait,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EdgeDef {
    pub a: u32,
    pub b: u32,
    pub kind: EdgeKind,
    /// Shared border length for land edges, water crossing for straits.
    pub length_km: f32,
}

/// A validated map, ready for the simulation.
#[derive(Clone, Debug)]
pub struct LoadedMap {
    pub file: MapFile,
    pub adjacency: AdjacencyCsr,
}

#[derive(Debug)]
pub enum MapError {
    Io(std::io::Error),
    Parse(ron::error::SpannedError),
    Invalid(Vec<String>),
}

impl fmt::Display for MapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MapError::Io(e) => write!(f, "cannot read map file: {e}"),
            MapError::Parse(e) => write!(f, "cannot parse map file: {e}"),
            MapError::Invalid(problems) => {
                write!(f, "invalid map file ({} problems):", problems.len())?;
                for p in problems.iter().take(20) {
                    write!(f, "\n  - {p}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for MapError {}

/// Reads, parses and validates a `map.ron` file.
pub fn load_map(path: &Path) -> Result<LoadedMap, MapError> {
    let text = std::fs::read_to_string(path).map_err(MapError::Io)?;
    let file: MapFile = ron::from_str(&text).map_err(MapError::Parse)?;
    LoadedMap::new(file)
}

impl LoadedMap {
    /// Validates `file` and builds derived structures.
    pub fn new(file: MapFile) -> Result<Self, MapError> {
        let problems = file.validate();
        if !problems.is_empty() {
            return Err(MapError::Invalid(problems));
        }
        let adjacency = file.adjacency_csr();
        Ok(Self { file, adjacency })
    }
}

impl MapFile {
    pub fn adjacency_csr(&self) -> AdjacencyCsr {
        AdjacencyCsr::from_undirected_edges(
            self.locations.len(),
            self.adjacency.iter().map(|e| (e.a, e.b)),
        )
    }

    /// Returns every problem found; empty means the map is valid.
    pub fn validate(&self) -> Vec<String> {
        let mut p = Vec::new();
        if self.format_version != MAP_FORMAT_VERSION {
            p.push(format!(
                "format_version {} (expected {MAP_FORMAT_VERSION})",
                self.format_version
            ));
        }
        if self.locations.is_empty() {
            p.push("no locations".into());
        }

        check_dense("location", self.locations.iter().map(|l| l.id), &mut p);
        check_dense("province", self.provinces.iter().map(|g| g.id), &mut p);
        check_dense("area", self.areas.iter().map(|g| g.id), &mut p);
        check_dense("region", self.regions.iter().map(|g| g.id), &mut p);
        check_dense(
            "subcontinent",
            self.subcontinents.iter().map(|g| g.id),
            &mut p,
        );
        check_dense(
            "geo_country",
            self.geo_countries.iter().map(|g| g.id),
            &mut p,
        );

        let n_loc = self.locations.len();
        let mut province_size = vec![0usize; self.provinces.len()];
        for l in &self.locations {
            match province_size.get_mut(l.province as usize) {
                Some(size) => *size += 1,
                None => p.push(format!(
                    "location {} has unknown province {}",
                    l.id, l.province
                )),
            }
            if l.geo_country as usize >= self.geo_countries.len() {
                p.push(format!("location {} has unknown geo_country", l.id));
            }
            if l.area_km2.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
                p.push(format!("location {} has no area", l.id));
            }
        }
        for (i, size) in province_size.iter().enumerate() {
            if *size == 0 {
                p.push(format!("province {i} has no locations"));
            }
        }
        check_parents("province", &self.provinces, self.areas.len(), &mut p);
        check_parents("area", &self.areas, self.regions.len(), &mut p);
        check_parents("region", &self.regions, self.subcontinents.len(), &mut p);
        check_children("area", self.areas.len(), &self.provinces, &mut p);
        check_children("region", self.regions.len(), &self.areas, &mut p);

        let mut seen = BTreeSet::new();
        for e in &self.adjacency {
            if e.a >= e.b || e.b as usize >= n_loc {
                p.push(format!("bad edge ({}, {})", e.a, e.b));
            } else if !seen.insert((e.a, e.b)) {
                p.push(format!("duplicate edge ({}, {})", e.a, e.b));
            }
        }
        if !self.adjacency.is_sorted_by_key(|e| (e.a, e.b)) {
            p.push("adjacency is not sorted".into());
        }

        if p.is_empty() {
            let adj = self.adjacency_csr();
            let reachable = adj.reachable_from_first();
            if reachable != n_loc {
                p.push(format!(
                    "map is not connected: {reachable} of {n_loc} locations reachable"
                ));
            }
        }
        p
    }
}

fn check_dense(kind: &str, ids: impl Iterator<Item = u32>, p: &mut Vec<String>) {
    for (i, id) in ids.enumerate() {
        if id as usize != i {
            p.push(format!("{kind} at index {i} has id {id}"));
        }
    }
}

fn check_parents(kind: &str, groups: &[GroupDef], n_parents: usize, p: &mut Vec<String>) {
    for g in groups {
        if g.parent as usize >= n_parents {
            p.push(format!("{kind} {} has unknown parent {}", g.id, g.parent));
        }
    }
}

fn check_children(kind: &str, n: usize, children: &[GroupDef], p: &mut Vec<String>) {
    let mut has_child = vec![false; n];
    for c in children {
        if let Some(h) = has_child.get_mut(c.parent as usize) {
            *h = true;
        }
    }
    for (i, h) in has_child.iter().enumerate() {
        if !h {
            p.push(format!("{kind} {i} is empty"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(id: u32, parent: u32) -> GroupDef {
        GroupDef {
            id,
            name: format!("g{id}"),
            parent,
        }
    }

    fn location(id: u32, province: u32) -> LocationDef {
        LocationDef {
            id,
            name: None,
            province,
            geo_country: 0,
            seed: [0.0, 0.0],
            centroid_px: [0.0, 0.0],
            area_km2: 100.0,
        }
    }

    fn tiny_map() -> MapFile {
        MapFile {
            format_version: MAP_FORMAT_VERSION,
            meta: MapMeta {
                name: "test".into(),
                bbox: [0.0, 0.0, 1.0, 1.0],
                projection: Projection {
                    lon0: 0.5,
                    lat0: 0.5,
                    radius_km: 6371.0,
                },
                id_texture: "locations.png".into(),
                width: 4,
                height: 4,
                x_min_km: 0.0,
                y_max_km: 0.0,
                km_per_px: 1.0,
            },
            geo_countries: vec![GeoCountry {
                id: 0,
                code: "AAA".into(),
                name: "A".into(),
                subcontinent: 0,
            }],
            locations: vec![location(0, 0), location(1, 0), location(2, 1)],
            provinces: vec![group(0, 0), group(1, 0)],
            areas: vec![group(0, 0)],
            regions: vec![group(0, 0)],
            subcontinents: vec![NamedDef {
                id: 0,
                name: "S".into(),
            }],
            adjacency: vec![
                EdgeDef {
                    a: 0,
                    b: 1,
                    kind: EdgeKind::Land,
                    length_km: 3.0,
                },
                EdgeDef {
                    a: 1,
                    b: 2,
                    kind: EdgeKind::Strait,
                    length_km: 10.0,
                },
            ],
        }
    }

    #[test]
    fn valid_map_round_trips_through_ron() {
        let map = tiny_map();
        let text = ron::ser::to_string(&map).unwrap();
        let parsed: MapFile = ron::from_str(&text).unwrap();
        let loaded = LoadedMap::new(parsed).unwrap();
        assert_eq!(loaded.adjacency.neighbors(1), &[0, 2]);
    }

    #[test]
    fn rejects_disconnected_map() {
        let mut map = tiny_map();
        map.adjacency.pop();
        let problems = map.validate();
        assert!(
            problems.iter().any(|p| p.contains("not connected")),
            "{problems:?}"
        );
    }

    #[test]
    fn rejects_bad_references() {
        let mut map = tiny_map();
        map.locations[2].province = 9;
        map.adjacency[0] = EdgeDef {
            a: 1,
            b: 0,
            kind: EdgeKind::Land,
            length_km: 1.0,
        };
        let problems = map.validate();
        assert!(problems.iter().any(|p| p.contains("unknown province")));
        assert!(problems.iter().any(|p| p.contains("bad edge")));
        assert!(
            problems
                .iter()
                .any(|p| p.contains("province 1 has no locations"))
        );
    }
}
