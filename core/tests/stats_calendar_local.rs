//! The device's calendar (`stats::StatsCalendarLocal`, the `local-calendar` feature): its days and hours are those of the machine's time zone, through daylight-saving changes.

use chrono::{Datelike, Offset, TimeZone, Timelike};
use shuhari_core::stats::{StatsCalendar, StatsCalendarLocal};

const DAY_MS: i64 = 86_400_000;
const HOUR_MS: i64 = 3_600_000;

#[test]
fn today_is_the_local_date_now() {
    let now = chrono::Local::now();
    let day = StatsCalendarLocal.day(now.timestamp_millis());
    let date = chrono::NaiveDate::default() + chrono::TimeDelta::days(i64::from(day));
    // Read again, so that a run across midnight compares the same date.
    let after = chrono::Local::now();
    assert!(
        date == now.date_naive() || date == after.date_naive(),
        "day {day} is {date}, not {}",
        now.date_naive()
    );
    assert_eq!(
        StatsCalendarLocal.hour(now.timestamp_millis()),
        now.hour() as u8
    );
}

/// Every hour of two years, any daylight-saving change of the machine's zone among them: the day and hour are the UTC moment moved by the zone's offset at that moment, worked out apart from the calendar's own reading of the local date.
#[test]
fn days_and_hours_follow_the_zone_s_offset_at_each_moment() {
    let start_ms = chrono::Utc
        .with_ymd_and_hms(2025, 1, 1, 0, 30, 0)
        .unwrap()
        .timestamp_millis();
    let mut offsets = std::collections::BTreeSet::new();
    for step in 0..(2 * 366 * 24) {
        let time_ms = start_ms + step * HOUR_MS;
        let utc = chrono::DateTime::from_timestamp_millis(time_ms)
            .unwrap()
            .naive_utc();
        let offset_ms = i64::from(
            chrono::Local
                .offset_from_utc_datetime(&utc)
                .fix()
                .local_minus_utc(),
        ) * 1_000;
        offsets.insert(offset_ms);
        let local_ms = time_ms + offset_ms;
        assert_eq!(
            i64::from(StatsCalendarLocal.day(time_ms)),
            local_ms.div_euclid(DAY_MS),
            "{utc}"
        );
        assert_eq!(
            i64::from(StatsCalendarLocal.hour(time_ms)),
            local_ms.rem_euclid(DAY_MS) / HOUR_MS,
            "{utc}"
        );
    }
    // Which zone the machine is in decides whether a change was crossed; either way every moment agreed.
    eprintln!("offsets seen: {offsets:?}");
}

#[test]
fn a_day_s_number_is_its_date_s() {
    let time = chrono::Local
        .with_ymd_and_hms(2026, 3, 29, 12, 0, 0)
        .single()
        .unwrap();
    let day = StatsCalendarLocal.day(time.timestamp_millis());
    let date = chrono::NaiveDate::default() + chrono::TimeDelta::days(i64::from(day));
    assert_eq!((date.year(), date.month(), date.day()), (2026, 3, 29));
}
