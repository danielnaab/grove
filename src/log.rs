//! The action log: `$XDG_STATE_HOME/grove/actions.jsonl`, append-only, one JSON object per line
//! (`docs/concepts/inbox.md` §6).
//!
//! `grove do` writes two events per step, `start` before it runs and `end` after, so an action killed mid-way still
//! shows that it started. Each line is one `write` to a file opened with `O_APPEND`, so concurrent writers do not
//! interleave. Only what ran is logged: no output, environment or credential is ever written. `log: 1` versions
//! the lines; the file is grove's own.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::{Error, Result};

pub const FILE: &str = "actions.jsonl";

/// How a person started an action: one key (`key`), a `y` (`answer`), or `--execute` without a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Confirmed {
    #[serde(rename = "key")]
    Key,
    #[serde(rename = "answer")]
    Answer,
    #[serde(rename = "--execute")]
    Execute,
}

#[derive(Debug, Serialize)]
pub struct Start<'a> {
    pub log: u32,
    pub event: &'static str,
    pub action: &'a str,
    pub at: String,
    pub who: &'a str,
    pub via: &'static str,
    pub host: &'a str,
    pub item: &'a str,
    pub rev: &'a str,
    pub class: crate::step::Class,
    pub confirmed: Confirmed,
    pub step: usize,
    pub of: usize,
    pub argv: &'a [String],
    pub cwd: &'a Path,
    pub grove: &'static str,
}

#[derive(Debug, Serialize)]
pub struct End<'a> {
    pub log: u32,
    pub event: &'static str,
    pub action: &'a str,
    pub at: String,
    pub exit: Option<i32>,
    pub signal: Option<i32>,
    pub ms: u64,
    /// Why the step could not start (not found, not executable).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub fn path(state_dir: &Path) -> PathBuf {
    state_dir.join(FILE)
}

/// Append one event as one line, in a single write.
pub fn append(state_dir: &Path, event: &impl Serialize) -> Result<()> {
    let fail = |e: std::io::Error| {
        Error::new(format!(
            "cannot write the action log {}: {e}",
            path(state_dir).display()
        ))
        .try_(format!("ls -ld {}", state_dir.display()))
    };
    let mut line = serde_json::to_vec(event).expect("log events serialize");
    line.push(b'\n');
    std::fs::create_dir_all(state_dir).map_err(fail)?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path(state_dir))
        .map_err(fail)?;
    file.write_all(&line).map_err(fail)
}

/// The person at the terminal: `USER`, else `LOGNAME`.
pub fn who() -> String {
    ["USER", "LOGNAME"]
        .into_iter()
        .find_map(|v| std::env::var(v).ok().filter(|u| !u.is_empty()))
        .unwrap_or_else(|| "unknown".into())
}

/// One step as `grove log` shows it: its start, paired with its end when there is one.
#[derive(Debug, Serialize)]
#[allow(clippy::struct_field_names)] // `action` is the log's own name for the step's id
pub struct Action {
    pub action: String,
    pub item: String,
    /// The item's handle, as the inbox derives it (6 hex digits of SHA-256 of the id).
    pub short: String,
    pub rev: Option<String>,
    pub at: String,
    pub who: Option<String>,
    pub via: Option<String>,
    pub host: Option<String>,
    pub class: Option<String>,
    pub confirmed: Option<String>,
    pub step: Option<u64>,
    pub of: Option<u64>,
    pub argv: Vec<String>,
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signs: Option<serde_json::Value>,
    /// The end event's facts; absent when the step has none (killed, or still running).
    #[serde(flatten)]
    pub end: Option<Outcome>,
}

impl Action {
    /// Its exit for people: `0`, `1`, `signal 9`, `did not start`, `no end (killed?)`.
    pub fn outcome(&self) -> String {
        match &self.end {
            None => "no end (killed?)".to_string(),
            Some(end) => match (end.exit, end.signal, &end.error) {
                (_, _, Some(_)) => "did not start".to_string(),
                (Some(code), _, _) => code.to_string(),
                (None, Some(signal), _) => format!("signal {signal}"),
                (None, None, None) => "?".to_string(),
            },
        }
    }

