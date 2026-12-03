//! Weekly economy: pop growth, then production and tax.
//!
//! Balance numbers below are placeholders chosen to give plausible magnitudes.
//! They are guesses, not tuned values; they exist so that the benchmark does
//! realistic work per location.

use crate::pop::{N_POP_TYPES, PopType};
use crate::world::World;

/// Logistic growth rate of every pop type, per week.
pub const GROWTH_PER_WEEK: f32 = 0.003;
/// Equilibrium size of each pop type per unit of development.
pub const CAP_PER_DEV: [f32; N_POP_TYPES] = [1000.0, 150.0, 40.0, 120.0];
/// Weekly tax per pop, by type.
pub const TAX_PER_POP: [f32; N_POP_TYPES] = [0.002, 0.004, 0.006, 0.001];
/// Starting pop as a fraction of the equilibrium size.
pub const START_FRACTION: f32 = 0.5;
/// Floor for the capacity divisor, so a zero-development location never divides by zero.
pub const MIN_CAP: f32 = 1e-6;

impl World {
    /// Runs one weekly economy step over all locations, in index order.
    pub(crate) fn weekly_economy(&mut self) {
        self.rebuild_derived();
        let n = self.len();
        for loc in 0..n {
            let dev = self.development[loc];
            let base = loc * N_POP_TYPES;
            let mut pop_tax = 0.0f32;
            for t in PopType::ALL {
                let i = base + t.index();
                let size = self.pops[i];
                let cap = (dev * CAP_PER_DEV[t.index()]).max(0.0);
                let next = size + GROWTH_PER_WEEK * size * (1.0 - size / cap.max(MIN_CAP));
                let next = next.max(0.0);
                self.pops[i] = next;
                pop_tax += next * TAX_PER_POP[t.index()];
            }
            let income = pop_tax * self.tax_multiplier[loc];
            self.income[loc] = income;
            if let Some(owner) = self.owner[loc] {
                self.treasury[owner.index()] += f64::from(income);
            }
        }
    }
}
