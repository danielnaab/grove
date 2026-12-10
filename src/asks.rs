//! Asks: steps an agent files for a person to run (`docs/concepts/reserved-steps.md` §3), as `grove-ask/1` files in
//! grove's own state. No commits and no records repository: `grove ask add` validates an ask and writes it.
//!
//! - `$XDG_STATE_HOME/grove/asks/ID.json`, one file per open ask (`ID` is `ask:HOST:DATE-SLUG`), written under
//!   `asks.lock` with an atomic rename; the directory `0700`, the files `0600`. Closed asks move to `asks/closed/`
//!   with how they ended, and are pruned 14 days after.
//! - At most 10 open asks, 1 to 5 steps each, and every ask expires within 7 days.
//! - `ends_when` is a fact grove reads (a logged run, another item's end, a path's `stat`), never a command.
//! - An ask's steps are at least `push` whatever it declares (`inbox::asks` assigns the class, §3.3).
//! - Inside a pot run (`POT_POLICY` set) `grove ask add` refuses (§3.5), and nothing here writes.
//!
//! The files are read back with the same rules they were filed under: a file that breaks one is not an ask but an
//! unreadable source (`? asks: …`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::context::Context;
use crate::error::{Error, Result};
use crate::output;
use crate::step::Class;

/// The `ask` field of `grove-ask/1`.
pub const VERSION: u64 = 1;
/// At most this many open asks (Decision 11).
pub const MAX_OPEN: usize = 10;
/// At most this many steps per ask (Decision 11).
pub const MAX_STEPS: usize = 5;
/// Every ask expires within this (Decision 11).
pub const MAX_LIFE: Duration = Duration::from_secs(7 * 86_400);
/// Closed asks are pruned this long after they closed.
const KEEP_CLOSED: Duration = Duration::from_secs(14 * 86_400);
const TITLE_MAX: usize = 120;
/// Size limits, so an ask's dialog stays one a person can read through (review of #51, M2; §3.2).
const ARGV_WORDS: usize = 64;
const WORD_MAX: usize = 1024;
const PATH_MAX: usize = 4096;
const ITEM_MAX: usize = 512;
const CLAIM_KEYS: usize = 8;
const CLAIM_KEY_MAX: usize = 32;
const CLAIM_VALUE_MAX: usize = 200;
const USER_MAX: usize = 64;
/// How far a filing time may be ahead of this host's clock (another grove's clock, say).
const SKEW: Duration = Duration::from_secs(300);
const WHY_MAX: usize = 600;
/// `grove-ask/1`'s fields: what the agent writes.
const CONTRACT: [&str; 9] = [
    "ask",
    "slug",
    "title",
    "why",
    "requested_by",
    "host",
    "steps",
    "ends_when",
    "expires",
];
/// The lowest class an ask's step runs with (Decision 9).
pub const FLOOR: Class = Class::Push;

/// One step as the agent declared it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskStep {
    pub argv: Vec<String>,
    pub cwd: PathBuf,
    pub class: Class,
}

/// When an ask ends, besides expiring or being withdrawn or declined. Never a command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EndsWhen {
    /// A logged run of the ask's rev whose every step exited 0.
    Ran(bool),
    /// Another grove item's id has ended.
    Item(String),
    /// The path exists, by `stat` only.
    File(PathBuf),
}

/// What grove observed itself when the ask was filed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filed {
    pub at: String,
    pub user: String,
    /// Whether `CLAUDECODE` was set.
    pub claudecode: bool,
    /// Whether `REX_BLOCK` was set.
    pub rex_block: bool,
}

/// How a closed ask ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Closed {
    /// `ran`, `ended` (its `item` or `file` holds), `expired`, `withdrawn` or `declined`.
    pub how: String,
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// The run's exit, for `ran`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit: Option<i64>,
}

/// An ask as grove stores it: the agent's `grove-ask/1` fields, its id, and what grove observed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub ask: u64,
    pub id: String,
    pub slug: String,
    pub title: String,
    pub why: String,
    pub requested_by: BTreeMap<String, String>,
    pub host: String,
    pub steps: Vec<AskStep>,
    pub ends_when: EndsWhen,
    pub expires: String,
    pub filed: Filed,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed: Option<Closed>,
}

impl Ask {
    /// What makes the ask new to a person: its steps, `ends_when` and host (an edited title or why is not a new
    /// ask). The item's `rev` is the first 12 hex digits of SHA-256 of this value's canonical JSON.
    pub fn rev_value(&self) -> Value {
        json!({ "steps": self.steps, "ends_when": self.ends_when, "host": self.host })
    }

    pub fn rev(&self) -> String {
        crate::inbox::digest(self.rev_value().to_string().as_bytes())[..12].to_string()
    }

    /// The item's handle as the inbox first derives it.
    pub fn short(&self) -> String {
        crate::inbox::digest(self.id.as_bytes())[..6].to_string()
    }

