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
