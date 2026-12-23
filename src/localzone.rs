//! The local zone's offset from UTC, std only (no new dependency, and no command run: files are read, nothing else).
//!
//! The zone comes from `TZ` when it is set and non-empty. A leading `:` is dropped; an absolute path is read as a
//! `TZif` file (RFC 8536, v1 to v4); a zone name (`America/Chicago`, `UTC`) is looked up under `$TZDIR`,
//! `/usr/share/zoneinfo` and `/etc/zoneinfo` (NixOS), in that order, and a name with `..` or a leading `/` is never
//! looked up; otherwise `TZ` is parsed as a POSIX TZ string (`CST6CDT,M3.2.0,M11.1.0`). An empty `TZ` is UTC, as in
//! the C library. When `TZ` is unset, the zone is `/etc/localtime`. When nothing can be read or parsed, the offset is
//! 0 (UTC). Files over 1 MiB are refused. The zone is read once per process.

use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

/// Seconds to add to a UTC time `unix_secs` to get the local time.
pub fn offset(unix_secs: i64) -> i64 {
    static ZONE: OnceLock<Option<Zone>> = OnceLock::new();
    ZONE.get_or_init(local_zone)
        .as_ref()
        .map_or(0, |zone| zone.offset(unix_secs))
}

/// The largest zone file read.
const MAX_FILE: u64 = 1 << 20;

/// Where zone names are looked up after `$TZDIR`.
const ZONE_DIRS: [&str; 2] = ["/usr/share/zoneinfo", "/etc/zoneinfo"];

/// A time zone: `TZif` transitions and their local time types, then a POSIX rule for times after the last one.
#[derive(Debug, Clone, PartialEq)]
struct Zone {
    /// Transition times (UTC seconds), ascending, each with an index into `types`.
    transitions: Vec<(i64, usize)>,
    /// Local time types: `(utoff, is_dst)`.
    types: Vec<(i64, bool)>,
    /// The rule after the last transition (a v2+ footer, or a whole POSIX `TZ`).
    rule: Option<Posix>,
}

/// A POSIX TZ string's meaning.
#[derive(Debug, Clone, PartialEq)]
struct Posix {
    /// Standard time's offset east of UTC, in seconds.
    std: i64,
    dst: Option<Dst>,
}

#[derive(Debug, Clone, PartialEq)]
struct Dst {
    /// Daylight time's offset east of UTC, in seconds.
    offset: i64,
    /// When daylight time starts (in standard local time) and ends (in daylight local time).
    start: Rule,
    end: Rule,
}

/// A day of the year and a local time of that day (seconds, may be negative or past 24h).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Rule {
    day: Day,
    time: i64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Day {
    /// `Jn`: 1 to 365, February 29 never counted.
    Julian1(i64),
    /// `n`: 0 to 365, February 29 counted in leap years.
    Julian0(i64),
    /// `Mm.w.d`: day `d` (0 is Sunday) of week `w` (5 is the last) of month `m`.
    Month { month: i64, week: i64, weekday: i64 },
}

impl Zone {
    /// Seconds to add to the UTC time `unix_secs` to get this zone's local time.
    fn offset(&self, unix_secs: i64) -> i64 {
        let Some(&(last, last_type)) = self.transitions.last() else {
            return self
                .rule
                .as_ref()
                .map_or_else(|| self.initial_offset(), |rule| rule.offset(unix_secs));
        };
        if unix_secs >= last {
            if let Some(rule) = &self.rule {
                return rule.offset(unix_secs);
            }
            return self.types.get(last_type).map_or(0, |t| t.0);
        }
        // The number of transitions at or before `unix_secs`.
        let passed = self.transitions.partition_point(|&(at, _)| at <= unix_secs);
        match passed.checked_sub(1).and_then(|i| self.transitions.get(i)) {
            Some(&(_, ty)) => self.types.get(ty).map_or(0, |t| t.0),
            None => self.initial_offset(),
        }
    }

