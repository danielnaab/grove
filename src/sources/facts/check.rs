//! pot's `check/1` (`tests/contracts/check-1.schema.json`): one line of a `refs/notes/facts/check-1` note on a tree,
//! one gate run each (`docs/concepts/commit-facts.md` §1). grove checks each line's shape on its own: the required
//! fields and their types, `outcome` one of `pass` and `fail` and `pass` exactly when `exit` is 0, and both times as
//! `YYYY-MM-DDTHH:MM:SSZ` (what the newest line is chosen by). It reads leniently otherwise: unknown fields are
//! ignored, and `export`, `host` and `run` are kept as they are. Only callers decide whether a value is fit to use
//! in a step (`export_name_ok`, `run_id_ok`).

use std::collections::BTreeMap;

use serde_json::{Map, Value};

pub const CONTRACT: &str = "check/1";

/// One run, as its line says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub export: String,
    pub kit: String,
    pub host: String,
    pub run: String,
    /// `pass` or `fail`.
    pub outcome: String,
    pub exit: i64,
    pub started_at: String,
    pub ended_at: String,
    pub producer: Option<String>,
}

impl Line {
    pub fn passed(&self) -> bool {
        self.outcome == "pass"
    }

    /// The order lines are chosen by: `ended_at`, then host, then run (§5).
    fn key(&self) -> (&str, &str, &str) {
        (&self.ended_at, &self.host, &self.run)
    }

    /// `2026-12-24`: the day it ended (UTC).
    pub fn day(&self) -> &str {
        self.ended_at.get(..10).unwrap_or(&self.ended_at)
    }
}

/// A line, checked against the schema's shape.
pub fn parse(value: &Value) -> Result<Line, String> {
    let top = value.as_object().ok_or("not a JSON object")?;
    match top.get("contract") {
        Some(Value::String(c)) if c == CONTRACT => {}
        Some(_) => return Err(format!("contract is not {CONTRACT}")),
        None => return Err("contract is missing".into()),
    }
    let producer = field(top, "producer")?
        .as_object()
        .ok_or("producer is not an object")?;
    for key in ["tool", "version"] {
        string(producer, key).map_err(|e| format!("producer.{e}"))?;
    }
    let text = |key: &str| -> Result<String, String> {
        let s = string(top, key)?;
        if s.is_empty() {
            return Err(format!("{key} is empty"));
        }
        Ok(s.to_string())
    };
    let export = text("export")?;
    let kit = text("kit")?;
    // Checked (a run's params), not kept: grove fills no params in step 2.
    text("params_digest")?;
    let host = text("host")?;
    let run = text("run")?;
    let outcome = text("outcome")?;
    let exit = field(top, "exit")?.as_i64().ok_or("exit is not an integer")?;
    match (outcome.as_str(), exit == 0) {
        ("pass", true) | ("fail", false) => {}
        ("pass", false) => return Err("outcome is pass but exit is not 0".into()),
        ("fail", true) => return Err("outcome is fail but exit is 0".into()),
        _ => return Err("outcome is not pass or fail".into()),
    }
    let started_at = time(top, "started_at")?;
    let ended_at = time(top, "ended_at")?;
    let producer = Some(format!(
        "{} {}",
        string(producer, "tool")?,
        string(producer, "version")?
    ));
    Ok(Line {
        export,
        kit,
        host,
        run,
        outcome,
        exit,
        started_at,
        ended_at,
        producer,
    })
}

/// The newest line of each export (by `ended_at`, ties by host, then run), by export name.
pub fn newest<'a>(lines: impl IntoIterator<Item = &'a Line>) -> BTreeMap<&'a str, &'a Line> {
    let mut newest: BTreeMap<&str, &Line> = BTreeMap::new();
    for line in lines {
        let slot = newest.entry(line.export.as_str()).or_insert(line);
        if line.key() > slot.key() {
            *slot = line;
        }
    }
    newest
}

