//! End-to-end build on a small synthetic world: two countries sharing a
//! border, plus an island country across a narrow strait.

use map_builder::hierarchy::Sizes;
use map_builder::sources::{CountryShape, Inputs, Place, Polygon};
use map_builder::{Params, build};
use sim_data::map::EdgeKind;

fn rect(w: f64, s: f64, e: f64, n: f64) -> Polygon {
    vec![vec![[w, s], [e, s], [e, n], [w, n], [w, s]]]
}

fn country(code: &str, sub: &str, poly: Polygon) -> CountryShape {
    CountryShape {
        code: code.into(),
        name: code.into(),
        subcontinent: sub.into(),
        polygons: vec![poly],
    }
}

fn inputs() -> Inputs {
    Inputs {
        countries: vec![
            country("AAA", "West", rect(0.5, 41.0, 5.0, 49.0)),
            country("BBB", "East", rect(5.0, 41.0, 9.0, 49.0)),
            country("CCC", "East", rect(9.3, 44.0, 9.9, 46.0)),
        ],
        // A lake in the middle of AAA.
        lakes: vec![rect(2.0, 44.0, 2.6, 44.6)],
        places: vec![
            Place {
                name: "Alpha".into(),
                lon: 2.0,
                lat: 46.0,
                population: 1e6,
            },
            Place {
                name: "Beta".into(),
                lon: 7.0,
                lat: 45.0,
                population: 5e5,
            },
            Place {
                name: "In the sea".into(),
                lon: 9.15,
                lat: 45.0,
                population: 9e6,
            },
        ],
    }
}

fn params() -> Params {
    Params {
        name: "test".into(),
        bbox: [0.0, 40.0, 10.0, 50.0],
        width: 400,
        locations: 80,
        province: Sizes {
            target: 6,
            min: 4,
            max: 9,
        },
        area: Sizes {
            target: 4,
            min: 2,
            max: 6,
        },
        region: Sizes {
            target: 3,
            min: 2,
            max: 5,
        },
        strait_km: 40.0,
        min_location_fraction: 0.15,
    }
}

#[test]
fn builds_valid_connected_map() {
    let built = build(&inputs(), &params()).expect("build failed");
    let map = &built.map;
    assert!(map.validate().is_empty());

    let n = map.locations.len();
    assert!((64..=96).contains(&n), "{n} locations for a target of 80");
    assert_eq!(map.geo_countries.len(), 3);
    assert_eq!(map.subcontinents.len(), 2);

    // Settlements on land become named seeds; the one at sea does not.
    let names: Vec<&str> = map
        .locations
        .iter()
        .filter_map(|l| l.name.as_deref())
        .collect();
    assert!(names.contains(&"Alpha") && names.contains(&"Beta"));
    assert!(!names.contains(&"In the sea"));

    // The island is reachable only through a strait.
    let island = map
        .geo_countries
        .iter()
        .position(|c| c.code == "CCC")
        .unwrap() as u32;
    let is_island = |l: u32| map.locations[l as usize].geo_country == island;
    assert!(
        map.adjacency
            .iter()
            .any(|e| e.kind == EdgeKind::Strait && (is_island(e.a) != is_island(e.b)))
    );
    assert!(
        !map.adjacency
            .iter()
            .any(|e| e.kind == EdgeKind::Land && (is_island(e.a) != is_island(e.b)))
    );

    // Provinces never mix countries, and every pixel's id is a real location.
    for p in 0..map.provinces.len() as u32 {
        let mut countries: Vec<u32> = map
            .locations
            .iter()
            .filter(|l| l.province == p)
            .map(|l| l.geo_country)
            .collect();
        countries.dedup();
        assert_eq!(countries.len(), 1, "province {p} spans countries");
    }
    assert!(
        built
            .labels
            .iter()
            .all(|&l| l == map_builder::partition::WATER || (l as usize) < n)
    );

    // Locations in the same province have contiguous ids.
    assert!(map.locations.is_sorted_by_key(|l| l.province));
}

#[test]
fn build_is_deterministic() {
    let a = build(&inputs(), &params()).unwrap();
    let b = build(&inputs(), &params()).unwrap();
    assert_eq!(a.map, b.map);
    assert_eq!(a.labels, b.labels);
}

#[test]
fn location_count_is_a_parameter() {
    let mut p = params();
    p.locations = 30;
    let small = build(&inputs(), &p).unwrap();
    p.locations = 150;
    p.width = 600;
    let large = build(&inputs(), &p).unwrap();
    assert!(small.map.locations.len() < 40);
    assert!(large.map.locations.len() > 120);
}