    /// Before the first transition: the first standard-time type, else type 0 (RFC 8536 §3.2), else UTC.
    fn initial_offset(&self) -> i64 {
        self.types
            .iter()
            .find(|t| !t.1)
            .or_else(|| self.types.first())
            .map_or(0, |t| t.0)
    }
}

impl Posix {
    fn offset(&self, unix_secs: i64) -> i64 {
        let Some(dst) = &self.dst else {
            return self.std;
        };
        let year = civil_year(days_of(unix_secs.saturating_add(self.std)));
        // Start is in standard local time, end in daylight local time.
        let start = dst.start.at(year).saturating_sub(self.std);
        let end = dst.end.at(year).saturating_sub(dst.offset);
        let in_dst = if start < end {
            start <= unix_secs && unix_secs < end
        } else {
            // Southern hemisphere: daylight time spans the new year.
            !(end <= unix_secs && unix_secs < start)
        };
        if in_dst { dst.offset } else { self.std }
    }
}

impl Rule {
    /// The local time (seconds since the epoch, as if local were UTC) this rule names in `year`.
    fn at(self, year: i64) -> i64 {
        self.day.of(year).saturating_mul(86_400).saturating_add(self.time)
    }
}

impl Day {
    /// The day (days since 1970-01-01) this names in `year`.
    fn of(self, year: i64) -> i64 {
        let jan1 = days_from_civil(year, 1, 1);
        match self {
            Day::Julian1(n) => jan1 + n - 1 + i64::from(is_leap(year) && n >= 60),
            Day::Julian0(n) => jan1 + n,
            Day::Month { month, week, weekday } => {
                let first = days_from_civil(year, month, 1);
                let next = if month == 12 {
                    days_from_civil(year + 1, 1, 1)
                } else {
                    days_from_civil(year, month + 1, 1)
                };
                // 1970-01-01 was a Thursday (4).
                let first_weekday = (first + 4).rem_euclid(7);
                let mut day = first + (weekday - first_weekday).rem_euclid(7) + (week - 1) * 7;
                while day >= next {
                    day -= 7;
                }
                day
            }
        }
    }
}

/// The host's zone, by `TZ` or `/etc/localtime`.
fn local_zone() -> Option<Zone> {
    match std::env::var("TZ") {
        Ok(tz) if tz.is_empty() => None,
        Ok(tz) => {
            let dirs = std::env::var("TZDIR")
                .ok()
                .filter(|d| !d.is_empty())
                .into_iter()
                .chain(ZONE_DIRS.iter().map(|d| (*d).to_string()))
                .collect::<Vec<_>>();
            from_tz(&tz, &dirs)
        }
        Err(_) => read_tzif(Path::new("/etc/localtime")),
    }
}

/// The zone `TZ` names: an absolute `TZif` path, a zone file under one of `dirs`, or a POSIX TZ string.
fn from_tz(tz: &str, dirs: &[String]) -> Option<Zone> {
    let tz = tz.strip_prefix(':').unwrap_or(tz);
    if tz.starts_with('/') {
        return read_tzif(Path::new(tz));
    }
    if is_zone_name(tz) {
        if let Some(zone) = dirs.iter().find_map(|dir| read_tzif(&Path::new(dir).join(tz))) {
            return Some(zone);
        }
    }
    parse_posix(tz).map(|rule| Zone {
        transitions: Vec::new(),
        types: Vec::new(),
        rule: Some(rule),
    })
}

/// A name that may be looked up under a zone directory.
fn is_zone_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('/') && !name.contains("..") && !name.contains('\0')
}

/// A `TZif` file's zone, or `None` when it is missing, over `MAX_FILE`, or not `TZif`.
fn read_tzif(path: &Path) -> Option<Zone> {
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_FILE {
        return None;
    }
    parse_tzif(&bytes)
}

