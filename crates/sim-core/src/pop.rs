//! Pop types. A location holds one aggregate size per type, never individual pops.

pub const N_POP_TYPES: usize = 4;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PopType {
    Peasants = 0,
    Burghers = 1,
    Nobles = 2,
    Clergy = 3,
}

impl PopType {
    pub const ALL: [PopType; N_POP_TYPES] = [
        PopType::Peasants,
        PopType::Burghers,
        PopType::Nobles,
        PopType::Clergy,
    ];

    /// Column of this type in the flat `[location][type]` pop table.
    #[inline]
    pub fn index(self) -> usize {
        self as usize
    }
}
