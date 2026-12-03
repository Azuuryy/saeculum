//! Headless, deterministic simulation core for Saeculum.
//!
//! This crate must never depend on Bevy or any rendering/windowing code.
//! See `docs/design.md` for the data layout and tick schedule.

pub mod ids;

pub use ids::{CountryId, LocId, ProvId};