    /// The class its steps run with: the highest step class after the floor.
    pub fn class(&self) -> Class {
        self.steps
            .iter()
            .map(|s| s.class.max(FLOOR))
            .max()
            .unwrap_or(FLOOR)
    }

    /// `open`, or how it ended.
    pub fn status(&self) -> &str {
        self.closed.as_ref().map_or("open", |c| c.how.as_str())
    }

    /// `open`, `ran (exit 0, at …)`, `expired (at …)`, `withdrawn (at …): why`.
    pub fn status_text(&self) -> String {
        let Some(closed) = &self.closed else {
            return "open".into();
        };
        let mut text = match closed.exit {
            Some(exit) => format!("{} (exit {exit}, at {})", closed.how, closed.at),
            None => format!("{} (at {})", closed.how, closed.at),
        };
        if let Some(why) = &closed.why {
            text.push_str(": ");
            text.push_str(why);
        }
        text
    }
}

/// `asks/` in the state directory.
pub fn dir(state_dir: &Path) -> PathBuf {
    state_dir.join("asks")
}

fn closed_dir(state_dir: &Path) -> PathBuf {
    dir(state_dir).join("closed")
}

fn file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.json"))
}

/// A character that would hide, reorder or blank out what a person reads: a control character (C0, DEL, C1), a bidi
/// control, or an invisible or format character (zero-width spaces and joiners, line and paragraph separators,
/// soft hyphen, word joiners, variation selectors, tags, the byte-order mark, Hangul fillers).
pub fn hides_text(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00ad}'
                | '\u{034f}'
                | '\u{061c}'
                | '\u{115f}'
                | '\u{1160}'
                | '\u{17b4}'
                | '\u{17b5}'
                | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fffb}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}

/// `text` for a person, plain ASCII: each character that is not printable ASCII written as `\u{HEX}`, and `\` as
/// `\\`, so nothing in it can hide, reorder or pass for something else. Every string an ask's dialog shows goes
/// through this or `step::quote_literal`.
pub fn ascii(text: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ' '..='~' => out.push(c),
            c => {
                let _ = write!(out, "\\u{{{:x}}}", u32::from(c));
            }
        }
    }
    out
}

/// `text` in double quotes the agent cannot close: `ascii`, with `"` written as `\"`.
pub fn quoted(text: &str) -> String {
    format!("\"{}\"", ascii(text).replace('"', "\\\""))
}

/// Whether the ask is checked as `grove ask add` files it, or as read back from the state directory (where a cwd
/// that went away makes the item not run rather than the file refused). Every other add-time check applies to both.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Add,
    Read,
}

/// The agent's fields, checked. A problem names the field and never prints a value that looks like a secret.
struct Fields {
    slug: String,
    title: String,
    why: String,
    requested_by: BTreeMap<String, String>,
    host: String,
    steps: Vec<AskStep>,
    ends_when: EndsWhen,
    expires: String,
}

