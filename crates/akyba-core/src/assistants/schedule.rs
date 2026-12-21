//! When an assistant speaks on its own: the digest, the daily status and its tasks, from
//! Automations' schedules. Not with Automations' missed runs, on purpose: a digest whose hour passed
//! while the Mac slept is sent when it wakes, one digest for the whole gap; a status or task more
//! than three hours late is skipped and said in the thread, since a morning status at four in the
//! afternoon helps nobody.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};

use crate::agents::routines::Schedule;

/// How late a status or task may run.
pub const LATEST: i64 = 3 * 3600;

/// When each of an assistant's schedules was last looked at (`clock.json`), Unix seconds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clock {
    #[serde(default)]
    pub digest: i64,
    #[serde(default)]
    pub status: i64,
    #[serde(default)]
    pub tasks: BTreeMap<String, i64>,
    /// When each source last notified at once.
    #[serde(default)]
    pub urgent: super::watch::Urgent,
    /// How many items rules kept out since the last digest.
    #[serde(default)]
    pub muted: usize,
    /// When it last brought what had to wait, for an assistant without a digest.
    #[serde(default)]
    pub caught_up: i64,
}

/// What a schedule's look at `now` came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    Nothing,
    /// Run it, for its time.
    Run(i64),
    /// Its time passed too long ago.
    Skipped(i64),
}

/// The times of `schedule` after `since` up to `now`. The first look (`since` 0) only starts
/// the clock.
fn passed<Tz: TimeZone>(schedule: &Schedule, since: i64, now: &DateTime<Tz>) -> Vec<i64> {
    if since == 0 {
        return Vec::new();
    }
    let Some(since) = now.timezone().timestamp_opt(since, 0).single() else { return Vec::new() };
    schedule.times(&since, now).into_iter().map(|time| time.timestamp()).collect()
}

/// When `schedule` next comes after `now` (Unix seconds), on this Mac's clock.
#[must_use]
pub fn next(schedule: &Schedule, now: i64) -> Option<i64> {
    chrono::Local.timestamp_opt(now, 0).single().and_then(|now| schedule.next(&now)).map(|at| at.timestamp())
}

/// Whether the digest is due: any of its times since the last look, however long ago (one digest
/// covers the gap).
pub fn digest<Tz: TimeZone>(schedule: &Schedule, last: &mut i64, now: &DateTime<Tz>) -> Due {
    let times = passed(schedule, *last, now);
    *last = now.timestamp();
    times.last().map_or(Due::Nothing, |time| Due::Run(*time))
}

/// Whether a status or task is due: its latest time since the last look, unless that's more than
/// [`LATEST`] ago.
pub fn once<Tz: TimeZone>(schedule: &Schedule, last: &mut i64, now: &DateTime<Tz>) -> Due {
    let times = passed(schedule, *last, now);
    *last = now.timestamp();
    match times.last() {
        None => Due::Nothing,
        Some(time) if now.timestamp() - time > LATEST => Due::Skipped(*time),
        Some(time) => Due::Run(*time),
    }
}

/// Whether `now` is in quiet hours `[from, to]` (`["22:00", "07:00"]` crosses midnight).
#[must_use]
pub fn is_quiet<Tz: TimeZone>(quiet: Option<&[String; 2]>, now: &DateTime<Tz>) -> bool {
    let Some([from, to]) = quiet else { return false };
    let read = |time: &str| NaiveTime::parse_from_str(time, "%H:%M").ok();
    let (Some(from), Some(to)) = (read(from), read(to)) else { return false };
    let time = now.time();
    if from <= to { time >= from && time < to } else { time >= from || time < to }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::routines::Day;
    use chrono::FixedOffset;

    fn at(day: u32, hour: u32, minute: u32) -> DateTime<FixedOffset> {
        // Made-up dates in December 2026, an hour east of UTC, so the zone is never taken for UTC.
        FixedOffset::east_opt(3600)
            .and_then(|zone| zone.with_ymd_and_hms(2026, 12, day, hour, minute, 0).single())
            .expect("a time")
    }

    fn hourly() -> Schedule {
        Schedule { days: Day::ALL.to_vec(), at: "08:00".into(), every: Some(1), until: Some("18:00".into()) }
    }

    #[test]
    fn a_digest_missed_while_asleep_is_sent_once_on_waking() {
        let mut last = 0;
        assert_eq!(digest(&hourly(), &mut last, &at(14, 7, 0)), Due::Nothing, "the first look starts the clock");
        assert_eq!(digest(&hourly(), &mut last, &at(14, 7, 59)), Due::Nothing);
        assert_eq!(digest(&hourly(), &mut last, &at(14, 8, 0)), Due::Run(at(14, 8, 0).timestamp()));
        assert_eq!(digest(&hourly(), &mut last, &at(14, 8, 1)), Due::Nothing, "once per time");
        // Asleep from 08:01 to 13:30: one digest, for the last time passed.
        assert_eq!(digest(&hourly(), &mut last, &at(14, 13, 30)), Due::Run(at(14, 13, 0).timestamp()));
        assert_eq!(digest(&hourly(), &mut last, &at(14, 13, 31)), Due::Nothing);
    }

    #[test]
    fn a_status_more_than_three_hours_late_is_skipped() {
        let morning = Schedule::daily("09:00");
        let mut last = at(14, 8, 0).timestamp();
        assert_eq!(
            once(&morning, &mut last, &at(14, 11, 59)),
            Due::Run(at(14, 9, 0).timestamp()),
            "late, still worth it"
        );
        let mut last = at(15, 8, 0).timestamp();
        assert_eq!(once(&morning, &mut last, &at(15, 16, 0)), Due::Skipped(at(15, 9, 0).timestamp()));
        assert_eq!(once(&morning, &mut last, &at(15, 16, 1)), Due::Nothing, "said once");
    }

    #[test]
    fn quiet_hours_may_cross_midnight() {
        let night = ["22:00".to_owned(), "07:00".to_owned()];
        assert!(is_quiet(Some(&night), &at(14, 23, 0)));
        assert!(is_quiet(Some(&night), &at(14, 6, 59)));
        assert!(!is_quiet(Some(&night), &at(14, 7, 0)));
        let lunch = ["12:00".to_owned(), "13:00".to_owned()];
        assert!(is_quiet(Some(&lunch), &at(14, 12, 30)) && !is_quiet(Some(&lunch), &at(14, 13, 30)));
        assert!(!is_quiet(None, &at(14, 23, 0)));
    }
}
