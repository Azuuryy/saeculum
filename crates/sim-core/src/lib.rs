//! Headless, deterministic simulation core for Saeculum.
//!
//! This crate must never depend on Bevy or any rendering/windowing code.
//! See `docs/design.md` for the data layout and tick schedule.
//!
//! Determinism: the state changes only through `World::apply` and
//! `World::advance_day`. No wall clock, no hash-map iteration, no unordered
//! parallel reductions.

pub mod adjacency;
pub mod army;
pub mod command;
pub mod date;
pub mod economy;
pub mod ids;
pub mod pop;
pub mod tick;
pub mod world;

pub use adjacency::AdjacencyCsr;
pub use army::{ArmyInfo, ArmyState};
pub use command::Command;
pub use date::Date;
pub use ids::{ArmyId, CountryId, LocId, ProvId};
pub use pop::{N_POP_TYPES, PopType};
pub use world::{Setup, World, WorldError};
