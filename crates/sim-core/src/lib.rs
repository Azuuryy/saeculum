//! Headless, deterministic simulation core for Saeculum.
//!
//! This crate must never depend on Bevy or any rendering/windowing code.
//! See `docs/design.md` for the data layout and tick schedule.

pub mod adjacency;
pub mod ids;

pub use adjacency::AdjacencyCsr;
pub use ids::{CountryId, LocId, ProvId};
