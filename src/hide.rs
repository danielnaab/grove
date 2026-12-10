//! Hidden items: `$XDG_STATE_HOME/grove/hidden.json` (`docs/concepts/inbox.md` §5). A preference, safe to delete.
//!
//! - `snooze` hides an item until a time or until its `rev` changes, whichever comes first.
//! - `dismiss` hides it until its `rev` changes.
//!
//! An entry is dropped when it expires, when the item's `rev` differs from the stored one, and when a refresh whose
//! source read fine no longer produces the item. Writes are read-modify-write under `hidden.json.lock` (created
//! exclusively) and an atomic rename, so concurrent grove processes keep each other's entries.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::output;

const FILE: &str = "hidden.json";
const VERSION: u32 = 1;
/// A lock older than this was left by a process that died: it is taken over.
const STALE_LOCK: Duration = Duration::from_secs(30);

/// How a run in a scratch workspace under a temporary directory is hidden: by default, by a rule, not by an entry
/// in `hidden.json` (`docs/concepts/inbox.md` §12).
pub const SCRATCH: &str = "scratch";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// `snooze` or `dismiss`; `scratch` for a run in a scratch workspace (never stored).
    pub how: String,
    pub rev: String,
    /// When a snooze ends (RFC 3339, UTC); `null` for a dismissal.
    pub until: Option<String>,
    pub at: String,
}

impl Entry {
    /// Whether this entry still hides an item whose rev is `rev`, as of `now`.
    pub fn hides(&self, rev: &str, now: SystemTime) -> bool {
        self.rev == rev
            && self
                .until
                .as_deref()
                .is_none_or(|u| output::parse_timestamp(u).is_some_and(|until| until > now))
    }