#[allow(clippy::too_many_lines)] // one check per field, in the contract's order
fn fields(
    input: &Value,
    host: &str,
    production: &[(String, PathBuf)],
    mode: Mode,
) -> std::result::Result<Fields, String> {
    let Some(object) = input.as_object() else {
        return Err("an ask is a JSON object (grove-ask/1)".into());
    };
    // The agent's fields only: what grove adds to a stored ask (its id, `filed`) is grove's.
    let agents: serde_json::Map<String, Value> = object
        .iter()
        .filter(|(k, _)| CONTRACT.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    secrets(&Value::Object(agents), "")?;
    match object.get("ask").and_then(Value::as_u64) {
        Some(VERSION) => {}
        _ => return Err("ask must be 1 (grove-ask/1)".into()),
    }
    let slug = object.get("slug").and_then(Value::as_str).unwrap_or_default();
    let slug_ok = slug.len() <= 64
        && slug
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !slug_ok {
        return Err("slug must match [a-z0-9][a-z0-9-]{0,63}".into());
    }
    let line = |name: &str, max: usize| -> std::result::Result<String, String> {
        let text = object
            .get(name)
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{name} is required: one line of at most {max} characters"))?;
        if text.trim().is_empty() {
            return Err(format!("{name} is empty"));
        }
        if text.chars().any(hides_text) {
            return Err(format!(
                "{name} has a control, bidi or invisible character: one plain line"
            ));
        }
        if text.chars().count() > max {
            return Err(format!("{name} is longer than {max} characters"));
        }
        Ok(text.to_string())
    };
    let title = line("title", TITLE_MAX)?;
    let why = line("why", WHY_MAX)?;
    let claim = format!(
        "requested_by must be an object of at most {CLAIM_KEYS} plain one-line strings (the agent's claim), keys of \
         at most {CLAIM_KEY_MAX} characters and values of at most {CLAIM_VALUE_MAX}"
    );
    let mut requested_by = BTreeMap::new();
    let claims = object
        .get("requested_by")
        .and_then(Value::as_object)
        .ok_or_else(|| claim.clone())?;
    if claims.len() > CLAIM_KEYS {
        return Err(claim);
    }
    for (key, value) in claims {
        let text = value.as_str().ok_or_else(|| claim.clone())?;
        if key.is_empty()
            || key.chars().chain(text.chars()).any(hides_text)
            || key.chars().count() > CLAIM_KEY_MAX
            || text.chars().count() > CLAIM_VALUE_MAX
        {
            return Err(claim);
        }
        requested_by.insert(key.clone(), text.to_string());
    }
    let asked_host = object.get("host").and_then(Value::as_str).unwrap_or_default();
    if asked_host != host {
        return Err(format!(
            "host must be this host, {host}: grove ask add files an ask only where it runs"
        ));
    }
    let raw_steps = object.get("steps").and_then(Value::as_array);
    let count = raw_steps.map_or(0, Vec::len);
    if !(1..=MAX_STEPS).contains(&count) {
        return Err(format!("steps must hold 1 to {MAX_STEPS} steps, not {count}"));
    }
    let mut steps = Vec::new();
    for (n, step) in raw_steps.into_iter().flatten().enumerate() {
        let argv: Vec<String> = step
            .get("argv")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|w| w.as_str().map(str::to_string))
                    .collect::<Option<_>>()
            })
            .unwrap_or_default()
            .unwrap_or_default();
        if argv.is_empty() || argv[0].is_empty() {
            return Err(format!("steps[{n}].argv must be a list of strings, not empty"));
        }
        if argv.len() > ARGV_WORDS || argv.iter().any(|w| w.len() > WORD_MAX) {
            return Err(format!(
                "steps[{n}].argv must hold at most {ARGV_WORDS} words of at most {WORD_MAX} bytes each"
            ));
        }
        let cwd = step.get("cwd").and_then(Value::as_str).map(PathBuf::from);
        let Some(cwd) = cwd.filter(|c| c.is_absolute() && c.as_os_str().len() <= PATH_MAX) else {
            return Err(format!(
                "steps[{n}].cwd must be an absolute path of at most {PATH_MAX} bytes"
            ));
        };
        if mode == Mode::Add && !cwd.is_dir() {
            return Err(format!(
                "steps[{n}].cwd {} is not a directory here",
                ascii(&cwd.display().to_string())
            ));
        }
        let class = step.get("class").and_then(Value::as_str).unwrap_or_default();
        let class = match class {
            "read" => Class::Read,
            "local" => Class::Local,
            "push" => Class::Push,
            "sign" => Class::Sign,
            "merge" => Class::Merge,
            "host" => Class::Host,
            _ => {
                return Err(format!(
                    "steps[{n}].class must be one of read, local, push, sign, merge, host"
                ));
            }
        };
        if let Some(name) = in_production(&cwd, production) {
            return Err(format!(
                "steps[{n}].cwd is in {name}, production on {host}: observed only"
            ));
        }
        steps.push(AskStep { argv, cwd, class });
    }
    let ends_when = match object.get("ends_when") {
        None => EndsWhen::Ran(true),
        Some(v) => ends_when(v)?,
    };
    let expires = object.get("expires").and_then(Value::as_str).unwrap_or_default();
    if output::parse_timestamp(expires).is_none() {
        return Err("expires is required, as YYYY-MM-DDTHH:MM:SSZ (UTC)".into());
    }
    Ok(Fields {
        slug: slug.to_string(),
        title,
        why,
        requested_by,
        host: host.to_string(),
        steps,
        ends_when,
        expires: expires.to_string(),
    })
}

fn ends_when(value: &Value) -> std::result::Result<EndsWhen, String> {
    let problem = || {
        "ends_when must be exactly one of {\"ran\": true}, {\"item\": ID} or {\"file\": PATH}: never a command"
            .to_string()
    };
    let object = value.as_object().filter(|o| o.len() == 1).ok_or_else(problem)?;
    let (key, v) = object.iter().next().ok_or_else(problem)?;
    match (key.as_str(), v) {
        ("ran", Value::Bool(true)) => Ok(EndsWhen::Ran(true)),
        ("item", Value::String(id))
            if !id.is_empty() && !id.chars().any(hides_text) && id.len() <= ITEM_MAX =>
        {
            Ok(EndsWhen::Item(id.clone()))
        }
        ("item", Value::String(_)) => Err(format!(
            "ends_when.item must be an item id of at most {ITEM_MAX} bytes, with no control, bidi or invisible \
             character"
        )),
        ("file", Value::String(path))
            if Path::new(path).is_absolute() && !path.chars().any(hides_text) && path.len() <= PATH_MAX =>
        {
            Ok(EndsWhen::File(path.into()))
        }
        ("file", Value::String(_)) => Err(format!(
            "ends_when.file must be an absolute path of at most {PATH_MAX} bytes, with no control, bidi or \
             invisible character"
        )),
        _ => Err(problem()),
    }
}

