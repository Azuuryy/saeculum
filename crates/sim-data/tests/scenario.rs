//! A map file becomes a world with the same locations, owners and adjacency.

use sim_core::{CountryId, LocId};
use sim_data::map::MapFile;
use sim_data::{LoadedMap, world_from_map};

const MAP: &str = r#"(
    format_version: 1,
    meta: (
        name: "test",
        bbox: (0.0, 0.0, 1.0, 1.0),
        projection: (lon0: 0.5, lat0: 0.5, radius_km: 6371.0),
        id_texture: "locations.png",
        width: 4, height: 4,
        x_min_km: 0.0, y_max_km: 0.0, km_per_px: 1.0,
    ),
    geo_countries: [
        (id: 0, code: "AAA", name: "A", subcontinent: 0),
        (id: 1, code: "BBB", name: "B", subcontinent: 0),
    ],
    locations: [
        (id: 0, name: None, province: 0, geo_country: 0, seed: (0.0, 0.0), centroid_px: (0.0, 0.0), area_km2: 2000.0),
        (id: 1, name: None, province: 0, geo_country: 0, seed: (0.0, 0.0), centroid_px: (0.0, 0.0), area_km2: 500.0),
        (id: 2, name: None, province: 1, geo_country: 1, seed: (0.0, 0.0), centroid_px: (0.0, 0.0), area_km2: 3000.0),
    ],
    provinces: [(id: 0, name: "p0", parent: 0), (id: 1, name: "p1", parent: 0)],
    areas: [(id: 0, name: "a", parent: 0)],
    regions: [(id: 0, name: "r", parent: 0)],
    subcontinents: [(id: 0, name: "s")],
    adjacency: [
        (a: 0, b: 1, kind: Land, length_km: 3.0),
        (a: 1, b: 2, kind: Strait, length_km: 10.0),
    ],
)"#;

#[test]
fn map_becomes_world() {
    let file: MapFile = ron::from_str(MAP).unwrap();
    let map = LoadedMap::new(file).unwrap();
    let world = world_from_map(&map).unwrap();

    assert_eq!(world.len(), 3);
    assert_eq!(world.n_countries(), 2);
    assert_eq!(world.owner(LocId(2)), Some(CountryId(1)));
    assert_eq!(world.development(LocId(0)), 2.0);
    assert_eq!(world.neighbors(LocId(1)), &[0, 2]);
}
