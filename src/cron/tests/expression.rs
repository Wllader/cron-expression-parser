use super::*;

fn expr(s: &str) -> Result<Expression, cron::Error> {
    s.parse()
}

#[test]
fn parses_all_fields() {
    let e = expr("*/15 0 1,15 1-6 1-5").unwrap();
    assert_eq!(e.minute().mask().to_vec(), [0, 15, 30, 45]);
    assert_eq!(e.hour().mask().to_vec(), [0]);
    assert_eq!(e.day_of_month().mask().to_vec(), [1, 15]);
    assert_eq!(e.month().mask().to_vec(), [1, 2, 3, 4, 5, 6]);
    assert_eq!(e.day_of_week().mask().to_vec(), [1, 2, 3, 4, 5]);
}

#[test]
fn all_wildcards() {
    let e = expr("* * * * *").unwrap();
    assert!(e.minute().is_wildcard());
    assert!(e.hour().is_wildcard());
    assert!(e.day_of_month().is_wildcard());
    assert!(e.month().is_wildcard());
    assert!(e.day_of_week().is_wildcard());
}

#[test]
fn extra_whitespace_is_allowed() {
    assert!(expr("  *  *\t* *   * ").is_ok());
}

#[test]
fn wrong_field_count() {
    for s in ["", "   ", "*", "* * * *", "* * * * * *"] {
        assert!(
            matches!(expr(s), Err(cron::Error::WrongFieldCount)),
            "expected WrongFieldCount for {s:?}"
        );
    }
}

#[test]
fn bad_field_values_are_reported() {
    assert!(matches!(expr("60 * * * *"), Err(cron::Error::OutOfRange)));
    assert!(matches!(expr("* 24 * * *"), Err(cron::Error::OutOfRange)));
    assert!(matches!(expr("* * 0 * *"), Err(cron::Error::OutOfRange)));
    assert!(matches!(expr("* * * 13 *"), Err(cron::Error::OutOfRange)));
    assert!(matches!(expr("* * * * 7"), Err(cron::Error::OutOfRange)));
    assert!(matches!(expr("*/0 * * * *"), Err(cron::Error::InvalidStep)));
    assert!(matches!(expr("a * * * *"), Err(cron::Error::InvalidNumber(_))));
}

#[test]
fn getters_return_each_field() {
    let e = expr("*/15 0 1,15 1-6 1-5").unwrap();
    assert_eq!(e.minute().to_string(), "*/15");
    assert_eq!(e.hour().to_string(), "0");
    assert_eq!(e.day_of_month().to_string(), "1,15");
    assert_eq!(e.month().to_string(), "1-6");
    assert_eq!(e.day_of_week().to_string(), "1-5");
}

#[test]
fn getters_return_normalized_tokens() {
    let e = expr("0-59 5-5 1-31 1,* 0-6/1").unwrap();
    assert!(e.minute().is_wildcard());
    assert!(matches!(e.hour(), Token::Literal(_)));
    assert!(e.day_of_month().is_wildcard());
    assert!(e.month().is_wildcard());
    assert!(e.day_of_week().is_wildcard());
}

#[test]
fn display_is_the_normalized_form() {
    assert_eq!(expr("  0-59  5-5	1-31 *   0-6 ").unwrap().to_string(), "* 5 * * *");
    assert_eq!(expr("10-59/25 * * * *").unwrap().to_string(), "10/25 * * * *");
    assert_eq!(expr("1,* * 3-3,7 * *").unwrap().to_string(), "* * 3,7 * *");
}

