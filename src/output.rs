//! Rendering: human tables and the `grove/1` JSON envelope.
//!
//! - Human: columns padded by character count and separated by two spaces, no trailing whitespace, `~` for the
//!   home directory, and a summary line. G0 prints no color.
//! - JSON: pretty-printed, `{"schema": "grove/1", "command": ...}` first. Absolute paths.

use std::time::{Duration, SystemTime};

use serde::Serialize;

use crate::error::Error;

pub const SCHEMA: &str = "grove/1";

static STDOUT_CLOSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Write to stdout, as `print!` does, except that a closed pipe (`grove … | head -1`) is not a panic: output stops
/// quietly and the command finishes with its own exit code. Any other write error still panics, as `print!` does.
/// Use it through [`out!`](crate::out) and [`outln!`](crate::outln).
pub fn write_stdout(args: std::fmt::Arguments<'_>) {
    use std::io::Write;
    use std::sync::atomic::Ordering;
    if STDOUT_CLOSED.load(Ordering::Relaxed) {
        return;
    }
    if let Err(e) = std::io::stdout().lock().write_fmt(args) {
        if e.kind() == std::io::ErrorKind::BrokenPipe {
            STDOUT_CLOSED.store(true, Ordering::Relaxed);
        } else {
            panic!("failed printing to stdout: {e}");
        }
    }
}

/// Stdout through a buffer, for JSON written as it is serialized (`serde_json::to_writer_pretty`): each character
/// that would hide or reorder text (`asks::hides_text`, a newline aside, which serde writes raw only as layout) as a
/// JSON `\u` escape, as `facts::shown_json` does, and `indent` after every newline. Nothing is held but the buffer
/// and an incomplete character. A closed pipe stops output quietly, as [`write_stdout`] does.
pub struct ShownJson<W: std::io::Write = std::io::BufWriter<std::io::StdoutLock<'static>>> {
    out: W,
    indent: &'static str,
    pending: Vec<u8>,
}

impl ShownJson {
    /// To stdout, which it holds until [`ShownJson::finish`].
    pub fn new(indent: &'static str) -> ShownJson {
        ShownJson::to(std::io::BufWriter::new(std::io::stdout().lock()), indent)
    }
}

impl<W: std::io::Write> ShownJson<W> {
    pub fn to(out: W, indent: &'static str) -> ShownJson<W> {
        ShownJson {
            out,
            indent,
            pending: Vec::new(),
        }
    }

    /// Flush, and give stdout back.
    pub fn finish(mut self) {
        use std::io::Write;
        let _ = self.flush();
    }

    /// `text`, each run of characters that need nothing written in one piece.
    fn put(&mut self, text: &str) -> std::io::Result<()> {
        let mut run = 0;
        for (i, c) in text.char_indices() {
            if c != '\n' && !crate::asks::hides_text(c) {
                continue;
            }
            self.out.write_all(&text.as_bytes()[run..i])?;
            run = i + c.len_utf8();
            if c == '\n' {
                self.out.write_all(b"\n")?;
                self.out.write_all(self.indent.as_bytes())?;
            } else {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    write!(self.out, "\\u{unit:04x}")?;
                }
            }
        }
        self.out.write_all(&text.as_bytes()[run..])
    }

    /// Write `bytes`' text (U+FFFD for a byte that is not UTF-8, which serde never writes); the length of the
    /// incomplete character at its end, which waits for its other bytes.
    fn put_bytes(&mut self, mut bytes: &[u8]) -> std::io::Result<usize> {
        loop {
            match std::str::from_utf8(bytes) {
                Ok(text) => return self.put(text).map(|()| 0),
                Err(e) => {
                    let (valid, rest) = bytes.split_at(e.valid_up_to());
                    // Valid by `valid_up_to`.
                    self.put(std::str::from_utf8(valid).unwrap_or_default())?;
                    let Some(bad) = e.error_len() else {
                        return Ok(rest.len());
                    };
                    self.put("\u{fffd}")?;
                    bytes = &rest[bad..];
                }
            }
        }
    }
}

impl<W: std::io::Write> std::io::Write for ShownJson<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        use std::sync::atomic::Ordering;
        if STDOUT_CLOSED.load(Ordering::Relaxed) {
            return Ok(buf.len());
        }
        // serde writes UTF-8; a character split between two writes waits for its other bytes (at most 3).
        let result = if self.pending.is_empty() {
            self.put_bytes(buf).map(|left| {
                self.pending.extend_from_slice(&buf[buf.len() - left..]);
            })
        } else {
            let mut joined = std::mem::take(&mut self.pending);
            joined.extend_from_slice(buf);
            self.put_bytes(&joined).map(|left| {
                joined.drain(..joined.len() - left);
                self.pending = joined;
            })
        };
        closed(result)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        closed(self.out.flush())
    }
}