/// The first string in `value` that looks like a secret, by `grove config check`'s rules: named by its path, never
/// printed.
fn secrets(value: &Value, at: &str) -> std::result::Result<(), String> {
    match value {
        Value::String(text) => match crate::config::secrets::value(text) {
            Some(rule) => Err(format!(
                "{at} looks like a secret ({rule}); grove stores no secrets, and asks are grove's state"
            )),
            None => Ok(()),
        },
        Value::Array(items) => items
            .iter()
            .enumerate()
            .try_for_each(|(n, v)| secrets(v, &format!("{at}[{n}]"))),
        Value::Object(map) => map.iter().try_for_each(|(k, v)| {
            let at = if at.is_empty() {
                k.clone()
            } else {
                format!("{at}.{k}")
            };
            if let Some(rule) = crate::config::secrets::key(k) {
                return Err(format!(
                    "{at} looks like it holds a secret ({rule}); grove stores no secrets"
                ));
            }
            secrets(v, &at)
        }),
        _ => Ok(()),
    }
}

/// The production repository `cwd` is in, by canonical path: its name.
pub fn in_production<'a>(cwd: &Path, production: &'a [(String, PathBuf)]) -> Option<&'a str> {
    let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    production
        .iter()
        .find(|(_, path)| cwd.starts_with(path))
        .map(|(name, _)| name.as_str())
}

/// Every checkout of each production repository of this host, canonical, with the repository's name.
pub fn production(setup: &crate::commands::Setup) -> Vec<(String, PathBuf)> {
    setup
        .repos
        .iter()
        .enumerate()
        .filter(|(i, _)| setup.groups.is_production(*i))
        .flat_map(|(_, r)| {
            r.checkouts.iter().map(|c| {
                (
                    r.name.clone(),
                    c.path.canonicalize().unwrap_or_else(|_| c.path.clone()),
                )
            })
        })
        .collect()
}

/// An ask as stored, checked by the rules it was filed under: the file's name is its id, and its id its host, day
/// and slug.
fn read_one(
    path: &Path,
    host: &str,
    production: &[(String, PathBuf)],
    now: SystemTime,
) -> std::result::Result<Ask, String> {
    trusted(path)?;
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read it ({})", e.kind()))?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| "not JSON".to_string())?;
    let f = fields(&value, host, production, Mode::Read)?;
    let ask: Ask = serde_json::from_value(value).map_err(|_| "not an ask grove wrote".to_string())?;
    // What grove adds is checked as strictly as what the agent writes: a hand-written file could hold anything.
    let user = &ask.filed.user;
    if user.is_empty() || user.chars().count() > USER_MAX || user.chars().any(hides_text) {
        return Err(format!(
            "filed.user is not a plain user name of at most {USER_MAX} characters"
        ));
    }
    if let Some(closed) = &ask.closed {
        let how_ok = ["ran", "ended", "expired", "withdrawn", "declined"].contains(&closed.how.as_str());
        let why_ok = closed
            .why
            .as_ref()
            .is_none_or(|w| w.chars().count() <= WHY_MAX && !w.chars().any(hides_text));
        if !how_ok || !why_ok || output::parse_timestamp(&closed.at).is_none() {
            return Err("closed is not how grove closes an ask".into());
        }
    }
    let stem = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_suffix(".json"))
        .unwrap_or_default();
    let day = ask.filed.at.get(..10).unwrap_or_default();
    if ask.id != stem || ask.id != format!("ask:{host}:{day}-{}", f.slug) {
        return Err("its id is not its file's name, or not its host, filing day and slug".into());
    }
    if f.steps != ask.steps || f.ends_when != ask.ends_when || f.title != ask.title || f.why != ask.why {
        return Err("not an ask grove wrote".into());
    }
    let (Some(filed), Some(expires)) = (
        output::parse_timestamp(&ask.filed.at),
        output::parse_timestamp(&ask.expires),
    ) else {
        return Err("its times are not YYYY-MM-DDTHH:MM:SSZ".into());
    };
    if filed > now + SKEW {
        return Err("filed.at is in the future".into());
    }
    if expires > filed + MAX_LIFE {
        return Err("it expires more than 7 days after it was filed".into());
    }
    if expires > now + MAX_LIFE {
        return Err("it expires more than 7 days from now".into());
    }
    Ok(ask)
}

