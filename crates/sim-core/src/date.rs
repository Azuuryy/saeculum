//! Game calendar. Simplified on purpose: 365-day years, no leap days, no months yet.

/// First year of a campaign's calendar.
pub const START_YEAR: i32 = 1300;
pub const DAYS_PER_YEAR: u32 = 365;
pub const DAYS_PER_WEEK: u32 = 7;

/// Game date as days elapsed since 1 January of [`START_YEAR`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub day: u32,
}

impl Date {
    /// Calendar year of this date.
    pub fn year(self) -> i32 {
        START_YEAR + (self.day / DAYS_PER_YEAR) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn year_advances_every_365_days() {
        assert_eq!(Date { day: 0 }.year(), START_YEAR);
        assert_eq!(Date { day: 364 }.year(), START_YEAR);
        assert_eq!(Date { day: 365 }.year(), START_YEAR + 1);
    }
}