/// A cursor over a byte slice that fails, rather than panics, past the end.
struct Bytes<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let slice = self.data.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    fn u32(&mut self) -> Option<usize> {
        let b = self.take(4)?;
        usize::try_from(u32::from_be_bytes([b[0], b[1], b[2], b[3]])).ok()
    }

    fn i32(&mut self) -> Option<i64> {
        let b = self.take(4)?;
        Some(i64::from(i32::from_be_bytes([b[0], b[1], b[2], b[3]])))
    }

    fn i64(&mut self) -> Option<i64> {
        let b = self.take(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Some(i64::from_be_bytes(a))
    }
}

/// A `TZif` header's counts.
struct Counts {
    isut: usize,
    isstd: usize,
    leap: usize,
    time: usize,
    types: usize,
    chars: usize,
}

impl Counts {
    /// The data block's length, with `time_size`-byte times.
    fn block_len(&self, time_size: usize) -> Option<usize> {
        let parts = [
            self.time.checked_mul(time_size + 1)?,
            self.types.checked_mul(6)?,
            self.chars,
            self.leap.checked_mul(time_size + 4)?,
            self.isstd,
            self.isut,
        ];
        parts.iter().try_fold(0usize, |sum, part| sum.checked_add(*part))
    }
}

/// Parse a `TZif` file (RFC 8536): the 64-bit block and footer of v2+, else the v1 block.
fn parse_tzif(bytes: &[u8]) -> Option<Zone> {
    let mut b = Bytes { data: bytes, pos: 0 };
    let (version, counts) = header(&mut b)?;
    if version == 0 {
        return block(&mut b, &counts, 4);
    }
    b.take(counts.block_len(4)?)?;
    let (_, counts) = header(&mut b)?;
    let mut zone = block(&mut b, &counts, 8)?;
    zone.rule = footer(&mut b);
    Some(zone)
}

/// A header: the version (0 for v1, else the version byte) and the counts.
fn header(b: &mut Bytes<'_>) -> Option<(u8, Counts)> {
    if b.take(4)? != b"TZif" {
        return None;
    }
    let version = b.take(1)?[0];
    if version != 0 && !version.is_ascii_digit() {
        return None;
    }
    b.take(15)?;
    let counts = Counts {
        isut: b.u32()?,
        isstd: b.u32()?,
        leap: b.u32()?,
        time: b.u32()?,
        types: b.u32()?,
        chars: b.u32()?,
    };
    Some((version, counts))
}

/// A data block: transitions and local time types (leap seconds and indicators are skipped).
fn block(b: &mut Bytes<'_>, counts: &Counts, time_size: usize) -> Option<Zone> {
    // Check the whole block is there before allocating by its counts.
    let len = counts.block_len(time_size)?;
    if b.data.len().saturating_sub(b.pos) < len || counts.types == 0 {
        return None;
    }
    let mut times = Vec::with_capacity(counts.time);
    for _ in 0..counts.time {
        times.push(if time_size == 8 { b.i64()? } else { b.i32()? });
    }
    let indices = b.take(counts.time)?;
    let mut types = Vec::with_capacity(counts.types);
    for _ in 0..counts.types {
        let utoff = b.i32()?;
        let flags = b.take(2)?;
        types.push((utoff, flags[0] != 0));
    }
    b.take(counts.chars)?;
    b.take(counts.leap.checked_mul(time_size + 4)?)?;
    b.take(counts.isstd)?;
    b.take(counts.isut)?;
    let mut transitions = Vec::with_capacity(counts.time);
    for (&at, &index) in times.iter().zip(indices) {
        let index = usize::from(index);
        if index >= types.len() || transitions.last().is_some_and(|&(prev, _)| at <= prev) {
            return None;
        }
        transitions.push((at, index));
    }
    Some(Zone {
        transitions,
        types,
        rule: None,
    })
}

/// A v2+ footer: `\n`, a POSIX TZ string, `\n`. Empty or unparsable is no rule.
fn footer(b: &mut Bytes<'_>) -> Option<Posix> {
    let rest = b.data.get(b.pos..)?;
    let rest = rest.strip_prefix(b"\n")?;
    let end = rest.iter().position(|&c| c == b'\n')?;
    let text = std::str::from_utf8(rest.get(..end)?).ok()?;
    parse_posix(text)
}

