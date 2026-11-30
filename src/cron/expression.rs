use crate::cron;
use crate::cron::mask::{Mask, between};
use crate::cron::cursor::Cursor;
use crate::cron::{DayOfMonth, DayOfWeek, Hour, Minute, Month, TimeElement};
use std::iter::FusedIterator;
use std::str::FromStr;
use std::fmt::{Display, Write};
use chrono::{DateTime as ChronoDt, Datelike, NaiveDateTime, Timelike, Utc};

type DateTime = ChronoDt<Utc>;

pub struct Expression {
    text: Box<str>,
    month: Mask<Month>,
    day_of_month: Mask<DayOfMonth>,
    day_of_week: Mask<DayOfWeek>,
    hour: Mask<Hour>,
    minute: Mask<Minute>,
    both_days_specified: bool
}

impl Expression {
    fn new(
        text: impl Into<Box<str>>,
        minute: &cron::Token<Minute>,
        hour: &cron::Token<Hour>,
        day_of_month: &cron::Token<DayOfMonth>,
        month: &cron::Token<Month>,
        day_of_week: &cron::Token<DayOfWeek>,
    ) -> Self {
        Expression {
            text: text.into(),
            month: month.mask(),
            day_of_month: day_of_month.mask(),
            day_of_week: day_of_week.mask(),
            hour: hour.mask(),
            minute: minute.mask(),
            both_days_specified: !day_of_month.is_wildcard() && !day_of_week.is_wildcard(),
        }
    }

    fn expr_part(&self, index: usize) -> &str {
        self.text.split_ascii_whitespace().nth(index).unwrap()
    }

    fn minute_expr(&self) -> &str { self.expr_part(0) }
    fn hour_expr(&self) -> &str { self.expr_part(1) }
    fn day_of_month_expr(&self) -> &str { self.expr_part(2) }
    fn month_expr(&self) -> &str { self.expr_part(3) }
    fn day_of_week_expr(&self) -> &str { self.expr_part(4) }

    pub fn minute(&self) -> cron::Token<Minute> { self.minute_expr().parse().unwrap() }
    pub fn hour(&self) -> cron::Token<Hour> { self.hour_expr().parse().unwrap() }
    pub fn day_of_month(&self) -> cron::Token<DayOfMonth> { self.day_of_month_expr().parse().unwrap() }
    pub fn month(&self) -> cron::Token<Month> { self.month_expr().parse().unwrap() }
    pub fn day_of_week(&self) -> cron::Token<DayOfWeek> { self.day_of_week_expr().parse().unwrap() }

    pub fn json_val_sets(&self) -> String {
        let mut b = String::new();

        writeln!(b, "{{").expect("Writing to a String can't fail");
        writeln!(b, "  \"minute\": {:?},", self.minute.to_vec()).unwrap();
        writeln!(b, "  \"hour\": {:?},", self.hour.to_vec()).unwrap();
        writeln!(b, "  \"dayOfMonth\": {:?},", self.day_of_month.to_vec()).unwrap();
        writeln!(b, "  \"month\": {:?},", self.month.to_vec()).unwrap();
        writeln!(b, "  \"dayOfWeek\": {:?}", self.day_of_week.to_vec()).unwrap();
        writeln!(b, "}}").unwrap();

        b
    }

    pub(super) const SEARCH_GAP_YEARS: u8 = 8;
    pub fn next_since(&self, since: DateTime) -> Option<DateTime> {
        let limit = since.year() + Self::SEARCH_GAP_YEARS as i32;
        let mut cursor = since.naive_utc().next_minute()?;

        while cursor.year() <= limit {
            //? MONTH
            let Some(m) = self.month.next_in(cursor.month() as u8) else {
                cursor = cursor.next_year()?;
                continue;
            };
            if m.get() > cursor.month() as u8 {
                cursor = cursor.month_start(m)?;
                continue;
            }

            //? DAY
            let Some(d) = self.day_mask(cursor).next_in(cursor.day() as u8) else {
                cursor = cursor.next_month()?;
                continue;
            };
            if d.get() > cursor.day() as u8 {
                cursor = cursor.day_start(d)?;
                continue;
            }

            //? HOUR
            let Some(h) = self.hour.next_in(cursor.hour() as u8) else {
                cursor = cursor.next_day()?;
                continue;
            };
            if h.get() > cursor.hour() as u8 {
                cursor = cursor.hour_start(h)?;
            };

            //? MINUTE
            let Some(m) = self.minute.next_in(cursor.minute() as u8) else {
                cursor = cursor.next_hour()?;
                continue;
            };
            return Some(cursor.with_minute(m.into())?.and_utc());
        }
        None
    }

