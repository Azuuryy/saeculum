//! Commands are the only way the outside world changes a `World`.
//! They are applied in the order given, so the same list gives the same state.

use crate::ids::{CountryId, LocId};

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Command {
    /// Gives a location to a country, or leaves it without owner (`None`).
    TransferLocation { loc: LocId, to: Option<CountryId> },
    /// Sets a country-wide tax modifier (a fraction, `0.1` = +10%).
    /// Every location of that country becomes dirty.
    SetCountryTaxModifier { country: CountryId, value: f32 },
}