/// Parse a POSIX TZ string (with RFC 8536's extension: rule times from -167h to 167h).
fn parse_posix(text: &str) -> Option<Posix> {
    let mut p = Parser {
        s: text.as_bytes(),
        pos: 0,
    };
    p.name()?;
    let std = -p.offset(24)?;
    if p.done() {
        return Some(Posix { std, dst: None });
    }
    p.name()?;
    let dst_offset = if matches!(p.peek(), Some(b'+' | b'-' | b'0'..=b'9')) {
        -p.offset(24)?
    } else {
        std + 3600
    };
    let (start, end) = if p.done() {
        (
            Rule {
                day: Day::Month {
                    month: 3,
                    week: 2,
                    weekday: 0,
                },
                time: 7200,
            },
            Rule {
                day: Day::Month {
                    month: 11,
                    week: 1,
                    weekday: 0,
                },
                time: 7200,
            },
        )
    } else {
        p.expect(b',')?;
        let start = p.rule()?;
        p.expect(b',')?;
        let end = p.rule()?;
        (start, end)
    };
    p.done().then_some(Posix {
        std,
        dst: Some(Dst {
            offset: dst_offset,
            start,
            end,
        }),
    })
}

struct Parser<'a> {
    s: &'a [u8],
    pos: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.pos).copied()
    }

    fn done(&self) -> bool {
        self.pos >= self.s.len()
    }

    fn expect(&mut self, c: u8) -> Option<()> {
        (self.peek()? == c).then(|| self.pos += 1)
    }

    /// A zone abbreviation: three or more letters, or `<...>` of signs, digits and letters.
    fn name(&mut self) -> Option<()> {
        if self.peek()? == b'<' {
            self.pos += 1;
            let start = self.pos;
            while self.peek()?.is_ascii_alphanumeric() || matches!(self.peek()?, b'+' | b'-') {
                self.pos += 1;
            }
            let len = self.pos - start;
            self.expect(b'>')?;
            return (len >= 3).then_some(());
        }
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.pos += 1;
        }
        (self.pos - start >= 3).then_some(())
    }

    /// An unsigned decimal of at most `max_digits` digits.
    fn number(&mut self, max_digits: usize) -> Option<i64> {
        let start = self.pos;
        let mut value = 0i64;
        while let Some(c) = self.peek().filter(u8::is_ascii_digit) {
            if self.pos - start >= max_digits {
                return None;
            }
            value = value * 10 + i64::from(c - b'0');
            self.pos += 1;
        }
        (self.pos > start).then_some(value)
    }

    /// `[+-]hh[:mm[:ss]]` in seconds, POSIX sign (positive is west), hours at most `max_hours`.
    fn offset(&mut self, max_hours: i64) -> Option<i64> {
        let sign = match self.peek()? {
            b'-' => {
                self.pos += 1;
                -1
            }
            b'+' => {
                self.pos += 1;
                1
            }
            _ => 1,
        };
        let hours = self.number(3)?;
        if hours > max_hours {
            return None;
        }
        let mut secs = hours * 3600;
        for unit in [60, 1] {
            if self.peek() != Some(b':') {
                break;
            }
            self.pos += 1;
            let part = self.number(2)?;
            if part > 59 {
                return None;
            }
            secs += part * unit;
        }
        Some(sign * secs)
    }

    /// `Jn`, `n` or `Mm.w.d`, then an optional `/time` (default 02:00).
    fn rule(&mut self) -> Option<Rule> {
        let day = match self.peek()? {
            b'J' => {
                self.pos += 1;
                let n = self.number(3)?;
                (1..=365).contains(&n).then_some(Day::Julian1(n))?
            }
            b'M' => {
                self.pos += 1;
                let month = self.number(2)?;
                self.expect(b'.')?;
                let week = self.number(1)?;
                self.expect(b'.')?;
                let weekday = self.number(1)?;
                ((1..=12).contains(&month) && (1..=5).contains(&week) && weekday <= 6)
                    .then_some(Day::Month { month, week, weekday })?
            }
            _ => {
                let n = self.number(3)?;
                (n <= 365).then_some(Day::Julian0(n))?
            }
        };
        let time = if self.peek() == Some(b'/') {
            self.pos += 1;
            // A rule time's sign is the plain one (negative is before midnight).
            self.offset(167)?
        } else {
            7200
        };
        Some(Rule { day, time })
    }
}