#[test]
fn stored_form_reparses_to_the_same_schedule() {
    for s in [
        "* * * * *", "*/15 0 1,15 1-6 1-5", "0 9-17/2 * * *", "10/25 * * * *",
        "1-3,2-4 5-5 */10 2,4-6 0", "  0-59  23 31 1,3 * ", "0 0 13 * 5",
        "10-59 * 29-31 * *", "10-59/25 */7 5-31/7 * *",
    ] {
        let e = expr(s).unwrap();
        let reparsed = expr(&e.to_string()).unwrap();
        assert_eq!(reparsed.json_val_sets(), e.json_val_sets(), "schedule changed for {s:?}");
        assert_eq!(reparsed.to_string(), e.to_string(), "normal form isn't stable for {s:?}");

        // the getters re-parse the stored form, so they must never panic
        let _ = (e.minute(), e.hour(), e.day_of_month(), e.month(), e.day_of_week());
    }
}

#[test]
fn display_round_trips() {
    for s in ["* * * * *", "*/5 0 1,15 * 1-5", "0 12 * 1-6 0", "30 4 1,15 * *"] {
        assert_eq!(expr(s).unwrap().to_string(), s);
    }
}

#[test]
fn impossible_dates_are_rejected_when_weekday_is_wildcard() {
    assert!(matches!(expr("0 0 31 2 *"), Err(cron::Error::ImpossibleDate)));
    assert!(matches!(expr("0 0 30 2 *"), Err(cron::Error::ImpossibleDate)));
    assert!(matches!(expr("0 0 31 4 *"), Err(cron::Error::ImpossibleDate)));
    assert!(matches!(expr("0 0 31 4,6,9,11 *"), Err(cron::Error::ImpossibleDate)));
    assert!(matches!(expr("0 0 30,31 2 *"), Err(cron::Error::ImpossibleDate)));
}

#[test]
fn possible_dates_are_accepted() {
    assert!(expr("0 0 29 2 *").is_ok());
    assert!(expr("0 0 30 4 *").is_ok());
    assert!(expr("0 0 31 1 *").is_ok());
    assert!(expr("0 0 31 1,4 *").is_ok());
    assert!(expr("0 0 15,31 2 *").is_ok());
    assert!(expr("0 0 * * *").is_ok());
}

#[test]
fn restricted_weekday_allows_impossible_day_of_month() {
    assert!(expr("0 0 31 2 1").is_ok());
}

/// Straightforward reference implementation that `expression::has_possible_date` must agree with.
fn has_possible_date_slow(e: &Expression) -> bool {
    let months = e.month().mask().to_vec();
    let days = e.day_of_month().mask().to_vec();
    months.iter().any(|&m| days.iter().any(|&d| d <= Month::raw_max_days(m)))
}

/// A restricted day-of-week skips the impossible-date check in `from_str`,
/// so any day-of-month/month combination can be built for comparison.
fn with_dates(days: &str, months: &str) -> Expression {
    expr(&format!("0 0 {days} {months} 1")).unwrap()
}

fn assert_fast_matches_slow(days: &str, months: &str) {
    let e = with_dates(days, months);
    assert_eq!(
        cron::expression::has_possible_date(&e),
        has_possible_date_slow(&e),
        "mismatch for day_of_month={days:?}, month={months:?}"
    );
}

#[test]
fn has_possible_date_matches_reference_for_every_single_pair() {
    for m in 1..=12 {
        for d in 1..=31 {
            assert_fast_matches_slow(&d.to_string(), &m.to_string());
        }
    }
}

#[test]
fn has_possible_date_matches_reference_for_sets() {
    let days = ["*", "31", "30,31", "15,31", "29-31", "1-31/10", "*/15", "28,29"];
    let months = ["*", "2", "4,6", "4,6,9,11", "1,4", "2,4", "1-6", "*/3", "11-12"];
    for d in days {
        for m in months {
            assert_fast_matches_slow(d, m);
        }
    }
}

#[test]
fn json_val_sets_lists_every_field() {
    let json = expr("5 1 1 1 1").unwrap().json_val_sets();
    assert_eq!(
        json,
        "{\n  \"minute\": [5],\n  \"hour\": [1],\n  \"dayOfMonth\": [1],\n  \"month\": [1],\n  \"dayOfWeek\": [1]\n}\n"
    );
}

mod next_since {
    use super::*;
    use chrono::{DateTime, TimeDelta, TimeZone, Timelike, Utc};

