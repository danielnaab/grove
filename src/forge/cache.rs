//! grove's forge cache: `$XDG_STATE_HOME/grove/forge/NAME.json` (forge note §7).
//!
//! - Directory `0700`, files `0600`: it holds private repositories' PR titles, which are not secrets but are not for
//!   every reader. It holds no credential: keys are request paths and queries, and `facts` are parsed, reduced
//!   values, never a raw body. It is safe to delete; losing it costs one full refresh.
//! - `{"schema": "grove-forge-cache/1", "refreshed_at", "refresh": {result, error?, blocked_until?}, "entries":
//!   {KEY: {etag?, fetched_at, checked_at, status, facts?, next?, error?}}}`. `fetched_at` is the last 200;
//!   `checked_at` the last 200 or 304, and it is the fact's `observed_at`. `next` is the next page's key.
//! - Writes are atomic (a temporary file, then a rename). A refresh holds `forge/NAME.lock` (created exclusively);
//!   a lock older than two minutes is stale and is taken over. An unreadable cache is an empty one.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SCHEMA: &str = "grove-forge-cache/1";
const STALE_LOCK: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Cache {
    pub schema: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refreshed_at: Option<String>,
    #[serde(default)]
    pub refresh: Refresh,
    #[serde(default)]
    pub entries: BTreeMap<String, Entry>,
}

/// How the last refresh went.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Refresh {
    /// `ok` or `failed`; empty before the first refresh.
    pub result: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// A rate limit: no request to this forge before then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_until: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<String>,
    pub checked_at: String,
    pub status: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    /// Why the last request for it failed, when it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub fn dir(state_dir: &Path) -> PathBuf {
    state_dir.join("forge")
}

fn file(state_dir: &Path, name: &str) -> PathBuf {
    dir(state_dir).join(format!("{name}.json"))
}

impl Cache {
    /// The cache for forge `name`, or an empty one when there is none or it cannot be read.
    pub fn load(state_dir: &Path, name: &str) -> Cache {
        std::fs::read(file(state_dir, name))
            .ok()
            .and_then(|b| serde_json::from_slice::<Cache>(&b).ok())
            .filter(|c| c.schema == SCHEMA)
            .unwrap_or_else(Cache::empty)
    }

    pub fn empty() -> Cache {
        Cache {
            schema: SCHEMA.into(),
            ..Cache::default()
        }
    }

    pub fn refreshed_at(&self) -> Option<SystemTime> {
        self.refreshed_at
            .as_deref()
            .and_then(crate::output::parse_timestamp)
    }

    pub fn blocked_until(&self) -> Option<SystemTime> {
        self.refresh
            .blocked_until
            .as_deref()
            .and_then(crate::output::parse_timestamp)
    }

    /// Save atomically, with the directory `0700` and the file `0600`.
    pub fn save(&self, state_dir: &Path, name: &str) -> std::io::Result<()> {
        let dir = dir(state_dir);
        private_dir(&dir)?;
        let tmp = dir.join(format!("{name}.json.{}", std::process::id()));
        let json = serde_json::to_vec_pretty(self).expect("the cache serializes");
        let mut f = private_file(&tmp)?;
        f.write_all(&json)?;
        f.sync_all()?;
        std::fs::rename(&tmp, file(state_dir, name))
    }
}

pub(crate) fn private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

/// A file opened for writing, created `0600`, its contents kept (a lock file).
pub(crate) fn private_file_keep(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)
}

pub(crate) fn private_file(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
}

/// A refresh's lock on one forge's cache: `forge/NAME.lock`, removed when dropped.
pub struct Lock(PathBuf);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Whether the lock was free, or another refresh held it until it finished (or until `deadline`).
pub enum Locked {
    Free(Lock),
    /// Another refresh held it; it is ours now, and the cache may be newer than when we looked.
    Waited(Lock),
    /// Still held at the deadline.
    Busy,
}

/// Take the lock on forge `name`'s cache, waiting for another refresh up to `deadline`.
pub fn lock(state_dir: &Path, name: &str, deadline: Instant) -> Locked {
    let dir = dir(state_dir);
    if private_dir(&dir).is_err() {
        return Locked::Busy;
    }
    let path = dir.join(format!("{name}.lock"));
    let mut waited = false;
    loop {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut f) => {
                let _ = writeln!(f, "{}", std::process::id());
                let lock = Lock(path);
                return if waited {
                    Locked::Waited(lock)
                } else {
                    Locked::Free(lock)
                };
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let stale = std::fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age > STALE_LOCK);
                if stale {
                    let _ = std::fs::remove_file(&path);
                    continue;
                }
                if Instant::now() >= deadline {
                    return Locked::Busy;
                }
                waited = true;
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => return Locked::Busy,
        }
    }
}