    fn day_mask(&self, t: NaiveDateTime) -> Mask<DayOfMonth> {
        let k = t.with_day(1).unwrap().weekday().num_days_from_sunday();
        let w = self.day_of_week.raw_bits();
        let mut weekday_mask = w >> k;
        weekday_mask |= w << (7 - k);
        weekday_mask &= 0b111_1111;
        weekday_mask *= 1 | 1<<7 | 1<<14 | 1<<21 | 1<<28;
        weekday_mask <<= 1;

        let result = if self.both_days_specified {
            self.day_of_month.raw_bits() | weekday_mask
        } else {
            self.day_of_month.raw_bits() & weekday_mask
        };

        let legalday_mask = between(1, t.num_days_in_month());
        Mask::from_bits(result & legalday_mask)
    }

    pub fn next(&self) -> Option<DateTime> {
        self.next_since(Utc::now())
    }

    pub fn upcoming_since(&self, since: DateTime) -> Upcoming<'_> {
        Upcoming { expr: self, last: since }
    }

    pub fn upcoming(&self) -> Upcoming<'_> {
        self.upcoming_since(Utc::now())
    }
}

impl Display for Expression {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.text)
    }
}

impl std::fmt::Debug for Expression {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Expression")
            .field("text", &self.text)
            .field("minute", &self.minute())
            .field("hour", &self.hour())
            .field("day_of_month", &self.day_of_month())
            .field("month", &self.month())
            .field("day_of_week", &self.day_of_week())
            .field("both_days_specified", &self.both_days_specified)
            .finish()
    }
}

impl FromStr for Expression {
    type Err = cron::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut tokens = s.split_whitespace();
        let minute = next_token(&mut tokens)?;
        let hour = next_token(&mut tokens)?;
        let day_of_month = next_token(&mut tokens)?;
        let month = next_token(&mut tokens)?;
        let day_of_week = next_token(&mut tokens)?;

        if tokens.next().is_some() {
            return Err(cron::Error::WrongFieldCount);
        }

        let expr_name = format!("{minute} {hour} {day_of_month} {month} {day_of_week}");
        let expr = Self::new(expr_name, &minute, &hour, &day_of_month, &month, &day_of_week);

        if day_of_week.is_wildcard() && !has_possible_date(&expr) {
            return Err(cron::Error::ImpossibleDate)
        }

        Ok(expr)
    }
}

fn next_token<'a, T: TimeElement>(fields: &mut impl Iterator<Item = &'a str>)
    -> Result<cron::Token<T>, cron::Error> {
    fields.next().ok_or(cron::Error::WrongFieldCount)?.parse()
}

pub(super) fn has_possible_date(expr: &Expression) -> bool {
    let months = expr.month;
    let days = expr.day_of_month;

    let longest = if months.intersects(Month::MASK_31) { 31 }
        else if months.intersects(Month::MASK_30) { 30 }
        else if !months.is_empty() { 29 }
        else { return false; };

    days.first().is_some_and(|d| d.get() <= longest)
}

#[derive(Debug, Clone)]
pub struct Upcoming<'a> {
    expr: &'a Expression,
    last: DateTime
}

impl FusedIterator for Upcoming<'_> {}

impl Iterator for Upcoming<'_> {
    type Item = DateTime;

    fn next(&mut self) -> Option<DateTime> {
        let next = self.expr.next_since(self.last)?;
        self.last = next;
        Some(next)
    }
}
