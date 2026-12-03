//! Synthetic maps of any size, to check that tick time does not depend on the
//! map's content. Same code path as a real map, only the input differs.

use sim_core::{AdjacencyCsr, CountryId, Setup};

/// Number of owning countries in a synthetic map.
pub const COUNTRIES: usize = 40;

/// A near-square grid of `n` locations with 4-neighbour adjacency.
/// Owners come in blocks of about 64 locations; development varies deterministically.
pub fn grid_setup(n: usize) -> Setup {
    let width = ((n as f64).sqrt().floor() as usize).max(1);
    let mut edges = Vec::with_capacity(2 * n);
    for i in 0..n {
        if (i % width) + 1 < width && i + 1 < n {
            edges.push((i as u32, (i + 1) as u32));
        }
        if i + width < n {
            edges.push((i as u32, (i + width) as u32));
        }
    }
    Setup {
        n_countries: COUNTRIES,
        neighbors: AdjacencyCsr::from_undirected_edges(n, edges),
        owner: (0..n)
            .map(|i| Some(CountryId(((i / 64) % COUNTRIES) as u32)))
            .collect(),
        development: (0..n)
            .map(|i| 1.0 + ((i as u64).wrapping_mul(2_654_435_761) % 1000) as f32 / 100.0)
            .collect(),
    }
}