/// Whether grove may trust a file or directory with this owner and mode: owned by the user grove runs as (`euid`),
/// and neither group- nor world-writable (Daniel, 2026-12-10). Anyone else could have written what it holds.
pub fn trust(uid: u32, mode: u32, euid: u32) -> std::result::Result<(), String> {
    if uid != euid {
        return Err(format!("not owned by you (owner uid {uid}, you are uid {euid})"));
    }
    if mode & 0o022 != 0 {
        return Err(format!("group- or world-writable (mode {:04o})", mode & 0o7777));
    }
    Ok(())
}

/// `trust` for `path` itself, never following a symbolic link (a link is refused).
fn trusted(path: &Path) -> std::result::Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path).map_err(|e| format!("cannot stat it ({})", e.kind()))?;
    if meta.file_type().is_symlink() {
        return Err("a symbolic link".into());
    }
    trust(meta.uid(), meta.mode(), rustix::process::geteuid().as_raw())
}

/// A file under `asks/` that grove refuses: never offered, and shown with why, never with what it holds.
#[derive(Debug, Clone, Serialize)]
pub struct Refused {
    pub file: PathBuf,
    pub why: String,
}

impl Refused {
    pub fn display(&self) -> String {
        format!(
            "refused {}: {}",
            ascii(&self.file.display().to_string()),
            ascii(&self.why)
        )
    }
}

/// The asks in `dir`, and each file grove refuses: every file, when the directory itself is not to be trusted.
fn read_dir(
    dir: &Path,
    host: &str,
    production: &[(String, PathBuf)],
    now: SystemTime,
) -> (Vec<Ask>, Vec<Refused>) {
    let mut asks = Vec::new();
    let mut problems = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (asks, problems);
    };
    let untrusted = trusted(dir).err();
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension().is_some_and(|x| x == "json")
                && !p
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with('.'))
        })
        .collect();
    paths.sort();
    for path in paths {
        let read = match &untrusted {
            Some(why) => Err(format!("its directory {} is {why}", dir.display())),
            None => read_one(&path, host, production, now),
        };
        match read {
            Ok(ask) => asks.push(ask),
            Err(why) => problems.push(Refused { file: path, why }),
        }
    }
    (asks, problems)
}

/// Write `ask` into `dir` atomically, the directory `0700` and the file `0600`.
fn write(dir: &Path, ask: &Ask) -> std::io::Result<()> {
    use std::io::Write;
    private_dir(dir)?;
    let tmp = dir.join(format!(".{}.{}.tmp", ask.id, std::process::id()));
    let json = serde_json::to_vec_pretty(ask).expect("an ask serializes");
    let mut f = crate::forge::cache::private_file(&tmp)?;
    f.write_all(&json)?;
    f.sync_all()?;
    std::fs::rename(&tmp, file(dir, &ask.id))
}

/// Move an open ask to `closed/`, marked with how it ended.
fn close(state_dir: &Path, mut ask: Ask, closed: Closed) -> std::io::Result<Ask> {
    ask.closed = Some(closed);
    write(&closed_dir(state_dir), &ask)?;
    std::fs::remove_file(file(&dir(state_dir), &ask.id))?;
    Ok(ask)
}

/// `dir`, made `0700` when it is missing. One that exists is never changed: it must already be one grove trusts.
fn private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    if !dir.exists() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
    }
    trusted(dir).map_err(|why| std::io::Error::other(format!("{} is {why}", dir.display())))
}

fn lock(state_dir: &Path) -> Result<crate::hide::Lock> {
    private_dir(&dir(state_dir)).map_err(|e| {
        Error::new(format!("grove does not use {}: {e}", dir(state_dir).display()))
            .fix(format!("chmod 700 {}", dir(state_dir).display()))
    })?;
    crate::hide::Lock::take(state_dir.join("asks.lock"))
}

/// What answers `ends_when: {"item": ID}` for ids that are not asks: `Some(true)` when the item ended (its source
/// read fine and does not produce it), `Some(false)` when it is there, `None` when grove cannot tell.
pub type ItemEnded<'a> = &'a dyn Fn(&str) -> Option<bool>;

/// Whether `ask` has ended as of `now`, and how: its `ends_when` holds, or it expired.
fn ended(
    ask: &Ask,
    actions: &[crate::log::Action],
    open: &BTreeSet<&str>,
    item_ended: ItemEnded,
    now: SystemTime,
) -> Option<Closed> {
    let closed = |how: &str, at: String, exit: Option<i64>| Closed {
        how: how.into(),
        at,
        why: None,
        exit,
    };
    match &ask.ends_when {
        EndsWhen::Ran(_) => {
            let rev = ask.rev();
            let of = ask.steps.len() as u64;
            // A run that reached its last step with exit 0 ran every step with exit 0: grove do stops at a failure.
            if let Some(end) = actions
                .iter()
                .filter(|a| a.item == ask.id && a.rev.as_deref() == Some(rev.as_str()))
                .filter(|a| a.step == Some(of) && a.of == Some(of))
                .filter_map(|a| a.end.as_ref())
                .find(|e| e.exit == Some(0) && e.error.is_none())
            {
                return Some(closed("ran", end.ended_at.clone(), Some(0)));
            }
        }
        EndsWhen::Item(id) => {
            let gone = if id.starts_with("ask:") {
                !open.contains(id.as_str())
            } else {
                item_ended(id) == Some(true)
            };
            if gone {
                return Some(closed("ended", output::timestamp(now), None));
            }
        }
        EndsWhen::File(path) => {
            if std::fs::metadata(path).is_ok() {
                return Some(closed("ended", output::timestamp(now), None));
            }
        }
    }
    let expires = output::parse_timestamp(&ask.expires)?;
    (expires <= now).then(|| closed("expired", ask.expires.clone(), None))
}

