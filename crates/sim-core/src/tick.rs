//! Tick schedule. Daily: cache refresh, then armies (movement, battles, sieges).
//! Weekly: economy. Every daily system must touch active objects only.

use crate::date::DAYS_PER_WEEK;
use crate::world::World;

impl World {
    /// Advances the game by one day.
    pub fn advance_day(&mut self) {
        self.date.day += 1;
        // Daily: refresh cached modifiers of dirty locations. Cheap when nothing changed.
        self.rebuild_derived();
        self.advance_armies();
        if self.date.day % DAYS_PER_WEEK == 0 {
            self.weekly_economy();
        }
    }
}