fn days_of(unix_secs: i64) -> i64 {
    unix_secs.div_euclid(86_400)
}

fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

// Howard Hinnant's `days_from_civil` and `civil_from_days` (http://howardhinnant.github.io/date_algorithms.html),
// as in `date`; only the year is needed back.

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year.rem_euclid(400);
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_year(days: i64) -> i64 {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    yoe + era * 400 + i64::from(mp >= 10)
}

#[cfg(test)]
mod tests {
    use super::{Zone, days_from_civil, from_tz, parse_posix, parse_tzif};

    const H: i64 = 3600;

    /// Seconds since the epoch of a UTC date and hour.
    fn utc(year: i64, month: i64, day: i64, hour: i64) -> i64 {
        days_from_civil(year, month, day) * 86_400 + hour * H
    }

    fn posix(tz: &str) -> Zone {
        from_tz(tz, &[]).unwrap_or_else(|| panic!("{tz} should parse"))
    }

    #[test]
    fn fixed_posix_offsets() {
        assert_eq!(posix("UTC0").offset(utc(2027, 7, 1, 0)), 0);
        assert_eq!(posix(":UTC0").offset(utc(2027, 7, 1, 0)), 0);
        assert_eq!(posix("JST-9").offset(utc(2027, 1, 1, 0)), 9 * H);
        assert_eq!(posix("<+0530>-5:30").offset(utc(2027, 1, 1, 0)), 5 * H + 1800);
        assert_eq!(posix("<-03>3").offset(utc(2027, 1, 1, 0)), -3 * H);
        assert_eq!(posix("XXX+1:02:03").offset(0), -(H + 123));
    }

    #[test]
    fn northern_rule_and_its_transitions() {
        let chicago = posix("CST6CDT,M3.2.0,M11.1.0");
        assert_eq!(chicago.offset(utc(2027, 1, 15, 12)), -6 * H);
        assert_eq!(chicago.offset(utc(2027, 7, 15, 12)), -5 * H);
        // 2027-03-14 02:00 CST is 08:00 UTC; 2027-11-07 02:00 CDT is 07:00 UTC.
        let start = utc(2027, 3, 14, 8);
        let end = utc(2027, 11, 7, 7);
        assert_eq!(chicago.offset(start - 1), -6 * H);
        assert_eq!(chicago.offset(start), -5 * H);
        assert_eq!(chicago.offset(end - 1), -5 * H);
        assert_eq!(chicago.offset(end), -6 * H);
        // No rule: the default (the same in 2027), and the DST name's default offset.
        assert_eq!(posix("EST5EDT").offset(utc(2027, 7, 1, 0)), -4 * H);
        assert_eq!(posix("EST5EDT").offset(utc(2027, 3, 14, 7) - 1), -5 * H);
        assert_eq!(posix("EST5EDT").offset(utc(2027, 3, 14, 7)), -4 * H);
    }

    #[test]
    fn southern_rule() {
        let sydney = posix("AEST-10AEDT,M10.1.0,M4.1.0/3");
        assert_eq!(sydney.offset(utc(2027, 1, 15, 0)), 11 * H);
        assert_eq!(sydney.offset(utc(2027, 7, 15, 0)), 10 * H);
        assert_eq!(sydney.offset(utc(2027, 12, 31, 20)), 11 * H);
        // 2027-04-04 03:00 AEDT is 2027-04-03 16:00 UTC; 2027-10-03 02:00 AEST is 2027-10-02 16:00 UTC.
        assert_eq!(sydney.offset(utc(2027, 4, 3, 16) - 1), 11 * H);
        assert_eq!(sydney.offset(utc(2027, 4, 3, 16)), 10 * H);
        assert_eq!(sydney.offset(utc(2027, 10, 2, 16) - 1), 10 * H);
        assert_eq!(sydney.offset(utc(2027, 10, 2, 16)), 11 * H);
    }