/// The open asks, after closing those that ended (moved to `closed/`, unless `write` is false: inside a pot run),
/// and a problem for each file that is not an ask.
pub struct Settled {
    pub open: Vec<Ask>,
    pub refused: Vec<Refused>,
}

/// Read the open asks and close the ones that ended; prune closed asks older than 14 days.
pub fn settle(
    ctx: &Context,
    production: &[(String, PathBuf)],
    item_ended: ItemEnded,
    write: bool,
) -> Result<Settled> {
    let state = ctx.state_dir();
    if !dir(&state).is_dir() {
        return Ok(Settled {
            open: Vec::new(),
            refused: Vec::new(),
        });
    }
    // An untrusted directory is not written to, and every ask in it is refused.
    let write = write && trusted(&dir(&state)).is_ok();
    let _lock = if write { Some(lock(&state)?) } else { None };
    settle_locked(ctx, production, item_ended, write)
}

fn settle_locked(
    ctx: &Context,
    production: &[(String, PathBuf)],
    item_ended: ItemEnded,
    write: bool,
) -> Result<Settled> {
    let state = ctx.state_dir();
    let (mut asks, mut refused) = read_dir(&dir(&state), &ctx.host, production, ctx.now);
    // At most 10 open asks on every read, as when they are filed: the oldest ten are kept.
    asks.sort_by(|a, b| (&a.filed.at, &a.id).cmp(&(&b.filed.at, &b.id)));
    for ask in asks.split_off(asks.len().min(MAX_OPEN)) {
        refused.push(Refused {
            file: file(&dir(&state), &ask.id),
            why: format!("more than {MAX_OPEN} open asks: it is past the tenth"),
        });
    }
    let actions = crate::log::read(&state).map(|(a, _)| a).unwrap_or_default();
    let ids: BTreeSet<String> = asks.iter().map(|a| a.id.clone()).collect();
    let ids: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
    let mut open = Vec::new();
    let fail = |e: std::io::Error| {
        Error::new(format!("cannot close an ask in {}: {e}", dir(&state).display()))
            .try_(format!("ls -l {}", dir(&state).display()))
    };
    for ask in asks {
        match ended(&ask, &actions, &ids, item_ended, ctx.now) {
            Some(closed) if write => {
                close(&state, ask, closed).map_err(fail)?;
            }
            Some(_) => {}
            None => open.push(ask),
        }
    }
    if write {
        let (closed, _) = read_dir(&closed_dir(&state), &ctx.host, &[], ctx.now);
        for ask in closed {
            let at = ask.closed.as_ref().and_then(|c| output::parse_timestamp(&c.at));
            if at.is_some_and(|at| at + KEEP_CLOSED < ctx.now) {
                let _ = std::fs::remove_file(file(&closed_dir(&state), &ask.id));
            }
        }
    }
    Ok(Settled { open, refused })
}

/// The closed asks, newest first.
pub fn closed(ctx: &Context) -> (Vec<Ask>, Vec<Refused>) {
    let (mut asks, refused) = read_dir(&closed_dir(&ctx.state_dir()), &ctx.host, &[], ctx.now);
    asks.sort_by(|a, b| {
        let at = |x: &Ask| x.closed.as_ref().map(|c| c.at.clone()).unwrap_or_default();
        at(b).cmp(&at(a))
    });
    (asks, refused)
}

/// What `grove ask add` filed.
pub struct Added {
    pub ask: Ask,
    /// It replaced an open ask with the same slug filed the same day.
    pub replaced: bool,
}

/// Nothing outside a pot run may file an ask: the refusal, when `POT_POLICY` is set (Decision 10).
pub fn refuse_in_pot(what: &str) -> Result<()> {
    if std::env::var_os("POT_POLICY").is_some() {
        return Err(Error::new(format!(
            "grove is inside a pot run (POT_POLICY is set): {what} changes no ask there; an ask is a command you run \
             as yourself, outside the sandbox"
        ))
        .try_("ask the lead on the host to file it, if it agrees"));
    }
    Ok(())
}