    fn dt(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
    }

    fn next(e: &str, since: DateTime<Utc>) -> DateTime<Utc> {
        let expr: Expression = e.parse().unwrap();
        expr.next_since(since)
            .unwrap_or_else(|| panic!("no match for {e:?} after {since}"))
    }

    #[test]
    fn result_is_strictly_after_since() {
        assert_eq!(next("*/15 * * * *", dt(2025, 1, 1, 12, 0)), dt(2025, 1, 1, 12, 15));
        assert_eq!(next("*/15 * * * *", dt(2025, 1, 1, 12, 15)), dt(2025, 1, 1, 12, 30));
    }

    #[test]
    fn seconds_and_nanoseconds_are_dropped() {
        let since = dt(2025, 1, 1, 12, 0).with_second(30).unwrap().with_nanosecond(500).unwrap();
        assert_eq!(next("* * * * *", since), dt(2025, 1, 1, 12, 1));
    }

    #[test]
    fn minute_carries_into_next_hour() {
        assert_eq!(next("*/15 * * * *", dt(2025, 1, 1, 12, 46)), dt(2025, 1, 1, 13, 0));
        assert_eq!(next("7,37 * * * *", dt(2025, 1, 1, 12, 40)), dt(2025, 1, 1, 13, 7));
    }

    #[test]
    fn minute_carries_over_midnight() {
        assert_eq!(next("5 * * * *", dt(2025, 1, 1, 23, 10)), dt(2025, 1, 2, 0, 5));
    }

    #[test]
    fn hour_jump_resets_minute() {
        assert_eq!(next("30 9 * * *", dt(2025, 1, 1, 8, 45)), dt(2025, 1, 1, 9, 30));
        assert_eq!(next("30 9 * * *", dt(2025, 1, 1, 10, 0)), dt(2025, 1, 2, 9, 30));
    }

    #[test]
    fn year_rolls_over() {
        assert_eq!(next("0 0 1 1 *", dt(2025, 12, 31, 23, 59)), dt(2026, 1, 1, 0, 0));
        assert_eq!(next("0 0 1 3 *", dt(2025, 6, 1, 0, 0)), dt(2026, 3, 1, 0, 0));
    }

    #[test]
    fn leap_day_is_found() {
        assert_eq!(next("0 0 29 2 *", dt(2025, 1, 1, 0, 0)), dt(2028, 2, 29, 0, 0));
    }

    #[test]
    fn short_months_are_skipped() {
        assert_eq!(next("0 0 31 * *", dt(2025, 4, 1, 0, 0)), dt(2025, 5, 31, 0, 0));
    }

    #[test]
    fn weekday_zero_is_sunday() {
        assert_eq!(next("0 0 * * 0", dt(2025, 1, 1, 12, 0)), dt(2025, 1, 5, 0, 0));
    }

    #[test]
    fn restricted_weekday_with_wildcard_day_must_match_weekday() {
        assert_eq!(next("0 12 * * 1-5", dt(2025, 2, 1, 0, 0)), dt(2025, 2, 3, 12, 0));
    }

    #[test]
    fn both_day_fields_restricted_use_or() {
        assert_eq!(next("0 0 13 * 5", dt(2025, 1, 11, 0, 0)), dt(2025, 1, 13, 0, 0));
        assert_eq!(next("0 0 13 * 5", dt(2025, 1, 13, 1, 0)), dt(2025, 1, 17, 0, 0));
        assert_eq!(next("0 0 31 2 1", dt(2025, 2, 1, 0, 0)), dt(2025, 2, 3, 0, 0));
    }

    #[test]
    fn daily_at_midnight() {
        assert_eq!(next("0 0 * * *", dt(2025, 1, 1, 12, 0)), dt(2025, 1, 2, 0, 0));
        assert_eq!(next("0 0 * * *", dt(2025, 1, 1, 0, 0)), dt(2025, 1, 2, 0, 0));
    }