/// A closed pipe is the end of output, not an error.
fn closed(result: std::io::Result<()>) -> std::io::Result<()> {
    match result {
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => {
            STDOUT_CLOSED.store(true, std::sync::atomic::Ordering::Relaxed);
            Ok(())
        }
        other => other,
    }
}

/// `print!`, through [`write_stdout`].
#[macro_export]
macro_rules! out {
    ($($arg:tt)*) => {
        $crate::output::write_stdout(format_args!($($arg)*))
    };
}

/// `println!`, through [`write_stdout`].
#[macro_export]
macro_rules! outln {
    () => {
        $crate::output::write_stdout(format_args!("\n"))
    };
    ($($arg:tt)*) => {
        $crate::output::write_stdout(format_args!("{}\n", format_args!($($arg)*)))
    };
}

#[derive(Serialize)]
struct Envelope<'a, T> {
    schema: &'static str,
    command: &'a str,
    #[serde(flatten)]
    body: T,
}

/// Print one `grove/1` JSON document on stdout.
pub fn print_json(command: &str, body: impl Serialize) {
    let doc = Envelope {
        schema: SCHEMA,
        command,
        body,
    };
    let text = serde_json::to_string_pretty(&doc).expect("grove's JSON models always serialize");
    crate::outln!("{text}");
}

/// `print_json` for a document that carries other repositories' text (repository facts): each character serde leaves
/// raw that would hide or reorder what a person reads (C1 controls, DEL, bidi and invisible characters) as a JSON
/// escape, so the value is the same and the text drives no terminal.
pub fn print_json_shown(command: &str, body: impl Serialize) {
    let doc = Envelope {
        schema: SCHEMA,
        command,
        body,
    };
    let text = serde_json::to_string_pretty(&doc).expect("grove's JSON models always serialize");
    crate::outln!("{}", crate::sources::facts::shown_json(&text));
}

/// Show an error: JSON on stdout with `--json`, else the human form on stderr.
pub fn print_error(command: &str, json: bool, error: &Error) {
    if json {
        #[derive(Serialize)]
        struct Body<'a> {
            error: &'a Error,
        }
        print_json(command, Body { error });
    } else {
        eprintln!("{error}");
    }
}

/// A table of left-aligned columns.
#[derive(Default)]
pub struct Table {
    rows: Vec<Vec<String>>,
}

impl Table {
    pub fn new<S: Into<String>>(header: impl IntoIterator<Item = S>) -> Self {
        let mut table = Table::default();
        table.row(header);
        table
    }

    pub fn row<S: Into<String>>(&mut self, cells: impl IntoIterator<Item = S>) {
        self.rows.push(cells.into_iter().map(Into::into).collect());
    }

