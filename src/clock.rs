//! Time: now, civil dates and the times that logs carry.

use std::sync::{LazyLock, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use regex::Regex;

#[cfg(test)]
thread_local! {
    /// How many seconds later it is for a test.
    pub static LATER: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}

fn later() -> f64 {
    #[cfg(test)]
    return LATER.get();
    #[cfg(not(test))]
    0.0
}

/// Seconds since 1970.
pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_secs_f64() + later()
}

/// Seconds since this program started, whatever happens to the computer's clock. `Instant` stands still while the computer
/// sleeps, and what was known before a night would pass for fresh.
pub fn mono() -> f64 {
    static START: OnceLock<f64> = OnceLock::new();
    #[cfg(target_os = "linux")]
    const CLOCK: libc::clockid_t = libc::CLOCK_BOOTTIME;
    #[cfg(not(target_os = "linux"))]
    const CLOCK: libc::clockid_t = libc::CLOCK_MONOTONIC;
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: fills in the struct it gets.
    unsafe { libc::clock_gettime(CLOCK, &mut t) };
    let now = t.tv_sec as f64 + t.tv_nsec as f64 / 1e9;
    now - START.get_or_init(|| now) + later()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Civil {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

fn tm(t: i64) -> libc::tm {
    let mut out = unsafe { std::mem::zeroed::<libc::tm>() };
    let t = t as _;
    // SAFETY: both pointers are to locals that outlive the call.
    unsafe { libc::localtime_r(&t, &mut out) };
    out
}

/// The time on the user's clock.
pub fn local(t: i64) -> Civil {
    let t = tm(t);
    Civil {
        year: t.tm_year as i64 + 1900,
        month: t.tm_mon as u32 + 1,
        day: t.tm_mday as u32,
        hour: t.tm_hour as u32,
        minute: t.tm_min as u32,
        second: t.tm_sec as u32,
    }
}

/// Seconds that the user's clock is ahead of UTC.
pub fn offset(t: i64) -> i64 {
    tm(t).tm_gmtoff
}

/// When the user's day began.
pub fn midnight(t: i64) -> i64 {
    let mut day = tm(t);
    (day.tm_hour, day.tm_min, day.tm_sec, day.tm_isdst) = (0, 0, 0, -1);
    // SAFETY: a valid tm from localtime_r.
    unsafe { libc::mktime(&mut day) as i64 }
}

/// Days since 1970 of a civil date (Howard Hinnant's algorithm).
fn days(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

pub fn utc(t: i64) -> Civil {
    let z = t.div_euclid(86400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let rest = t.rem_euclid(86400);
    Civil {
        year: yoe + era * 400 + i64::from(month <= 2),
        month: month as u32,
        day: (doy - (153 * mp + 2) / 5 + 1) as u32,
        hour: (rest / 3600) as u32,
        minute: (rest / 60 % 60) as u32,
        second: (rest % 60) as u32,
    }
}

/// `2026-12-27T18:15:00`, as the logs write it.
pub fn stamp_of(t: i64) -> String {
    let c = utc(t);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", c.year, c.month, c.day, c.hour, c.minute, c.second)
}

/// Whether a text is a time as the logs write it.
pub fn is_stamp(text: &str) -> bool {
    static STAMP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])T([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9]").unwrap()
    });
    STAMP.is_match(text)
}

/// Seconds since 1970 of a time that `is_stamp`; 0 for anything else, like the 31st of a short month.
pub fn moment(ts: &str) -> i64 {
    if !is_stamp(ts) {
        return 0;
    }
    let n = |from: usize, to: usize| ts[from..to].parse::<i64>().unwrap_or(0);
    let t = days(n(0, 4), n(5, 7), n(8, 10)) * 86400 + n(11, 13) * 3600 + n(14, 16) * 60 + n(17, 19);
    if utc(t).day as i64 == n(8, 10) { t } else { 0 }
}

/// A time from a log by a clock that is so many seconds behind the one that wrote it.
pub fn moved(ts: &str, ahead: i64) -> String {
    match moment(ts) {
        0 => ts.into(),
        t => stamp_of(t.saturating_sub(ahead)),
    }
}

/// Whole seconds since a time from a log; 0 without one.
pub fn seconds_since(ts: Option<&str>) -> i64 {
    ts.map_or(0, |ts| ((now() - moment(ts) as f64) as i64).max(0))
}

/// The quarter of an hour of a time from a log, as text that sorts. Every time zone's midnight begins one.
pub fn quarter(ts: &str) -> String {
    let minute = ts[14..16].parse::<u32>().unwrap_or(0) / 15 * 15;
    format!("{}{minute:02}", &ts[..14])
}

/// `18:15` on the user's clock.
pub fn hour_minute(t: i64) -> String {
    let c = local(t);
    format!("{:02}:{:02}", c.hour, c.minute)
}

/// `18:15:07` on the user's clock.
pub fn wall() -> String {
    let c = local(now() as i64);
    format!("{:02}:{:02}:{:02}", c.hour, c.minute, c.second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_become_times_and_back() {
        assert_eq!(moment("1970-01-02T00:00:01.000Z"), 86401);
        assert_eq!(moment("2024-02-29T12:00:00Z"), 1_709_208_000);
        assert_eq!(moment("2025-02-29T12:00:00Z"), 0);
        for wrong in ("9999|2026-13-01T00:00:00Z|2026-01-01 00:00:00||2026-01-01T24:00:00Z").split('|') {
            assert!(!is_stamp(wrong), "{wrong}");
        }
        for t in (0..4_000_000_000).step_by(86_399 * 7) {
            assert_eq!(moment(&stamp_of(t)), t);
        }
    }

    #[test]
    fn quarters() {
        for (clock, expected) in [("18:14:59", "18:00"), ("18:15:00", "18:15"), ("23:59:59", "23:45")] {
            assert_eq!(quarter(&format!("2026-12-27T{clock}")), format!("2026-12-27T{expected}"));
        }
    }

    #[test]
    fn midnight_is_on_the_users_clock() {
        let now = 1_790_000_000;
        let start = local(midnight(now));
        assert_eq!((start.hour, start.minute, start.second, start.day), (0, 0, 0, local(now).day));
    }
}