    #[test]
    fn weekly_on_monday_morning() {
        assert_eq!(next("30 8 * * 1", dt(2025, 1, 1, 12, 0)), dt(2025, 1, 6, 8, 30));
        assert_eq!(next("30 8 * * 1", dt(2025, 1, 6, 8, 0)), dt(2025, 1, 6, 8, 30));
        assert_eq!(next("30 8 * * 1", dt(2025, 1, 6, 8, 30)), dt(2025, 1, 13, 8, 30));
    }

    #[test]
    fn stepped_hour_range() {
        assert_eq!(next("0 9-17/2 * * *", dt(2025, 1, 1, 8, 0)), dt(2025, 1, 1, 9, 0));
        assert_eq!(next("0 9-17/2 * * *", dt(2025, 1, 1, 9, 1)), dt(2025, 1, 1, 11, 0));
        assert_eq!(next("0 9-17/2 * * *", dt(2025, 1, 1, 16, 0)), dt(2025, 1, 1, 17, 0));
        assert_eq!(next("0 9-17/2 * * *", dt(2025, 1, 1, 17, 1)), dt(2025, 1, 2, 9, 0));
    }

    #[test]
    fn day_carries_into_next_month() {
        assert_eq!(next("0 0 * * *", dt(2025, 1, 31, 23, 30)), dt(2025, 2, 1, 0, 0));
        assert_eq!(next("0 0 * * *", dt(2025, 2, 28, 12, 0)), dt(2025, 3, 1, 0, 0));
        assert_eq!(next("0 0 * * *", dt(2024, 2, 28, 12, 0)), dt(2024, 2, 29, 0, 0));
    }

    #[test]
    fn day_30_skips_february() {
        assert_eq!(next("0 0 30 * *", dt(2025, 1, 31, 0, 0)), dt(2025, 3, 30, 0, 0));
        assert_eq!(next("0 0 31 * *", dt(2025, 2, 1, 0, 0)), dt(2025, 3, 31, 0, 0));
    }

    #[test]
    fn leap_day_across_a_non_leap_century() {
        assert_eq!(next("0 0 29 2 *", dt(2096, 3, 1, 0, 0)), dt(2104, 2, 29, 0, 0));
    }

    #[test]
    fn end_of_representable_time_returns_none() {
        let e = |s: &str| s.parse::<Expression>().unwrap();
        let max = DateTime::<Utc>::MAX_UTC;
        assert_eq!(e("* * * * *").next_since(max), None);
        assert_eq!(e("* * * * *").next_since(max - TimeDelta::seconds(30)), None);
        assert_eq!(e("0 * * * *").next_since(max - TimeDelta::minutes(30)), None);
    }

    /// Reference search that steps through days one at a time and checks the day rule
    /// directly, instead of jumping through a per-month day mask.
    fn next_since_slow(e: &Expression, since: DateTime<Utc>) -> Option<DateTime<Utc>> {
        use crate::cron::cursor::Cursor;
        use chrono::Datelike;

        let (minute, hour, month) = (e.minute().mask(), e.hour().mask(), e.month().mask());
        let (day_of_month, day_of_week) = (e.day_of_month().mask(), e.day_of_week().mask());
        let both_days_specified = !e.day_of_month().is_wildcard() && !e.day_of_week().is_wildcard();

        let limit = since.year() + Expression::SEARCH_GAP_YEARS as i32;
        let mut cursor = since.naive_utc().next_minute()?;

        while cursor.year() <= limit {
            let Some(m) = month.next_in(cursor.month() as u8) else {
                cursor = cursor.next_year()?;
                continue;
            };
            if m.get() > cursor.month() as u8 {
                cursor = cursor.month_start(m)?;
                continue;
            }

            let md = day_of_month.contains(cursor.day() as u8);
            let wd = day_of_week.contains(cursor.weekday().num_days_from_sunday() as u8);
            let day_matches = if both_days_specified { md || wd } else { md && wd };
            if !day_matches {
                cursor = cursor.next_day()?;
                continue;
            }

            let Some(h) = hour.next_in(cursor.hour() as u8) else {
                cursor = cursor.next_day()?;
                continue;
            };
            if h.get() > cursor.hour() as u8 {
                cursor = cursor.hour_start(h)?;
            }

            let Some(m) = minute.next_in(cursor.minute() as u8) else {
                cursor = cursor.next_hour()?;
                continue;
            };
            return Some(cursor.with_minute(m.into())?.and_utc());
        }
        None
    }