/// Validate `input` (`grove-ask/1`) and file it.
pub fn add(ctx: &Context, production: &[(String, PathBuf)], input: &[u8]) -> Result<Added> {
    refuse_in_pot("grove ask add")?;
    let rejected = |why: String| Error::new(format!("ask rejected: {why}")).try_("grove ask add --help");
    let value: Value = serde_json::from_slice(input)
        .map_err(|e| rejected(format!("not JSON ({e}); an ask is a grove-ask/1 JSON object")))?;
    let f = fields(&value, &ctx.host, production, Mode::Add).map_err(rejected)?;
    let expires = output::parse_timestamp(&f.expires).expect("checked");
    if expires <= ctx.now {
        return Err(rejected(format!("expires {} is not in the future", f.expires)));
    }
    if expires > ctx.now + MAX_LIFE {
        return Err(rejected(format!(
            "expires {} is more than 7 days away; every ask expires within 7 days",
            f.expires
        )));
    }
    let now = output::timestamp(ctx.now);
    let ask = Ask {
        ask: VERSION,
        id: format!("ask:{}:{}-{}", ctx.host, &now[..10], f.slug),
        slug: f.slug,
        title: f.title,
        why: f.why,
        requested_by: f.requested_by,
        host: f.host,
        steps: f.steps,
        ends_when: f.ends_when,
        expires: f.expires,
        filed: Filed {
            at: now,
            user: crate::log::who(),
            claudecode: std::env::var_os("CLAUDECODE").is_some(),
            rex_block: std::env::var_os("REX_BLOCK").is_some(),
        },
        closed: None,
    };
    let state = ctx.state_dir();
    let _lock = lock(&state)?;
    let settled = settle_locked(ctx, production, &|_| None, true)?;
    let replaced = settled.open.iter().any(|a| a.id == ask.id);
    let others = settled.open.iter().filter(|a| a.id != ask.id).count();
    if others >= MAX_OPEN {
        return Err(Error::new(format!(
            "ask rejected: there are already {MAX_OPEN} open asks, the most grove keeps"
        ))
        .try_("grove ask list"));
    }
    write(&dir(&state), &ask).map_err(|e| {
        Error::new(format!("cannot save the ask in {}: {e}", dir(&state).display()))
            .try_(format!("ls -ld {}", dir(&state).display()))
    })?;
    Ok(Added { ask, replaced })
}

/// The open or closed ask `handle` names: its full id, or 4 or more hex digits of its handle.
pub fn find(ctx: &Context, handle: &str, open: &[Ask]) -> Result<Ask> {
    let (closed, _) = closed(ctx);
    let all: Vec<&Ask> = open.iter().chain(&closed).collect();
    if let Some(ask) = all.iter().find(|a| a.id == handle) {
        return Ok((*ask).clone());
    }
    let not_found = || Error::new(format!("no ask {handle}")).try_("grove ask list --all");
    let hex = handle.len() >= 4 && handle.bytes().all(|b| b.is_ascii_hexdigit());
    if !hex {
        return Err(not_found());
    }
    let handle = handle.to_ascii_lowercase();
    let ids: BTreeSet<&str> = all
        .iter()
        .filter(|a| crate::inbox::digest(a.id.as_bytes()).starts_with(&handle))
        .map(|a| a.id.as_str())
        .collect();
    match ids.len() {
        1 => Ok((*all.iter().find(|a| ids.contains(a.id.as_str())).expect("one")).clone()),
        0 => Err(not_found()),
        n => Err(
            Error::new(format!("{handle} names {n} asks; give more of the handle"))
                .try_("grove ask list --all"),
        ),
    }
}

/// Withdraw (an agent: `CLAUDECODE` is set) or decline (a person) the open ask `handle` names.
pub fn remove(
    ctx: &Context,
    production: &[(String, PathBuf)],
    handle: &str,
    why: Option<&str>,
) -> Result<Ask> {
    refuse_in_pot("grove ask rm")?;
    if let Some(why) = why
        && (why.chars().any(hides_text) || why.chars().count() > WHY_MAX)
    {
        return Err(Error::new(format!(
            "--why must be one plain line of at most {WHY_MAX} characters"
        ))
        .try_("grove ask rm --help"));
    }
    let state = ctx.state_dir();
    let _lock = lock(&state)?;
    let settled = settle_locked(ctx, production, &|_| None, true)?;
    let ask = find(ctx, handle, &settled.open)?;
    if ask.closed.is_some() {
        return Err(
            Error::new(format!("{} is already closed: {}", ask.id, ask.status_text()))
                .try_(format!("grove ask status {}", ask.id)),
        );
    }
    let how = if std::env::var_os("CLAUDECODE").is_some() {
        "withdrawn"
    } else {
        "declined"
    };
    let closed = Closed {
        how: how.into(),
        at: output::timestamp(ctx.now),
        why: why.map(str::to_string),
        exit: None,
    };
    close(&state, ask, closed).map_err(|e| {
        Error::new(format!("cannot close the ask in {}: {e}", dir(&state).display()))
            .try_(format!("ls -l {}", dir(&state).display()))
    })
}

