//! grove's saved inbox: `$XDG_STATE_HOME/grove/inbox.json`, the last full read's inbox, so `grove inbox --cached`
//! can print it without reading any source (Rex's picker opens on it while a full read refreshes it).
//!
//! - `{"schema": "grove-inbox-cache/1", "names": {REPO: NAME}, "inbox": INBOX}`: INBOX is the body of
//!   `grove inbox --all --json` as that read derived it, every item with its facts; `names` are the repositories'
//!   names, which the JSON leaves out and the housekeeping lines show.
//! - Written atomically (a temporary file, then a rename), the file `0600`: it holds private repositories' pull
//!   request titles, as the forge cache does. It is safe to delete; losing it costs one full read.
//! - Reading it marks the hidden items again, from `hidden.json` as it is now, so a snooze or dismissal after the
//!   read still applies. It never prunes `hidden.json`: the saved items may be older than its entries.
//! - A full read holds `inbox.lock` (an exclusive `flock`, never removed) while it reads and saves, so one runs at a
//!   time per state directory. The kernel releases it when the process ends, however it ends: no stale lock.
//! - Inside a pot run (`POT_POLICY` set) it is neither read nor written, nor is the lock taken: it holds forge
//!   facts, and grove reads no forge cache there (`commands::inbox::obtain`).
//! - It is only a view. `grove do ID --rev REV` derives the inbox again and refuses an item that ended or changed.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use rustix::fs::FlockOperation;
use serde::{Deserialize, Deserializer, Serialize};

use super::{HiddenCount, Inbox};
use crate::context::Context;

pub const SCHEMA: &str = "grove-inbox-cache/1";
const FILE: &str = "inbox.json";
const LOCK: &str = "inbox.lock";

pub fn path(state_dir: &Path) -> PathBuf {
    state_dir.join(FILE)
}

/// grove's inbox lock, held by a full read while it reads and saves.
#[derive(Debug)]
pub enum Lock {
    /// Held by this process until dropped.
    Held(std::fs::File),
    /// Another process holds it (`try_take` only).
    Busy,
    /// The lock file could not be opened (no state directory can be made): the read goes on without it.
    Unavailable,
}

impl Lock {
    fn file(ctx: &Context) -> Option<std::fs::File> {
        let dir = ctx.state_dir();
        std::fs::create_dir_all(&dir).ok()?;
        crate::forge::cache::private_file_keep(&dir.join(LOCK)).ok()
    }

    /// Take the lock if no other process holds it.
    pub fn try_take(ctx: &Context) -> Lock {
        Lock::flock(ctx, FlockOperation::NonBlockingLockExclusive)
    }

    /// Take the lock, waiting for the process that holds it.
    pub fn take(ctx: &Context) -> Lock {
        Lock::flock(ctx, FlockOperation::LockExclusive)
    }

    fn flock(ctx: &Context, how: FlockOperation) -> Lock {
        let Some(file) = Lock::file(ctx) else {
            return Lock::Unavailable;
        };
        match rustix::fs::flock(&file, how) {
            Ok(()) => Lock::Held(file),
            Err(e) if e == rustix::io::Errno::WOULDBLOCK => Lock::Busy,
            Err(_) => Lock::Unavailable,
        }
    }
}

#[derive(Serialize)]
struct Out<'a> {
    schema: &'static str,
    names: BTreeMap<&'a str, &'a str>,
    inbox: &'a Inbox,
}

#[derive(Deserialize)]
struct In {
    schema: String,
    #[serde(default)]
    names: BTreeMap<String, String>,
    inbox: Inbox,
}

/// Save a full read's inbox (every item, hidden ones too, before any address narrows it). Best effort: a read
/// that cannot save still printed what it read.
pub fn save(ctx: &Context, inbox: &Inbox) -> std::io::Result<()> {
    let dir = ctx.state_dir();
    std::fs::create_dir_all(&dir)?;
    let names = inbox
        .items
        .iter()
        .filter_map(|i| Some((i.repo.as_deref()?, i.repo_name.as_deref()?)))
        .collect();
    let json = serde_json::to_vec_pretty(&Out {
        schema: SCHEMA,
        names,
        inbox,
    })
    .expect("the inbox serializes");
    let tmp = dir.join(format!("{FILE}.{}.tmp", std::process::id()));
    let mut f = crate::forge::cache::private_file(&tmp)?;
    f.write_all(&json)?;
    f.sync_all()?;
    std::fs::rename(&tmp, path(&dir))
}

/// The saved inbox, with its items' hidden marks as `hidden.json` has them now and counted again; none when there is
/// none, it cannot be read, or it was saved for another host.
pub fn load(ctx: &Context) -> Option<Inbox> {
    let bytes = std::fs::read(path(&ctx.state_dir())).ok()?;
    let saved: In = serde_json::from_slice(&bytes).ok()?;
    if saved.schema != SCHEMA || saved.inbox.host != ctx.host {
        return None;
    }
    let mut inbox = saved.inbox;
    inbox.cached = true;
    for item in &mut inbox.items {
        item.repo_name = item.repo.as_ref().and_then(|r| saved.names.get(r)).cloned();
    }
    super::mark_hidden(ctx, &mut inbox.items);
    inbox.hidden = HiddenCount::of(&inbox.items);
    inbox.recount();
    Some(inbox)
}

/// A field that holds one of grove's fixed words (`&'static str`). Named, so that serde's derive does not take the
/// field for a string borrowed from the input, which `'static` would demand of every reader.
pub type Word = &'static str;

/// A string read back into a field that holds a `&'static str` (an item's kind, verb, group, tier): each distinct
/// string is leaked once and shared, which bounds the leak by the few words grove uses there.
pub fn interned<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Word, D::Error> {
    static WORDS: OnceLock<Mutex<BTreeSet<&'static str>>> = OnceLock::new();
    let text = String::deserialize(deserializer)?;
    let mut words = WORDS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(word) = words.get(text.as_str()) {
        return Ok(word);
    }
    let word: &'static str = Box::leak(text.into_boxed_str());
    words.insert(word);
    Ok(word)
}
