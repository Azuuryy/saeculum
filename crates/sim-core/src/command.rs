//! Commands are the only way the outside world changes a `World`.
//! They are applied in the order given, so the same list gives the same state.

use crate::ids::{ArmyId, CountryId, LocId};

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Command {
    /// Gives a location to a country, or leaves it without owner (`None`).
    TransferLocation { loc: LocId, to: Option<CountryId> },
    /// Sets a country-wide tax modifier (a fraction, `0.1` = +10%).
    /// Every location of that country becomes dirty.
    SetCountryTaxModifier { country: CountryId, value: f32 },
    /// Raises a new army of `owner` at `loc`. `strength` is in units of 10,000 men.
    RaiseArmy {
        owner: CountryId,
        loc: LocId,
        strength: f32,
    },
    /// Orders an army to march to `to` along a shortest path, replacing any
    /// previous order. Moving to the current location stops the army.
    MoveArmy { army: ArmyId, to: LocId },
    /// Ends the state of war between two countries. Sieges between them stop.
    MakePeace { a: CountryId, b: CountryId },
}
