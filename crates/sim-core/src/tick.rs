//! Tick schedule. Only the daily cache refresh and the weekly economy exist so far;
//! movement, combat and monthly aggregates come in later milestones and must follow
//! the same rules.

use crate::date::DAYS_PER_WEEK;
use crate::world::World;

impl World {
    /// Advances the game by one day.
    pub fn advance_day(&mut self) {
        self.date.day += 1;
        // Daily: refresh cached modifiers of dirty locations. Cheap when nothing changed.
        self.rebuild_derived();
        if self.date.day % DAYS_PER_WEEK == 0 {
            self.weekly_economy();
        }
    }
}
