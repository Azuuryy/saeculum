//! Turns a validated map into a starting `World`.
//!
//! Starting values are placeholders for now (a guess, not history):
//! - the owner of each location is its modern country (Natural Earth);
//! - development is the location area divided by 1,000 km².

use sim_core::{CountryId, Setup, World, WorldError};

use crate::map::LoadedMap;

/// Area in km² that counts as one unit of development. Placeholder.
pub const KM2_PER_DEVELOPMENT: f32 = 1_000.0;

/// Builds the simulation setup for a map.
pub fn setup_from_map(map: &LoadedMap) -> Setup {
    let file = &map.file;
    Setup {
        n_countries: file.geo_countries.len(),
        neighbors: map.adjacency.clone(),
        owner: file
            .locations
            .iter()
            .map(|l| Some(CountryId(l.geo_country)))
            .collect(),
        development: file
            .locations
            .iter()
            .map(|l| l.area_km2 / KM2_PER_DEVELOPMENT)
            .collect(),
    }
}

/// Builds the starting world for a map.
pub fn world_from_map(map: &LoadedMap) -> Result<World, WorldError> {
    World::new(setup_from_map(map))
}