    /// `snoozed until 2026-12-02T16:05:00Z, or until it changes`, `dismissed until it changes (rev …)`.
    pub fn display(&self) -> String {
        if self.how == SCRATCH {
            return "a scratch workspace under a temporary directory, hidden by default".into();
        }
        match &self.until {
            Some(until) => format!("snoozed until {until}, or until it changes"),
            None => format!("dismissed until it changes (rev {})", self.rev),
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Hidden {
    pub hidden: u32,
    #[serde(default)]
    pub items: BTreeMap<String, Entry>,
}

fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

/// The hidden items, or none when the file is missing or unreadable (it is only a preference).
pub fn load(dir: &Path) -> Hidden {
    std::fs::read(path(dir))
        .ok()
        .and_then(|b| serde_json::from_slice::<Hidden>(&b).ok())
        .filter(|h| h.hidden == VERSION)
        .unwrap_or_default()
}

/// Change the file under its lock: load, apply `change`, and replace the file atomically when `change` says it
/// changed something.
pub fn update(dir: &Path, change: impl FnOnce(&mut Hidden) -> bool) -> Result<()> {
    let fail = |e: std::io::Error| {
        Error::new(format!("cannot save {}: {e}", path(dir).display()))
            .try_(format!("ls -ld {}", dir.display()))
    };
    std::fs::create_dir_all(dir).map_err(fail)?;
    let _lock = Lock::take(dir.join(format!("{FILE}.lock")))?;
    let mut hidden = load(dir);
    hidden.hidden = VERSION;
    if !change(&mut hidden) {
        return Ok(());
    }
    let tmp = dir.join(format!("{FILE}.{}.tmp", std::process::id()));
    let json = serde_json::to_vec_pretty(&hidden).expect("hidden.json serializes");
    std::fs::write(&tmp, json).map_err(fail)?;
    std::fs::rename(&tmp, path(dir)).map_err(fail)
}

/// A lock file (`hidden.json.lock`, `asks.lock`), created exclusively and removed on drop.
pub(crate) struct Lock(PathBuf);

impl Lock {
    /// Take the lock `file`, waiting up to 5 seconds for another grove; one older than 30 seconds is taken over.
    pub(crate) fn take(file: PathBuf) -> Result<Lock> {
        let dir = file.parent().unwrap_or(Path::new("/")).to_path_buf();
        let start = Instant::now();
        loop {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&file)
            {
                Ok(_) => return Ok(Lock(file)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let stale = std::fs::metadata(&file)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|m| m.elapsed().ok())
                        .is_some_and(|age| age > STALE_LOCK);
                    if stale {
                        let _ = std::fs::remove_file(&file);
                        continue;
                    }
                    if start.elapsed() > Duration::from_secs(5) {
                        return Err(Error::new(format!(
                            "{} is held by another grove; it is removed when that grove exits",
                            file.display()
                        ))
                        .try_(format!("ls -l {}", file.display())));
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(e) => {
                    return Err(Error::new(format!("cannot take {}: {e}", file.display()))
                        .try_(format!("ls -ld {}", dir.display())));
                }
            }
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Hide the item `id` with `entry` (`grove snooze`, `grove dismiss`, and the dashboard's `s`, `S` and `d`).
pub fn set(dir: &Path, id: &str, entry: &Entry) -> Result<()> {
    update(dir, |h| {
        h.items.insert(id.to_string(), entry.clone());
        true
    })
}

/// Show the item `id` again (`grove unhide`, the dashboard's `u`); whether it was hidden.
pub fn remove(dir: &Path, id: &str) -> Result<bool> {
    let mut removed = false;
    update(dir, |h| {
        removed = h.items.remove(id).is_some();
        removed
    })?;
    Ok(removed)
}

/// A snooze until `now + duration`.
pub fn snooze(rev: &str, now: SystemTime, duration: Duration) -> Entry {
    Entry {
        how: "snooze".into(),
        rev: rev.into(),
        until: Some(output::timestamp(now + duration)),
        at: output::timestamp(now),
    }
}

/// A dismissal, until the rev changes.
pub fn dismiss(rev: &str, now: SystemTime) -> Entry {
    Entry {
        how: "dismiss".into(),
        rev: rev.into(),
        until: None,
        at: output::timestamp(now),
    }
}

/// Whether `entry` (for item `id`) is spent: it expired, its item's rev changed, or its item ended. `current` is
/// the item's rev when the inbox has it; `source_ok` says whether the source that would produce it read fine (an
/// unread source is not an ended item).
pub fn spent(entry: &Entry, current: Option<&str>, source_ok: bool, now: SystemTime) -> bool {
    match current {
        Some(rev) => !entry.hides(rev, now),
        None => {
            source_ok
                || entry
                    .until
                    .as_deref()
                    .and_then(output::parse_timestamp)
                    .is_some_and(|until| until <= now)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> SystemTime {
        output::parse_timestamp(text).unwrap()
    }

    #[test]
    fn what_hides_and_what_is_spent() {
        let now = at("2026-12-01T12:00:00Z");
        let snoozed = snooze("r1", now, Duration::from_secs(3600));
        assert!(snoozed.hides("r1", now));
        assert!(!snoozed.hides("r2", now), "a new rev shows the item");
        assert!(!snoozed.hides("r1", at("2026-12-01T13:00:00Z")), "expired");
        let dismissed = dismiss("r1", now);
        assert!(dismissed.hides("r1", at("2030-01-01T00:00:00Z")));

        assert!(!spent(&dismissed, Some("r1"), true, now));
        assert!(spent(&dismissed, Some("r2"), true, now));
        assert!(spent(&dismissed, None, true, now), "ended");
        assert!(!spent(&dismissed, None, false, now), "unknown is not ended");
        assert!(
            spent(&snoozed, None, false, at("2026-12-02T00:00:00Z")),
            "expired, unknown"
        );
    }

    #[test]
    fn update_keeps_other_entries_and_removes_its_lock() {
        let dir = tempfile::tempdir().unwrap();
        let now = SystemTime::now();
        update(dir.path(), |h| {
            h.items.insert("a".into(), dismiss("1", now)).is_none()
        })
        .unwrap();
        update(dir.path(), |h| {
            h.items.insert("b".into(), dismiss("2", now)).is_none()
        })
        .unwrap();
        let hidden = load(dir.path());
        assert_eq!(hidden.items.len(), 2);
        assert_eq!(hidden.hidden, 1);
        assert!(!dir.path().join("hidden.json.lock").exists());
    }
}