    #[test]
    fn julian_day_forms() {
        // J60 is March 1 in every year; 59 (zero-based) is February 29 in a leap year, March 1 otherwise.
        let j = posix("AAA0BBB,J60/0,J300/0");
        assert_eq!(j.offset(utc(2028, 2, 29, 23)), 0);
        assert_eq!(j.offset(utc(2028, 3, 1, 0)), H);
        let n = posix("AAA0BBB,59/0,300/0");
        assert_eq!(n.offset(utc(2028, 2, 28, 23)), 0);
        assert_eq!(n.offset(utc(2028, 2, 29, 0)), H);
        assert_eq!(n.offset(utc(2027, 2, 28, 23)), 0);
        assert_eq!(n.offset(utc(2027, 3, 1, 0)), H);
        // Extended times: -1h is 23:00 the day before; 167h is a week less an hour later.
        let ext = posix("AAA0BBB,J60/-1,J300/167");
        assert_eq!(ext.offset(utc(2027, 2, 28, 23)), H);
        assert_eq!(ext.offset(utc(2027, 2, 28, 22)), 0);
    }

    #[test]
    fn garbage_is_none() {
        for bad in [
            "",
            "U",
            "UTC",
            "GMT",
            "America/Chicago",
            "../etc/passwd",
            "CST",
            "CST6CDT,",
            "CST6CDT,M3.2.0",
            "CST6CDT,M13.2.0,M11.1.0",
            "CST6CDT,M3.6.0,M11.1.0",
            "CST6CDT,M3.2.7,M11.1.0",
            "CST6CDT,J0,J365",
            "CST6CDT,366,1",
            "CST99",
            "CST6:60",
            "<+05",
            "<>5",
            "CST6 ",
            "CST6CDT,M3.2.0/168,M11.1.0",
            "\u{e9}\u{e9}\u{e9}1",
        ] {
            assert_eq!(parse_posix(bad), None, "{bad:?}");
        }
        assert_eq!(from_tz("America/Chicago", &[]), None);
        assert_eq!(from_tz("UTC", &[]).map_or(0, |z| z.offset(0)), 0);
        assert_eq!(from_tz("/nonexistent/zone", &[]), None);
    }

    /// A v2 `TZif` file: a v1 block of one type and no transitions, then a 64-bit block, then `footer`.
    fn tzif(transitions: &[(i64, u8)], types: &[(i32, bool)], footer: &str) -> Vec<u8> {
        let header = |time: usize, typecnt: usize, chars: usize| {
            let mut h = b"TZif2".to_vec();
            h.extend([0u8; 15]);
            for count in [0, 0, 0, time, typecnt, chars] {
                h.extend(u32::try_from(count).unwrap().to_be_bytes());
            }
            h
        };
        let mut out = header(0, 1, 4);
        out.extend(0i32.to_be_bytes());
        out.extend([0, 0]);
        out.extend(b"UTC\0");
        out.extend(header(transitions.len(), types.len(), 4));
        for (at, _) in transitions {
            out.extend(at.to_be_bytes());
        }
        out.extend(transitions.iter().map(|t| t.1));
        for (utoff, dst) in types {
            out.extend(utoff.to_be_bytes());
            out.extend([u8::from(*dst), 0]);
        }
        out.extend(b"ABC\0");
        out.push(b'\n');
        out.extend(footer.as_bytes());
        out.push(b'\n');
        out
    }

    fn chicago_tzif(footer: &str) -> Vec<u8> {
        // Types: 0 CDT, 1 CST (type 0 is DST, so "before the first" must pick CST).
        tzif(
            &[(utc(2007, 3, 11, 8), 0), (utc(2007, 11, 4, 7), 1)],
            &[(-5 * 3600, true), (-6 * 3600, false)],
            footer,
        )
    }