    /// The day-mask search must find exactly what stepping through days one at a time finds.
    #[test]
    fn day_mask_search_matches_day_stepping_reference() {
        let days_of_month = ["*", "1", "13", "29", "30", "31", "1,15", "29-31", "*/10", "5-20/3"];
        let months = ["*", "2", "1,2", "4,6,9,11", "12", "*/5"];
        let days_of_week = ["*", "0", "1", "5", "6", "1-5", "0,6", "*/2"];

        for dom in days_of_month {
            for month in months {
                for dow in days_of_week {
                    let s = format!("7 9 {dom} {month} {dow}");
                    let Ok(e) = s.parse::<Expression>() else { continue };

                    let mut since = dt(2023, 1, 1, 0, 0);
                    for _ in 0..60 {
                        assert_eq!(e.next_since(since), next_since_slow(&e, since), "{s:?} since {since}");
                        since += TimeDelta::days(17) + TimeDelta::hours(5) + TimeDelta::minutes(13);
                    }

                    let mut since = dt(2095, 11, 30, 23, 0);
                    for _ in 0..40 {
                        let found = e.next_since(since);
                        assert_eq!(found, next_since_slow(&e, since), "{s:?} since {since}");
                        match found {
                            Some(t) => since = t,
                            None => break,
                        }
                    }
                }
            }
        }
    }
}

mod upcoming {
    use super::*;
    use chrono::{DateTime, TimeZone, Utc};

    fn dt(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
    }

    fn expr(s: &str) -> Expression {
        s.parse().unwrap()
    }

    #[test]
    fn first_item_equals_next_since() {
        let e = expr("0 0 13 * 5");
        let since = dt(2025, 1, 11, 0, 0);
        assert_eq!(e.upcoming_since(since).next(), e.next_since(since));
    }

    #[test]
    fn yields_consecutive_matches_across_an_hour() {
        let e = expr("*/15 * * * *");
        let got: Vec<_> = e.upcoming_since(dt(2025, 1, 1, 12, 0)).take(5).collect();
        assert_eq!(got, [
            dt(2025, 1, 1, 12, 15),
            dt(2025, 1, 1, 12, 30),
            dt(2025, 1, 1, 12, 45),
            dt(2025, 1, 1, 13, 0),
            dt(2025, 1, 1, 13, 15),
        ]);
    }

    #[test]
    fn values_are_strictly_increasing() {
        let e = expr("0 0 13 * 5");
        let got: Vec<_> = e.upcoming_since(dt(2025, 1, 1, 0, 0)).take(100).collect();
        assert_eq!(got.len(), 100);
        assert!(got.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn every_value_is_a_match() {
        let e = expr("30 9 * * 1-5");
        let mut prev = dt(2025, 1, 1, 0, 0);
        for t in e.upcoming_since(prev).take(20) {
            assert_eq!(Some(t), e.next_since(prev));
            prev = t;
        }
    }

    #[test]
    fn clone_continues_from_the_same_point() {
        let e = expr("*/15 * * * *");
        let mut it = e.upcoming_since(dt(2025, 1, 1, 12, 0));
        it.next();
        it.next();

        let forked = it.clone();
        assert_eq!(it.take(3).collect::<Vec<_>>(), forked.take(3).collect::<Vec<_>>());
    }

    #[test]
    fn upcoming_starts_after_now() {
        let before = Utc::now();
        let first = expr("* * * * *").upcoming().next().unwrap();
        assert!(first > before);
    }
}
