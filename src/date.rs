//! Calendar dates (`YYYY-MM-DD`) and today's date on this host, for facts that carry dates (`tasks/1`'s
//! `surface_on`: `docs/concepts/repository-facts.md` §5).
//!
//! "Today" is the host's local date: the UTC time shifted by the local zone's offset (`localzone`). Built with the
//! `test-hooks` feature (tests only, never a package), `GROVE_TEST_TODAY=YYYY-MM-DD` pins it, so transcripts with
//! dates do not age.

use std::fmt;
use std::time::SystemTime;

/// A day of the proleptic Gregorian calendar, as days since 1970-01-01 (negative before).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date(pub i64);

impl Date {
    /// Exactly `YYYY-MM-DD`, a real day; else `None`.
    pub fn parse(text: &str) -> Option<Date> {
        let b = text.as_bytes();
        if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
            return None;
        }
        let num = |range: std::ops::Range<usize>| -> Option<i64> {
            let digits = text.get(range)?;
            digits
                .bytes()
                .all(|c| c.is_ascii_digit())
                .then(|| digits.parse().ok())?
        };
        let (year, month, day) = (num(0..4)?, num(5..7)?, num(8..10)?);
        if !(1..=12).contains(&month) || day == 0 {
            return None;
        }
        let date = Date(days_from_civil(year, month, day));
        (date.civil() == (year, month, day)).then_some(date)
    }

    /// The date `secs` seconds after the epoch falls on.
    pub fn of_unix(secs: i64) -> Date {
        Date(secs.div_euclid(86_400))
    }

    /// `(year, month, day)`.
    pub fn civil(self) -> (i64, i64, i64) {
        civil_from_days(self.0)
    }

    /// Days from `self` to `later` (negative when `later` is earlier).
    pub fn days_until(self, later: Date) -> i64 {
        later.0 - self.0
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (y, m, d) = self.civil();
        write!(f, "{y:04}-{m:02}-{d:02}")
    }
}

impl serde::Serialize for Date {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// Today on this host, as of `now`: the local date (`GROVE_TEST_TODAY` with the `test-hooks` feature).
pub fn today(now: SystemTime) -> Date {
    #[cfg(feature = "test-hooks")]
    if let Some(date) = std::env::var("GROVE_TEST_TODAY")
        .ok()
        .and_then(|d| Date::parse(&d))
    {
        return date;
    }
    let secs = match now.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_secs()).unwrap_or(i64::MAX / 2),
        Err(e) => -i64::try_from(e.duration().as_secs()).unwrap_or(i64::MAX / 2),
    };
    Date::of_unix(secs + crate::localzone::offset(secs))
}

// Howard Hinnant's `days_from_civil` and `civil_from_days` (http://howardhinnant.github.io/date_algorithms.html),
// signed, for any date.

pub(crate) fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year.rem_euclid(400);
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::Date;

    #[test]
    fn parses_real_days_only() {
        assert_eq!(Date::parse("1970-01-01"), Some(Date(0)));
        assert_eq!(
            Date::parse("2027-01-04").map(|d| d.to_string()),
            Some("2027-01-04".into())
        );
        assert_eq!(
            Date::parse("2028-02-29").map(|d| d.to_string()),
            Some("2028-02-29".into())
        );
        for bad in [
            "2027-02-29",
            "2027-13-01",
            "2027-00-10",
            "2027-1-04",
            "2027-01-04T00",
            "",
            "abcd-ef-gh",
        ] {
            assert_eq!(Date::parse(bad), None, "{bad}");
        }
        assert_eq!(Date::parse("1969-12-31"), Some(Date(-1)));
    }

    #[test]
    fn counts_days() {
        let a = Date::parse("2026-12-30").unwrap();
        let b = Date::parse("2027-01-04").unwrap();
        assert_eq!(a.days_until(b), 5);
        assert_eq!(Date::of_unix(-1), Date(-1));
        assert_eq!(Date::of_unix(86_399), Date(0));
    }
}