    #[test]
    fn tzif_transitions_and_footer() {
        let zone = parse_tzif(&chicago_tzif("CST6CDT,M3.2.0,M11.1.0")).unwrap();
        assert_eq!(
            zone.offset(utc(2000, 7, 1, 0)),
            -6 * H,
            "before the first: the first standard type"
        );
        assert_eq!(zone.offset(utc(2007, 3, 11, 8) - 1), -6 * H);
        assert_eq!(zone.offset(utc(2007, 3, 11, 8)), -5 * H);
        assert_eq!(zone.offset(utc(2007, 7, 1, 0)), -5 * H);
        assert_eq!(zone.offset(utc(2007, 11, 4, 7)), -6 * H);
        // After the last transition, the footer: daylight time in July 2027.
        assert_eq!(zone.offset(utc(2027, 7, 1, 0)), -5 * H);
        assert_eq!(zone.offset(utc(2027, 1, 1, 0)), -6 * H);
    }

    #[test]
    fn tzif_without_footer_keeps_the_last_type() {
        let zone = parse_tzif(&chicago_tzif("")).unwrap();
        assert_eq!(zone.offset(utc(2027, 7, 1, 0)), -6 * H);
        let fixed = parse_tzif(&tzif(&[], &[(3600, false)], "")).unwrap();
        assert_eq!(fixed.offset(0), H);
    }

    #[test]
    fn tzif_v1() {
        let mut v1 = b"TZif\0".to_vec();
        v1.extend([0u8; 15]);
        for count in [0u32, 0, 0, 1, 2, 4] {
            v1.extend(count.to_be_bytes());
        }
        v1.extend(1000i32.to_be_bytes());
        v1.push(1);
        v1.extend(0i32.to_be_bytes());
        v1.extend([0, 0]);
        v1.extend(7200i32.to_be_bytes());
        v1.extend([0, 4]);
        v1.extend(b"A\0B\0");
        let zone = parse_tzif(&v1).unwrap();
        assert_eq!(zone.offset(999), 0);
        assert_eq!(zone.offset(1000), 2 * H);
    }

    #[test]
    fn broken_tzif_is_none() {
        let good = chicago_tzif("CST6CDT,M3.2.0,M11.1.0");
        // Truncated anywhere inside the data, it is refused; within the footer, the footer is lost.
        for len in 0..good.len() - "\nCST6CDT,M3.2.0,M11.1.0\n".len() {
            assert_eq!(parse_tzif(&good[..len]), None, "truncated at {len}");
        }
        for len in 0..good.len() {
            let _ = parse_tzif(&good[..len]);
        }
        assert_eq!(
            parse_tzif(b"not a zone file at all, but long enough to have a header"),
            None
        );
        // Absurd counts allocate nothing and are refused.
        let mut absurd = good.clone();
        absurd[32..36].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(parse_tzif(&absurd), None);
        // A type index out of range.
        let bad_index = tzif(&[(0, 5)], &[(0, false)], "");
        assert_eq!(parse_tzif(&bad_index), None);
        // No types.
        assert_eq!(parse_tzif(&tzif(&[], &[], "")), None);
    }

    #[test]
    fn host_zone_files_when_present() {
        let dirs = ["/usr/share/zoneinfo".to_string(), "/etc/zoneinfo".to_string()];
        if let Some(zone) = from_tz("America/Chicago", &dirs) {
            assert_eq!(zone.offset(utc(2027, 1, 15, 12)), -6 * H);
            assert_eq!(zone.offset(utc(2027, 7, 15, 12)), -5 * H);
            assert_eq!(zone.offset(utc(2027, 3, 14, 8)), -5 * H);
            assert_eq!(zone.offset(utc(2027, 3, 14, 8) - 1), -6 * H);
        }
        if let Some(zone) = from_tz("UTC", &dirs) {
            assert_eq!(zone.offset(utc(2027, 7, 1, 0)), 0);
        }
        assert_eq!(from_tz("../zoneinfo/UTC", &dirs), None);
    }
}
