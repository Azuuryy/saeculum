//! Loading and validation of map and content files produced offline
//! (for example by `map-builder`). Parsed once at startup, never per tick.

pub mod map;

pub use map::{LoadedMap, MapError, load_map};