    /// The rows, each prefixed with `indent`, without trailing whitespace, each ending in a newline.
    pub fn render(&self, indent: &str) -> String {
        let columns = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        let widths: Vec<usize> = (0..columns)
            .map(|c| {
                self.rows
                    .iter()
                    .filter_map(|r| r.get(c))
                    .map(|s| s.chars().count())
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        let mut out = String::new();
        for row in &self.rows {
            let mut line = String::from(indent);
            for (cell, width) in row.iter().zip(&widths) {
                line.push_str(cell);
                line.extend(std::iter::repeat_n(' ', width - cell.chars().count() + 2));
            }
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out
    }
}

/// RFC 3339 in UTC, to the second: `2026-11-01T12:00:00Z`. A time before 1970 prints as 1970.
pub fn timestamp(time: SystemTime) -> String {
    let secs = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs();
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// The inverse of [`timestamp`]: exactly `YYYY-MM-DDTHH:MM:SSZ`, as grove writes it, else `None`.
pub fn parse_timestamp(text: &str) -> Option<SystemTime> {
    let b = text.as_bytes();
    if b.len() != 20 || [b[4], b[7], b[10], b[13], b[16], b[19]] != *b"--T::Z" {
        return None;
    }
    let num = |range: std::ops::Range<usize>| -> Option<u64> {
        let digits = text.get(range)?;
        digits
            .bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| digits.parse().ok())?
    };
    let (year, month, day) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hour, minute, second) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if year < 1970 || !(1..=12).contains(&month) || day == 0 || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    if civil_from_days(days) != (year, month, day) {
        return None; // a day past the month's end
    }
    let secs = days * 86_400 + hour * 3600 + minute * 60 + second;
    Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
}

// Days since 1970-01-01 and the proleptic Gregorian calendar, after Howard Hinnant's `days_from_civil` and
// `civil_from_days` (http://howardhinnant.github.io/date_algorithms.html), for dates from 1970 on.

fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

fn days_from_civil(year: u64, month: u64, day: u64) -> u64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year / 400;
    let yoe = year % 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// How long ago `then` was, as of `now`: `12s ago`, `5m ago`, `3h ago`, `2d ago`.
pub fn age(now: SystemTime, then: SystemTime) -> String {
    let secs = now.duration_since(then).unwrap_or(Duration::ZERO).as_secs();
    match secs {
        0..60 => format!("{secs}s ago"),
        60..3600 => format!("{}m ago", secs / 60),
        3600..86_400 => format!("{}h ago", secs / 3600),
        _ => format!("{}d ago", secs / 86_400),
    }
}

/// `Nh`, `Nd` or `Nw` (hours, days, weeks), for `grove snooze` and `grove log --since`.
pub fn parse_duration(text: &str) -> Option<Duration> {
    let unit = match text.as_bytes().last()? {
        b'h' => 3600,
        b'd' => 86_400,
        b'w' => 7 * 86_400,
        _ => return None,
    };
    let n: u64 = text[..text.len() - 1].parse().ok().filter(|n| *n > 0)?;
    Some(Duration::from_secs(n.checked_mul(unit)?))
}

/// `1 repo`, `2 repos`.
pub fn plural(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("{n} {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// JSON streamed in pieces, a character split between two writes: still valid JSON, the same value, indented,
    /// with nothing raw that hides text.
    #[test]
    fn shown_json_streams() {
        use std::io::Write;
        let value = serde_json::json!({"t": "a\u{202e}b\u{1b}é\u{e0041}", "n": [1, 2]});
        let text = serde_json::to_string_pretty(&value).unwrap();
        let mut out = ShownJson::to(Vec::new(), "    ");
        let bytes = text.as_bytes();
        let split = text.find('é').unwrap() + 1; // inside é
        out.write_all(&bytes[..split]).unwrap();
        out.write_all(&bytes[split..]).unwrap();
        out.flush().unwrap();
        let written = String::from_utf8(out.out).unwrap();
        assert!(
            !written.chars().any(|c| crate::asks::hides_text(c) && c != '\n'),
            "{written}"
        );
        assert!(
            written.contains("\n      \"t\": \"a\\u202eb\\u001bé\\udb40\\udc41\""),
            "{written}"
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&written).unwrap(),
            value
        );
    }

    /// A run of characters that need no escape reaches the writer in one piece, not one write per character; and
    /// the same text written a byte at a time comes out the same.
    #[test]
    fn shown_json_writes_runs() {
        use std::io::Write;
        struct Count(Vec<u8>, usize);
        impl Write for Count {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.1 += 1;
                self.0.extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let text = "{\"a\": \"plain text, é and more\u{202e}tail\"}\n}";
        let mut out = ShownJson::to(Count(Vec::new(), 0), "  ");
        out.write_all(text.as_bytes()).unwrap();
        let whole = String::from_utf8(out.out.0.clone()).unwrap();
        assert_eq!(whole, "{\"a\": \"plain text, é and more\\u202etail\"}\n  }");
        assert!(out.out.1 <= 8, "{} writes", out.out.1);
        let mut bytewise = ShownJson::to(Vec::new(), "  ");
        for b in text.as_bytes() {
            bytewise.write_all(std::slice::from_ref(b)).unwrap();
        }
        assert_eq!(String::from_utf8(bytewise.out).unwrap(), whole);
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("1d"), Some(Duration::from_secs(86_400)));
        assert_eq!(parse_duration("12h"), Some(Duration::from_secs(12 * 3600)));
        assert_eq!(parse_duration("2w"), Some(Duration::from_secs(14 * 86_400)));
        for bad in ["", "d", "0d", "3m", "1.5d", "-1d", "1 d"] {
            assert_eq!(parse_duration(bad), None, "{bad}");
        }
    }

    #[test]
    fn table_pads_by_characters_and_trims() {
        let mut table = Table::new(["A", "B", "C"]);
        table.row(["↑2", "x", ""]);
        assert_eq!(table.render(""), "A   B  C\n↑2  x\n");
    }

    #[test]
    fn timestamps() {
        let at = |secs| SystemTime::UNIX_EPOCH + Duration::from_secs(secs);
        let cases = [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (1_793_534_400, "2026-11-01T12:00:00Z"),
            (4_107_542_399, "2100-02-28T23:59:59Z"),
        ];
        for (secs, text) in cases {
            assert_eq!(timestamp(at(secs)), text);
            assert_eq!(parse_timestamp(text), Some(at(secs)));
        }
        assert_eq!(
            timestamp(at(5) + Duration::from_millis(900)),
            "1970-01-01T00:00:05Z"
        );
        for bad in [
            "",
            "2026-11-01",
            "2026-11-01T12:00:00",
            "2026-13-01T12:00:00Z",
            "2026-02-30T00:00:00Z",
            "x026-11-01T12:00:00Z",
        ] {
            assert_eq!(parse_timestamp(bad), None, "{bad}");
        }
    }

    #[test]
    fn ages() {
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let ago = |s| age(t, t - Duration::from_secs(s));
        assert_eq!(
            [ago(0), ago(59), ago(60), ago(3599), ago(3600), ago(86_400 * 3)],
            ["0s ago", "59s ago", "1m ago", "59m ago", "1h ago", "3d ago"]
        );
        assert_eq!(age(t, t + Duration::from_secs(5)), "0s ago");
    }
}