/// `gate pass (platform-vm, run 7c1e, 2026-12-24)`, per export (the newest line of each), joined by `; `.
pub fn summary<'a>(lines: impl IntoIterator<Item = &'a Line>) -> String {
    newest(lines)
        .values()
        .map(|l| {
            format!(
                "{} {} ({}, run {}, {})",
                super::shown(&l.export),
                l.outcome,
                super::shown(&l.host),
                super::shown(&l.run),
                l.day()
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Whether `name` is fit to be an argv word as a recipe name: `^[A-Za-z][A-Za-z0-9_-]*$` (§5).
pub fn export_name_ok(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= MAX_NAME
        && bytes.next().is_some_and(|b| b.is_ascii_alphabetic())
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The longest export name grove puts in a step or makes an item of.
pub const MAX_NAME: usize = 64;

/// Whether `host` is fit to be named in a step: a short hostname, `^[A-Za-z0-9][A-Za-z0-9-]{0,62}$`.
pub fn host_ok(host: &str) -> bool {
    let mut bytes = host.bytes();
    host.len() <= 63
        && bytes.next().is_some_and(|b| b.is_ascii_alphanumeric())
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Whether `run` is fit to be an argv word as a run id: `^[0-9a-f]{4}$` (§5).
pub fn run_id_ok(run: &str) -> bool {
    run.len() == 4
        && run
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn field<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a Value, String> {
    object.get(key).ok_or_else(|| format!("{key} is missing"))
}

fn string<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a str, String> {
    field(object, key)?
        .as_str()
        .ok_or_else(|| format!("{key} is not a string"))
}

/// `YYYY-MM-DDTHH:MM:SSZ`, by shape (digits where digits go): what the lines are ordered by, as text.
fn time(object: &Map<String, Value>, key: &str) -> Result<String, String> {
    let text = string(object, key)?;
    let shape = b"0000-00-00T00:00:00Z";
    let ok = text.len() == shape.len()
        && text.bytes().zip(shape).all(|(b, &s)| match s {
            b'0' => b.is_ascii_digit(),
            other => b == other,
        });
    if ok {
        Ok(text.to_string())
    } else {
        Err(format!("{key} is not a time (YYYY-MM-DDTHH:MM:SSZ)"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> Result<Line, String> {
        parse(&serde_json::from_str(text).unwrap())
    }

    const PASS: &str = r#"{"contract":"check/1","producer":{"tool":"pot","version":"0.15.0"},"export":"gate","kit":"self","params_digest":"sha256-x","host":"platform-vm","run":"7c1e","outcome":"pass","exit":0,"started_at":"2026-12-24T10:02:11Z","ended_at":"2026-12-24T10:03:40Z"}"#;

    #[test]
    fn reads_a_line() {
        let l = line(PASS).unwrap();
        assert!(l.passed());
        assert_eq!(l.day(), "2026-12-24");
        assert_eq!(summary([&l]), "gate pass (platform-vm, run 7c1e, 2026-12-24)");
    }

    #[test]
    fn rejects_what_is_not_check_1() {
        let with = |from: &str, to: &str| line(&PASS.replace(from, to)).unwrap_err();
        assert_eq!(
            with(r#""exit":0"#, r#""exit":1"#),
            "outcome is pass but exit is not 0"
        );
        assert_eq!(with(r#""pass""#, r#""not run""#), "outcome is not pass or fail");
        assert_eq!(with(r#""check/1""#, r#""check/2""#), "contract is not check/1");
        assert_eq!(
            with("2026-12-24T10:03:40Z", "2026-12-24 10:03"),
            "ended_at is not a time (YYYY-MM-DDTHH:MM:SSZ)"
        );
        assert_eq!(with(r#""exit":0"#, r#""exit":"0""#), "exit is not an integer");
        assert_eq!(with(r#""host":"platform-vm""#, r#""host":"""#), "host is empty");
    }

    #[test]
    fn newest_by_end_then_host_then_run() {
        let at = |end: &str, host: &str, run: &str| {
            let mut l = line(PASS).unwrap();
            l.ended_at = end.into();
            l.host = host.into();
            l.run = run.into();
            l
        };
        let lines = [
            at("2026-12-24T10:00:00Z", "b", "0001"),
            at("2026-12-24T11:00:00Z", "a", "0002"),
            at("2026-12-24T11:00:00Z", "b", "0003"),
            at("2026-12-24T11:00:00Z", "b", "0004"),
        ];
        assert_eq!(newest(&lines)["gate"].run, "0004");
    }

    #[test]
    fn patterns() {
        assert!(export_name_ok("gate"));
        assert!(export_name_ok("meeting-check_2"));
        assert!(export_name_ok(&"a".repeat(MAX_NAME)));
        assert!(!export_name_ok(&"a".repeat(MAX_NAME + 1)));
        assert!(host_ok("platform-vm") && host_ok("mac") && host_ok(&"h".repeat(63)));
        for bad in ["", "-mac", "a.b", "a b", "mac;x", "ma\u{202e}c"] {
            assert!(!host_ok(bad), "{bad}");
        }
        assert!(!host_ok(&"h".repeat(64)));
        for bad in ["", "1gate", "-x", "a b", "a;b", "--recipe"] {
            assert!(!export_name_ok(bad), "{bad}");
        }
        assert!(run_id_ok("7c1e"));
        for bad in ["7C1E", "7c1", "7c1e0", "--ab", "zzzz"] {
            assert!(!run_id_ok(bad), "{bad}");
        }
    }
}