    /// The step it ran, to show as `grove do` showed it.
    pub fn step(&self) -> crate::step::Step {
        match &self.cwd {
            Some(cwd) => crate::step::Step::run(self.argv.clone(), Path::new(cwd), crate::step::Class::Read),
            None => crate::step::Step::manual(self.argv.join(" ")),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Outcome {
    pub exit: Option<i64>,
    pub signal: Option<i64>,
    pub ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub ended_at: String,
}

/// Every action in the log, newest first, and the number of lines that were not log events grove knows.
pub fn read(state_dir: &Path) -> Result<(Vec<Action>, usize)> {
    let file = path(state_dir);
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Vec::new(), 0)),
        Err(e) => {
            return Err(
                Error::new(format!("cannot read the action log {}: {e}", file.display()))
                    .try_(format!("ls -l {}", file.display())),
            );
        }
    };
    Ok(pair(&text))
}

fn pair(text: &str) -> (Vec<Action>, usize) {
    use serde_json::Value;
    let mut actions: Vec<Action> = Vec::new();
    let mut skipped = 0;
    let str_of = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            skipped += 1;
            continue;
        };
        let (Some(1), Some(kind), Some(action)) = (
            event.get("log").and_then(Value::as_u64),
            event.get("event").and_then(Value::as_str),
            str_of(&event, "action"),
        ) else {
            skipped += 1;
            continue;
        };
        match kind {
            "start" => {
                let item = str_of(&event, "item").unwrap_or_default();
                actions.push(Action {
                    short: crate::inbox::digest(item.as_bytes())[..6].to_string(),
                    item,
                    action,
                    rev: str_of(&event, "rev"),
                    at: str_of(&event, "at").unwrap_or_default(),
                    who: str_of(&event, "who"),
                    via: str_of(&event, "via"),
                    host: str_of(&event, "host"),
                    class: str_of(&event, "class"),
                    confirmed: str_of(&event, "confirmed"),
                    step: event.get("step").and_then(Value::as_u64),
                    of: event.get("of").and_then(Value::as_u64),
                    argv: event
                        .get("argv")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                        .unwrap_or_default(),
                    cwd: str_of(&event, "cwd"),
                    signs: event.get("signs").cloned(),
                    end: None,
                });
            }
            "end" => {
                let Some(start) = actions
                    .iter_mut()
                    .rev()
                    .find(|a| a.action == action && a.end.is_none())
                else {
                    skipped += 1;
                    continue;
                };
                start.end = Some(Outcome {
                    exit: event.get("exit").and_then(Value::as_i64),
                    signal: event.get("signal").and_then(Value::as_i64),
                    ms: event.get("ms").and_then(Value::as_u64),
                    error: str_of(&event, "error"),
                    ended_at: str_of(&event, "at").unwrap_or_default(),
                });
            }
            _ => skipped += 1,
        }
    }
    actions.reverse();
    (actions, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_starts_and_ends_newest_first() {
        let text = r#"{"log":1,"event":"start","action":"a-1-1","at":"2026-12-01T10:00:00Z","item":"x","argv":["true"]}
{"log":1,"event":"end","action":"a-1-1","at":"2026-12-01T10:00:01Z","exit":0,"signal":null,"ms":5}
not json
{"log":1,"event":"start","action":"a-2-1","at":"2026-12-01T11:00:00Z","item":"y","argv":["sleep","9"]}
{"log":2,"event":"start","action":"future"}
"#;
        let (actions, skipped) = pair(text);
        assert_eq!(skipped, 2);
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0].action, "a-2-1");
        assert!(actions[0].end.is_none(), "killed: no end");
        let end = actions[1].end.as_ref().unwrap();
        assert_eq!((end.exit, end.ms), (Some(0), Some(5)));
    }
}
