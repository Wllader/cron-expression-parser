use crate::cron::{Hour, Month, DayOfMonth};
use chrono::{Datelike, NaiveDate, NaiveDateTime, TimeDelta, Timelike};


/// Calendar jumps used by the search. Each one resets every smaller unit.
pub(super) trait Cursor: Sized {
    fn next_year(self) -> Option<Self>;
    fn next_month(self) -> Option<Self>;
    fn next_day(self) -> Option<Self>;
    fn next_hour(self) -> Option<Self>;
    fn next_minute(self) -> Option<Self>;

    fn month_start(self, m: Month) -> Option<Self>;
    fn day_start(self, d: DayOfMonth) -> Option<Self>;
    fn hour_start(self, h: Hour) -> Option<Self>;
}

impl Cursor for NaiveDateTime {
    fn next_year(self) -> Option<Self> {
        NaiveDate::from_ymd_opt(self.year() + 1, 1, 1)?.and_hms_opt(0, 0, 0)
    }
    fn next_month(self) -> Option<Self> {
        if self.month() == 12 { return self.next_year(); }
        NaiveDate::from_ymd_opt(self.year(), self.month() + 1, 1)?.and_hms_opt(0, 0, 0)
    }
    fn next_day(self) -> Option<Self> {
        self.date().succ_opt()?.and_hms_opt(0, 0, 0)
    }
    fn next_hour(self) -> Option<Self> {
        self.date().and_hms_opt(self.hour(), 0, 0)?.checked_add_signed(TimeDelta::hours(1))
    }
    fn next_minute(self) -> Option<Self> {
        self.with_second(0)?.with_nanosecond(0)?.checked_add_signed(TimeDelta::minutes(1))
    }

    fn month_start(self, m: Month) -> Option<Self> {
        NaiveDate::from_ymd_opt(self.year(), m.into(), 1)?.and_hms_opt(0, 0, 0)
    }
    fn day_start(self, d: DayOfMonth) -> Option<Self> {
        NaiveDate::from_ymd_opt(self.year(), self.month(), d.into())?.and_hms_opt(0, 0, 0)
    }
    fn hour_start(self, h: Hour) -> Option<Self> {
        self.date().and_hms_opt(h.into(), 0, 0)
    }
}