/// Is the open ask `id` still the one shown: on file, at rev `rev`, and not expired? Checked before each of its
/// steps runs, so an ask changed, withdrawn or expired after the person saw it runs nothing more.
pub fn still_shown(
    ctx: &Context,
    production: &[(String, PathBuf)],
    id: &str,
    rev: &str,
) -> std::result::Result<(), String> {
    let asks = dir(&ctx.state_dir());
    trusted(&asks).map_err(|why| format!("{id}: its directory {} is {why}", asks.display()))?;
    let path = file(&asks, id);
    let ask = read_one(&path, &ctx.host, production, SystemTime::now())
        .map_err(|why| format!("{id} is no longer open as shown: {why}"))?;
    if ask.rev() != rev {
        return Err(format!(
            "{id} changed after it was shown: it is now rev {}, not {rev}",
            ask.rev()
        ));
    }
    if output::parse_timestamp(&ask.expires).is_none_or(|e| e <= SystemTime::now()) {
        return Err(format!("{id} expired at {}", ask.expires));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(dir: &Path) -> Context {
        Context {
            home: dir.to_path_buf(),
            host: "testhost".into(),
            now: SystemTime::now(),
            json: false,
            agent: None,
        }
    }

    fn input(dir: &Path, argv: &[&str]) -> Vec<u8> {
        json!({
            "ask": 1, "slug": "s", "title": "t", "why": "w", "requested_by": { "agent": "claude" },
            "host": "testhost",
            "steps": [{ "argv": argv, "cwd": dir.display().to_string(), "class": "read" }],
            "expires": output::timestamp(SystemTime::now() + Duration::from_secs(3600)),
        })
        .to_string()
        .into_bytes()
    }

    /// The check `act::run` makes before each step of an ask: an ask edited, replaced or withdrawn after it was
    /// shown runs nothing more.
    #[test]
    fn an_ask_changed_after_it_was_shown_is_not_still_shown() {
        let home = tempfile::tempdir().unwrap();
        let ctx = ctx(home.path());
        if std::env::var_os("XDG_STATE_HOME").is_some() || std::env::var_os("POT_POLICY").is_some() {
            return; // the state directory is not under this HOME, or grove files nothing here
        }
        let added = add(&ctx, &[], &input(home.path(), &["true"])).unwrap();
        let (id, rev) = (added.ask.id.clone(), added.ask.rev());
        assert_eq!(still_shown(&ctx, &[], &id, &rev), Ok(()));

        add(&ctx, &[], &input(home.path(), &["false"])).unwrap();
        assert!(
            still_shown(&ctx, &[], &id, &rev)
                .unwrap_err()
                .contains("changed after it was shown")
        );

        let now = add(&ctx, &[], &input(home.path(), &["true"])).unwrap().ask.rev();
        assert_eq!(now, rev, "the same steps are the same rev");
        let path = file(&dir(&ctx.state_dir()), &id);
        let edited = std::fs::read_to_string(&path)
            .unwrap()
            .replace("\"true\"", "\"sh\"");
        std::fs::write(&path, edited).unwrap();
        assert!(
            still_shown(&ctx, &[], &id, &rev)
                .unwrap_err()
                .contains("changed after it was shown")
        );

        remove(&ctx, &[], &id, None).unwrap();
        assert!(
            still_shown(&ctx, &[], &id, &rev)
                .unwrap_err()
                .contains("no longer open")
        );
    }

    /// A foreign owner cannot be made without root: the rule itself.
    #[test]
    fn whom_grove_trusts() {
        assert_eq!(trust(1000, 0o100_600, 1000), Ok(()));
        assert_eq!(trust(1000, 0o40_700, 1000), Ok(()));
        assert_eq!(
            trust(1000, 0o100_644, 1000),
            Ok(()),
            "readable by others is not writable"
        );
        assert!(
            trust(0, 0o100_600, 1000)
                .unwrap_err()
                .contains("not owned by you")
        );
        assert!(
            trust(1001, 0o40_700, 1000)
                .unwrap_err()
                .contains("not owned by you")
        );
        for mode in [0o100_620, 0o100_602, 0o40_770, 0o40_777] {
            assert!(
                trust(1000, mode, 1000)
                    .unwrap_err()
                    .contains("group- or world-writable"),
                "{mode:o}"
            );
        }
    }

    #[test]
    fn what_hides_text() {
        for c in ['\u{7}', '\n', '\u{1b}', '\u{202e}', '\u{2066}', '\u{200f}'] {
            assert!(hides_text(c), "{c:?}");
        }
        for c in ['a', ' ', 'é', '…'] {
            assert!(!hides_text(c), "{c:?}");
        }
    }
}
