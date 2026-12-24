//! The inbox: what needs a person, as items derived from facts each time (`docs/concepts/inbox.md`).
//!
//! Producers turn facts into items, one module per source: `git` (unpushed, behind, dirty), `runs` (pot runs in
//! review, stops), `pins` (pins behind their provider's latest release), `hosts` (switches, stale reports) and
//! `doctor` (rows pot doctor marks, here and in reports), `plans` (landing plans to sign or land), `release`
//! (providers with unreleased commits), `forge` (pull requests and red CI, from the forge adapters) and `runner` (pot
//! runners' stops, from their published status) and `tasks` (tasks to review, from repository facts' `tasks/1`).
//! Nothing is stored: an item that the producers no longer emit has ended.
//!
//! - `id` says what an item is about (`KIND:HOST:…`), never its state, so it is stable across refreshes.
//! - `short` is the first 6 hex digits of SHA-256 of the id, lengthened while two items share one.
//! - `rev` is the first 12 hex digits of SHA-256 of the canonical JSON of the facts whose change makes the item
//!   new (`serde_json::Value` objects keep their keys sorted, which makes the JSON canonical).
//!
//! Collecting reads only (a forge refresh writes only grove's forge cache); it marks hidden items and drops spent
//! entries from grove's own `hidden.json`. Steps run only through `act` (`grove do`).

pub mod asks;
mod checks;
mod doctor;
pub mod forge;
mod git;
mod hosts;
mod land;
pub mod merge;
mod notes;
mod pins;
mod plans;
mod release;
pub mod row;
mod runner;
mod runs;
pub mod saved;
mod tasks;
pub mod tier;
pub mod words;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::commands::Setup;
use crate::context::Context;
use crate::error::{Error, Result};
use crate::fact::Fact;
use crate::output;
use crate::step::{self, Class, Step};

/// Groups, in the order the inbox shows them.
pub const GROUPS: [&str; 8] = [
    "release", "runs", "repos", "tasks", "checks", "hosts", "forge", "asks",
];

pub use tier::{AGENTS, ELSEWHERE, HOUSEKEEPING, NEEDS_YOU, WAITING_ON};

/// A pull request's or a branch's CI, as one character before the title (`docs/concepts/inbox.md` §15), so it shows
/// even when the title is cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CiMark {
    Success,
    Failure,
    Pending,
    /// No CI, or grove could not read it.
    Unknown,
}

impl CiMark {
    pub fn glyph(self) -> &'static str {
        match self {
            CiMark::Success => "✓",
            CiMark::Failure => "✗",
            CiMark::Pending => "•",
            CiMark::Unknown => "·",
        }
    }
}

/// The CI mark of a `forge.pr` (from its `pull` fact's CI state) or a `forge.ci` (red, always); none for other kinds.
pub fn ci_mark(item: &Item) -> Option<CiMark> {
    match item.kind {
        "forge.ci" => Some(CiMark::Failure),
        "forge.pr" => {
            let state = item
                .facts
                .get("pull")
                .and_then(|f| f.value.as_ref().ok())
                .and_then(|v| v.pointer("/ci/state"))
                .and_then(serde_json::Value::as_str);
            Some(match state {
                Some("success") => CiMark::Success,
                Some("failure") => CiMark::Failure,
                Some("pending") => CiMark::Pending,
                _ => CiMark::Unknown,
            })
        }
        _ => None,
    }
}

/// The title as lists show it: `~` for the home directory, after the CI mark when the item has one.
pub fn list_title(ctx: &Context, item: &Item) -> String {
    let title = tilde_text(ctx, &item.title);
    match ci_mark(item) {
        Some(mark) => format!("{} {title}", mark.glyph()),
        None => title,
    }
}

/// `Deserialize` reads an item back from grove's saved inbox (`saved`); the `&'static str`s are interned there.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub short: String,
    pub rev: String,
    #[serde(deserialize_with = "saved::interned")]
    pub kind: saved::Word,
    /// What running its `next` does, for people: `Push`, `Grant`, `Review run` (§13).
    #[serde(deserialize_with = "saved::interned")]
    pub verb: saved::Word,
    #[serde(deserialize_with = "saved::interned")]
    pub group: saved::Word,
    /// Who acts first (`tier::of`): `needs_you`, `agents`, `elsewhere` or `housekeeping`.
    #[serde(deserialize_with = "saved::interned")]
    pub tier: saved::Word,
    pub title: String,
    /// What happened and what you would do, in a plain sentence or two (§13).
    pub sentence: String,
    /// The repository's identity (`host/owner/name` from its forge remote, else `HOST:PATH`), when the item is
    /// about one.
    pub repo: Option<String>,
    /// When the item's state began, when grove knows it: a commit's time (RFC 3339, UTC), or pot's time as pot
    /// prints it (local, no zone), or a date (`YYYY-MM-DD`: a `task.review`'s `surface_on`).
    pub at: Option<String>,
    pub facts: BTreeMap<String, Fact<Value>>,
    pub class: Class,
    #[serde(rename = "where")]
    pub where_: String,
    pub runs_here: bool,
    pub why_not: Option<String>,
    pub next: Vec<Step>,
    /// Other things to do with the item, from the commands of the tool that owns it (pot's for a run, git's for a
    /// checkout): the dashboard's `.` menu, and `grove do ITEM --alt KEY`. Absent when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternatives: Vec<Alt>,
    /// What a signing step signs, shown before it runs (and what a landing signs: `tags`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signs: Option<Signs>,
    /// How a signing step signs when it signs no file (a release tag): which key, in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signer: Option<String>,
    /// What a merging step merges, shown before it runs (reserved-steps note §1.3): present when a step merges a
    /// pull request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merges: Option<merge::Merges>,
    /// How the item is hidden (`grove snooze`, `grove dismiss`), when it is.
    pub hidden: Option<crate::hide::Entry>,
    #[serde(deserialize_with = "saved::interned")]
    pub ends_when: saved::Word,
    /// The cleanup item (`git.worktrees`) this item is folded into: it is about an old worktree, and is listed
    /// there, not on its own. Its id still works everywhere.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folded_into: Option<String>,
    /// The repository's name, for the housekeeping lines.
    #[serde(skip)]
    pub repo_name: Option<String>,
    /// The alternative this item stands for, when it is one (`Item::choose`): its `next` is that alternative's.
    #[serde(skip)]
    pub chosen: Option<&'static str>,
    /// A step grove ran on it since its facts were read (a saved inbox, or forge facts from the cache): what the
    /// item shows may be the state before it. Set by `overlay`, never saved; absent when there is none.
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub acted: Option<Acted>,
}

/// The newest action that may have changed an item, done after the item's facts were read: the person sees "done
/// N ago · confirming" until a fresh read ends the item or shows it as it is. Only a run whose every step exited 0
/// and that has a step above `read` counts: a read changes nothing, and a failed step may have done nothing.
#[derive(Debug, Clone, Serialize)]
pub struct Acted {
    /// When its last step ended (RFC 3339, UTC).
    pub at: String,
    /// The action log's id of that step.
    pub action: String,
    /// The highest class among its steps.
    pub class: String,
}

impl Acted {
    /// `done 2m ago · confirming`.
    pub fn display(&self, now: SystemTime) -> String {
        let ago = crate::output::parse_timestamp(&self.at)
            .map_or_else(|| self.at.clone(), |at| crate::output::age(now, at));
        format!("done {ago} · confirming")
    }
}

/// Mark each item with the newest action that ran on it after its facts were read (`Acted`). An item's facts were
/// read at `read_at(item)`, except a forge item's, which are as old as the forge cache they came from.
pub fn overlay(items: &mut [Item], actions: &[crate::log::Action], read_at: impl Fn(&Item) -> SystemTime) {
    let done = done_actions(actions);
    for item in items.iter_mut() {
        let read = if item.kind.starts_with("forge.") {
            item.facts
                .values()
                .map(|f| f.observed_at)
                .max()
                .unwrap_or_else(|| read_at(item))
        } else {
            read_at(item)
        };
        item.acted = done
            .iter()
            .find(|(id, at, _)| *id == item.id && *at > read)
            .map(|(_, _, acted)| acted.clone());
    }
}

/// The runs in the log that may have changed something, newest first: (item, when it ended, the mark).
fn done_actions(actions: &[crate::log::Action]) -> Vec<(&str, SystemTime, Acted)> {
    // `TIME-PID-N`: the steps of one run share the PID and number on from the first.
    let parts = |a: &crate::log::Action| -> Option<(String, u64)> {
        let mut it = a.action.rsplitn(3, '-');
        let n = it.next()?.parse().ok()?;
        let pid = it.next()?.to_string();
        Some((pid, n))
    };
    let rank = |class: &str| match class {
        "read" => 0,
        "local" => 1,
        _ => 2,
    };
    let mut out = Vec::new();
    for last in actions {
        let (Some(step), Some(of), Some(end)) = (last.step, last.of, &last.end) else {
            continue;
        };
        if step != of || end.exit != Some(0) {
            continue;
        }
        let Some((pid, n)) = parts(last) else {
            continue;
        };
        let first = n.saturating_sub(of - 1);
        let steps: Vec<&crate::log::Action> = actions
            .iter()
            .filter(|a| a.item == last.item)
            .filter(|a| parts(a).is_some_and(|(p, k)| p == pid && (first..=n).contains(&k)))
            .collect();
        let ok = steps
            .iter()
            .all(|a| a.end.as_ref().is_some_and(|e| e.exit == Some(0)));
        let class = steps
            .iter()
            .filter_map(|a| a.class.as_deref())
            .max_by_key(|c| rank(c))
            .unwrap_or("read");
        let Some(at) = crate::output::parse_timestamp(&end.ended_at) else {
            continue;
        };
        if ok && rank(class) > 0 {
            out.push((
                last.item.as_str(),
                at,
                Acted {
                    at: end.ended_at.clone(),
                    action: last.action.clone(),
                    class: class.to_string(),
                },
            ));
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.1));
    out
}

/// Another thing to do with an item: a key for `grove do ITEM --alt KEY`, a verb for people, and its steps, by the
/// same rules as `next` (a producer assigns each step's class).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alt {
    /// `review`, `log`, `discard`: unique within the item.
    #[serde(deserialize_with = "saved::interned")]
    pub key: saved::Word,
    #[serde(deserialize_with = "saved::interned")]
    pub verb: saved::Word,
    /// The highest of the steps' classes.
    pub class: Class,
    pub next: Vec<Step>,
}

impl Alt {
    pub fn new(key: &'static str, verb: &'static str, next: Vec<Step>) -> Alt {
        Alt {
            key,
            verb,
            class: step::class_of(&next),
            next,
        }
    }
}

impl Item {
    /// The item as its alternative `key` would run it: that alternative's verb, steps and class, with nothing
    /// signed (an alternative never signs a file). `grove do ITEM --alt KEY` and the dashboard's menu run this, so
    /// the confirm policy, the header and the log are the same as for `next`. None when the item has no such key.
    pub fn choose(&self, key: &str) -> Option<Item> {
        let alt = self.alternatives.iter().find(|a| a.key == key)?;
        let mut item = self.clone();
        item.verb = alt.verb;
        item.next.clone_from(&alt.next);
        item.class = alt.class;
        item.signs = None;
        if alt.class != Class::Sign {
            item.signer = None;
        }
        item.alternatives = Vec::new();
        item.chosen = Some(alt.key);
        item.merges = merge::merges(item.kind, &item.facts, &item.next);
        if item.why_not.as_deref() == Some(MANUAL) && alt.class != Class::Manual {
            item.why_not = None;
        } else if item.why_not.is_none() && alt.class == Class::Manual {
            item.why_not = Some(MANUAL.into());
        }
        item.runs_here = item.why_not.is_none();
        Some(item)
    }

    /// The item as Land runs it: itself when Land is Enter's action, else its `land` alternative. None when it is
    /// no pull request grove can land.
    pub fn land(&self) -> Option<Item> {
        if self.kind != "forge.pr" {
            return None;
        }
        if self.verb == "Land" && self.chosen.is_none() {
            return Some(self.clone());
        }
        if self.chosen == Some("land") {
            return Some(self.clone());
        }
        self.choose("land")
    }

    /// Whether this is a pull request's Land, which may run with other Lands under one `y`: each is one push of a
    /// shown SHA.
    pub fn is_land(&self) -> bool {
        self.kind == "forge.pr" && self.verb == "Land" && self.class == Class::Push
    }

    /// The item as Merge runs it: itself when Merge is Enter's action, else its `merge` alternative. None when it
    /// offers no Merge.
    pub fn merge(&self) -> Option<Item> {
        if self.is_merge() {
            return Some(self.clone());
        }
        if self.kind != "forge.pr" {
            return None;
        }
        self.choose("merge")
    }

    /// Whether this is a pull request's Merge, which may run with other Lands and Merges under one `y`: each merges
    /// the head SHA it shows (reserved-steps note §1.4).
    pub fn is_merge(&self) -> bool {
        self.kind == "forge.pr" && self.verb == "Merge" && self.merges.is_some()
    }

    /// What marking a pull request runs (`m`, then Enter): Enter's Merge or Land, else its Land alternative.
    pub fn land_or_merge(&self) -> Option<Item> {
        if self.is_merge() {
            return Some(self.clone());
        }
        self.land()
    }

    /// The repositories a step on it may change: its own, and those its landing plan's entries name (`merge
    /// HOST/OWNER/NAME#PR …`, `tag HOST/OWNER/NAME vX.Y.Z …`). What `grove do` reads again after the step.
    pub fn touches(&self) -> Vec<String> {
        let mut repos: Vec<String> = self.repo.iter().cloned().collect();
        let entries = self
            .facts
            .get("entries")
            .and_then(|f| f.value.as_ref().ok())
            .and_then(Value::as_array);
        for entry in entries.into_iter().flatten().filter_map(Value::as_str) {
            if let Some(repo) = entry.split_whitespace().nth(1) {
                let repo = repo.split('#').next().unwrap_or(repo).to_string();
                if !repos.contains(&repo) {
                    repos.push(repo);
                }
            }
        }
        repos
    }

    /// The keys of its alternatives, for an error that names them.
    pub fn alt_keys(&self) -> String {
        self.alternatives
            .iter()
            .map(|a| a.key)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Why a manual step does not run here.
const MANUAL: &str = "a step is for a person to do";

/// What a producer makes; `collect` adds the handles, class and where it may run.
pub struct Draft {
    /// The host the item's steps run on, when it is not this one (another host's report).
    pub host: Option<String>,
    pub kind: &'static str,
    pub group: &'static str,
    /// The parts after the kind's prefix and the host: `PATH:BRANCH`, `ID:STARTED`; empty for `report:HOST`.
    pub id: String,
    pub title: String,
    pub repo: Option<String>,
    pub at: Option<String>,
    pub facts: BTreeMap<String, Fact<Value>>,
    /// The facts whose change makes the item new.
    pub rev: Value,
    pub next: Vec<Step>,
    /// The verb, when it is not the kind's (a pull request to land: `Land`).
    pub verb: Option<&'static str>,
    /// Other things to do with it (the dashboard's `.` menu).
    pub also: Vec<Alt>,
    /// How a signing step signs, in words, when no file is signed (a release tag: which key).
    pub signer: Option<String>,
    /// Why no step may run here, when the producer knows (a production repository).
    pub blocked: Option<String>,
    pub signs: Option<Signs>,
    pub ends_when: &'static str,
}

/// What a signing step signs (inbox note §3): the file and its SHA-256 as observed, whether it is byte-identical
/// to its checkout's `HEAD` blob, the namespace and the key's path, and what the file asks for. `grove do` signs
/// only when the file still has this digest and still equals `HEAD`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signs {
    pub file: std::path::PathBuf,
    pub sha256: String,
    pub matches_head: bool,
    #[serde(deserialize_with = "saved::interned")]
    pub namespace: saved::Word,
    /// From `git config user.signingkey`; null when it is not a key's path (the step is then manual).
    pub key: Option<std::path::PathBuf>,
    /// A plan's entries, as the lander renders them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<String>,
    /// The tags a landing signs: `TAG at SHA`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

impl Draft {
    /// A fact for `facts`.
    pub fn fact(value: impl Serialize, source: &str, at: SystemTime) -> Fact<Value> {
        Fact::known(serde_json::to_value(value).expect("facts serialize"), source, at)
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Summary {
    pub items: usize,
    /// Items with steps that may run on this host.
    pub runs_here: usize,
    /// Items for another host: the `elsewhere` tier.
    pub elsewhere: usize,
    /// Items in the `needs_you` tier.
    pub needs_you: usize,
    /// Items in the `agents` tier.
    pub agents: usize,
    /// Items in the `housekeeping` tier, not counting those folded into a cleanup item.
    pub housekeeping: usize,
}

impl Summary {
    fn of(items: &[Item]) -> Summary {
        let count = |tier: &str| items.iter().filter(|i| i.tier == tier).count();
        Summary {
            items: items.len(),
            runs_here: items.iter().filter(|i| i.runs_here && !i.next.is_empty()).count(),
            elsewhere: count(ELSEWHERE),
            needs_you: count(NEEDS_YOU),
            agents: count(AGENTS),
            housekeeping: items
                .iter()
                .filter(|i| i.tier == HOUSEKEEPING && i.folded_into.is_none())
                .count(),
        }
    }
}

/// One line of a folded tier: a repository's items for agents or its housekeeping
/// (`assistant · 14 old worktrees · 3 pins behind · 1 unpushed`), or another host's items
/// (`flexion-mac-L4C4WDQCLK · 1 switch · 3 doctor`).
#[derive(Debug, Clone, Serialize)]
pub struct Line {
    /// What the line is keyed by: a repository (`repo`, as items' `repo`), or a host (`host`, for `elsewhere`).
    #[serde(flatten)]
    pub key: LineKey,
    /// The repository's name, or the host.
    pub name: String,
    /// `14 old worktrees · 1 unpushed · 1 dirty · 2 behind · 3 pins behind`.
    pub summary: String,
    /// Items by kind (folded items are counted in their cleanup item's worktrees).
    pub counts: BTreeMap<&'static str, usize>,
    /// The items' ids, in the inbox's order; not those folded into a cleanup item.
    pub items: Vec<String>,
}

/// What a tier's line is keyed by.
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum LineKey {
    Repo { repo: Option<String> },
    Host { host: String },
}

impl Line {
    /// The repository's identity, for a repository's line.
    pub fn repo(&self) -> Option<&str> {
        match &self.key {
            LineKey::Repo { repo } => repo.as_deref(),
            LineKey::Host { .. } => None,
        }
    }

    /// What tells two lines of a tier apart: the repository's identity (or name), or the host.
    pub fn key(&self) -> &str {
        match &self.key {
            LineKey::Repo { repo } => repo.as_deref().unwrap_or(self.name.as_str()),
            LineKey::Host { host } => host,
        }
    }
}

/// The items of a folded tier (`agents`, `elsewhere`, `housekeeping`) among `items`, one line per repository (per
/// host for `elsewhere`), by name, each with its items. Items folded into a cleanup item are left out.
pub fn lines<'a>(tier: &str, items: impl IntoIterator<Item = &'a Item>) -> Vec<(Line, Vec<&'a Item>)> {
    let mut by_key: BTreeMap<(String, Option<String>), Vec<&Item>> = BTreeMap::new();
    for item in items {
        if item.tier != tier || item.folded_into.is_some() {
            continue;
        }
        let key = if tier == ELSEWHERE {
            (item.where_.clone(), None)
        } else {
            let name = item
                .repo_name
                .clone()
                .or_else(|| item.repo.clone())
                .unwrap_or_else(|| "(no repository)".into());
            (name, item.repo.clone())
        };
        by_key.entry(key).or_default().push(item);
    }
    by_key
        .into_iter()
        .map(|((name, repo), items)| {
            let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
            for item in &items {
                *counts.entry(item.kind).or_default() += 1;
            }
            let parts = match tier {
                ELSEWHERE => elsewhere_parts(&items),
                AGENTS => agents_parts(&items, &counts),
                _ => housekeeping_parts(&items, &counts),
            };
            let key = if tier == ELSEWHERE {
                LineKey::Host { host: name.clone() }
            } else {
                LineKey::Repo { repo }
            };
            let line = Line {
                key,
                name,
                summary: parts.join(" · "),
                counts,
                items: items.iter().map(|i| i.id.clone()).collect(),
            };
            (line, items)
        })
        .collect()
}

/// The parts with a count above 0.
fn nonzero(parts: impl IntoIterator<Item = (usize, String)>) -> Vec<String> {
    parts
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(_, text)| text)
        .collect()
}

/// `14 old worktrees · 1 waiting · 1 unpushed · 1 dirty · 2 behind · 3 pins behind`.
fn housekeeping_parts(items: &[&Item], counts: &BTreeMap<&'static str, usize>) -> Vec<String> {
    let n = |kind: &str| counts.get(kind).copied().unwrap_or(0);
    let worktrees: usize = items
        .iter()
        .filter(|i| i.kind == "git.worktrees")
        .map(|i| {
            i.facts
                .get("worktrees")
                .and_then(|f| f.value.as_ref().ok())
                .and_then(Value::as_array)
                .map_or(0, Vec::len)
        })
        .sum();
    let waiting = items.iter().filter(|i| i.verb.starts_with(WAITING_ON)).count();
    nonzero([
        (worktrees, output::plural(worktrees, "old worktree")),
        (waiting, format!("{waiting} waiting")),
        (n("git.unpushed"), format!("{} unpushed", n("git.unpushed"))),
        (n("git.dirty"), format!("{} dirty", n("git.dirty"))),
        (n("git.behind"), format!("{} behind", n("git.behind"))),
        (
            n("pin.behind"),
            if n("pin.behind") == 1 {
                "1 pin behind".to_string()
            } else {
                format!("{} pins behind", n("pin.behind"))
            },
        ),
        (
            n("check.unrun"),
            if n("check.unrun") == 1 {
                "1 check not run".to_string()
            } else {
                format!("{} checks not run", n("check.unrun"))
            },
        ),
        (
            n("facts.unpushed"),
            output::plural(n("facts.unpushed"), "unpushed notes ref"),
        ),
    ])
}

/// `1 release · 1 red CI · 2 pull requests · 1 upgrade · 3 pins behind` (tiers note §7.2, §2.4).
fn agents_parts(items: &[&Item], counts: &BTreeMap<&'static str, usize>) -> Vec<String> {
    let n = |kind: &str| counts.get(kind).copied().unwrap_or(0);
    let fact = |item: &&&Item, name: &str| item.facts.get(name).and_then(|f| f.value.clone().ok());
    // An upgrade bot's pull request is an upgrade, and the pins folded under it are counted after it (§2.4).
    let upgrades: Vec<_> = items
        .iter()
        .filter(|i| i.kind == "forge.pr" && fact(i, "pull").is_some_and(|p| p["upgrade"] == true))
        .collect();
    let pins: usize = upgrades
        .iter()
        .filter_map(|i| fact(i, "pins"))
        .map(|p| p.as_array().map_or(0, Vec::len))
        .sum();
    let pulls = n("forge.pr") - upgrades.len();
    nonzero([
        (
            n("release.unreleased"),
            format!("{} release", n("release.unreleased")),
        ),
        (n("forge.ci"), format!("{} red CI", n("forge.ci"))),
        (pulls, output::plural(pulls, "pull request")),
        (upgrades.len(), output::plural(upgrades.len(), "upgrade")),
        (
            pins,
            if pins == 1 {
                "1 pin behind".to_string()
            } else {
                format!("{pins} pins behind")
            },
        ),
    ])
}

/// `1 switch · 3 doctor` (tiers note §3): the `host.step` steps by the id's `STEP` (`host:HOST:STEP:REPO`), then
/// reports, doctor rows and runners' grants.
fn elsewhere_parts(items: &[&Item]) -> Vec<String> {
    let step = |name: &str| {
        items
            .iter()
            .filter(|i| i.kind == "host.step" && i.id.split(':').nth(2) == Some(name))
            .count()
    };
    let n = |kind: &str| items.iter().filter(|i| i.kind == kind).count();
    nonzero([
        (step("switch"), format!("{} switch", step("switch"))),
        (step("pull"), format!("{} pull", step("pull"))),
        (step("bump"), format!("{} bump", step("bump"))),
        (n("host.report"), format!("{} report", n("host.report"))),
        (n("pot.doctor"), format!("{} doctor", n("pot.doctor"))),
        (n("runner.stopped"), format!("{} grant", n("runner.stopped"))),
    ])
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sources {
    pub git: State,
    pub tuteur: State,
    pub pot: State,
    /// This host's activated commits and other hosts' reports.
    pub hosts: State,
    /// This host's `pot doctor --json` (other hosts' come with their reports).
    pub doctor: State,
    /// Landing plans under `release.plans`.
    pub landing: State,
    /// The forges in `[forges]`.
    pub forge: State,
    /// This host's pot runners' status files (`hosts.HOST.runners`). Absent from a saved inbox older than it.
    #[serde(default = "no_runners")]
    pub runner: State,
    /// Asks in grove's state (`grove ask add`). Absent from an inbox saved before asks.
    #[serde(default = "ok")]
    pub asks: State,
    /// Repository facts at each main checkout's `HEAD` (`*.facts.json`). Absent from an inbox saved before them.
    #[serde(default = "ok")]
    pub facts: State,
}

fn no_runners() -> State {
    State::Absent("no runners in grove.toml".into())
}

fn ok() -> State {
    State::Ok
}

impl Sources {
    pub fn partial(&self) -> bool {
        [
            &self.git,
            &self.tuteur,
            &self.pot,
            &self.hosts,
            &self.doctor,
            &self.landing,
            &self.forge,
            &self.runner,
            &self.asks,
            &self.facts,
        ]
        .into_iter()
        .any(|s| matches!(s, State::Failed(_)))
    }

    /// The sources that could not be read (what makes the inbox partial), by the names `source_notes` gives them.
    pub fn failed(&self) -> Vec<&'static str> {
        [
            ("git", &self.git),
            ("runs", &self.pot),
            ("pins", &self.tuteur),
            ("hosts", &self.hosts),
            ("doctor", &self.doctor),
            ("landing", &self.landing),
            ("forge", &self.forge),
            ("runner", &self.runner),
            ("asks", &self.asks),
            ("facts", &self.facts),
        ]
        .into_iter()
        .filter(|(_, s)| matches!(s, State::Failed(_)))
        .map(|(name, _)| name)
        .collect()
    }
}

/// How many of the items are hidden, and how.
#[derive(Debug, Clone, Default, Serialize)]
pub struct HiddenCount {
    pub snoozed: usize,
    pub dismissed: usize,
    /// Runs in a scratch workspace under a temporary directory, hidden by default (§12).
    pub scratch: usize,
}

impl HiddenCount {
    fn of(items: &[Item]) -> HiddenCount {
        let count = |how: &str| {
            items
                .iter()
                .filter(|i| i.hidden.as_ref().is_some_and(|h| h.how == how))
                .count()
        };
        HiddenCount {
            snoozed: count("snooze"),
            dismissed: count("dismiss"),
            scratch: count(crate::hide::SCRATCH),
        }
    }

    pub fn total(&self) -> usize {
        self.snoozed + self.dismissed + self.scratch
    }
}

/// `Deserialize` reads it back from grove's saved inbox (`saved`), which counts it again after marking what is hidden
/// now.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Inbox {
    pub host: String,
    pub observed_at: crate::observe::Time,
    /// True when this is grove's saved inbox (`grove inbox --cached`), read before `observed_at` says; absent
    /// otherwise.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cached: bool,
    pub items: Vec<Item>,
    #[serde(skip_deserializing)]
    pub hidden: HiddenCount,
    #[serde(skip_deserializing)]
    pub summary: Summary,
    /// The housekeeping tier, one line per repository.
    #[serde(skip_deserializing)]
    pub housekeeping: Vec<Line>,
    /// The agents tier, one line per repository.
    #[serde(skip_deserializing)]
    pub agents: Vec<Line>,
    /// The elsewhere tier, one line per host.
    #[serde(skip_deserializing)]
    pub elsewhere: Vec<Line>,
    pub sources: Sources,
    /// When the forges' facts were last refreshed (the oldest of them), for the dashboard's title.
    #[serde(skip)]
    pub forge_at: Option<SystemTime>,
    /// The dashboard's colors, from `[theme]` in the config this inbox was derived with.
    #[serde(skip)]
    pub theme: crate::theme::Theme,
}

impl Inbox {
    /// An inbox of these items, with their tiers and counted, as `collect` makes it (for the dashboard's tests).
    pub fn new(ctx: &Context, mut items: Vec<Item>, sources: Sources, forge_at: Option<SystemTime>) -> Inbox {
        for item in &mut items {
            item.tier = tier::of(item.kind, item.verb, &item.facts, &item.where_, &ctx.host);
        }
        let mut inbox = Inbox {
            host: ctx.host.clone(),
            observed_at: crate::observe::Time(ctx.now),
            cached: false,
            hidden: HiddenCount::of(&items),
            summary: Summary::of(&items),
            housekeeping: Vec::new(),
            agents: Vec::new(),
            elsewhere: Vec::new(),
            items,
            sources,
            forge_at,
            theme: crate::theme::Theme::default(),
        };
        inbox.recount();
        inbox
    }

    /// Count the items again: the summary and the folded tiers' lines (not `hidden`, which keeps counting what was
    /// left out).
    pub(crate) fn recount(&mut self) {
        self.summary = Summary::of(&self.items);
        let of = |tier| lines(tier, &self.items).into_iter().map(|(l, _)| l).collect();
        self.housekeeping = of(HOUSEKEEPING);
        self.agents = of(AGENTS);
        self.elsewhere = of(ELSEWHERE);
    }

    /// The lines of a folded tier.
    pub fn lines_of(&self, tier: &str) -> &[Line] {
        match tier {
            AGENTS => &self.agents,
            ELSEWHERE => &self.elsewhere,
            HOUSEKEEPING => &self.housekeeping,
            _ => &[],
        }
    }

    /// `? SOURCE: why` for each source that could not be read, as `grove inbox` prints them under its list. No
    /// `release.plans` and no `[forges]` are choices, not unknowns; no pot is said once, by `runs`.
    pub fn source_notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        for (what, state) in [
            ("git", &self.sources.git),
            ("runs", &self.sources.pot),
            ("pins", &self.sources.tuteur),
            ("hosts", &self.sources.hosts),
            ("doctor", &self.sources.doctor),
            ("landing", &self.sources.landing),
            ("forge", &self.sources.forge),
            ("runner", &self.sources.runner),
            ("asks", &self.sources.asks),
            ("facts", &self.sources.facts),
        ] {
            let chosen = match (what, state) {
                ("landing" | "runner", State::Absent(_)) => true,
                ("forge", State::Absent(d)) => d.starts_with("no [forges]"),
                _ => false,
            };
            if chosen {
                continue;
            }
            if what == "doctor"
                && matches!(self.sources.pot, State::Absent(_))
                && matches!(state, State::Absent(_))
            {
                continue;
            }
            if let State::Absent(detail) | State::Failed(detail) = state {
                notes.push(format!("? {what}: {detail}"));
            }
        }
        notes
    }

    /// Keep only the items `keep` accepts (an address's), and count them again. Handles stay as derived from
    /// the whole inbox.
    pub fn retain(&mut self, keep: impl Fn(&Item) -> bool) {
        self.items.retain(|i| keep(i));
        self.hidden = HiddenCount::of(&self.items);
        self.recount();
    }

    /// Leave out the hidden items, still counting them in `hidden`.
    pub fn drop_hidden(&mut self) {
        self.items.retain(|i| i.hidden.is_none());
        self.recount();
    }

    /// Keep only one tier's items, still counting the hidden ones of every tier.
    pub fn only_tier(&mut self, tier: &str) {
        self.items.retain(|i| i.tier == tier);
        self.recount();
    }

    /// Items not hidden.
    pub fn visible(&self) -> usize {
        self.items.iter().filter(|i| i.hidden.is_none()).count()
    }

    /// Visible items in the needs-you tier: what exit 10 means.
    pub fn visible_needs_you(&self) -> usize {
        self.visible_in(NEEDS_YOU)
    }

    /// Visible items in a tier (`agents`: what exit 11 means).
    pub fn visible_in(&self, tier: &str) -> usize {
        self.items
            .iter()
            .filter(|i| i.hidden.is_none() && i.tier == tier)
            .count()
    }

    /// One item by full id, or by a unique prefix (4 or more hex digits) of its handle.
    pub fn find(&self, handle: &str) -> Result<&Item> {
        if let Some(item) = self.items.iter().find(|i| i.id == handle) {
            return Ok(item);
        }
        let not_found =
            || Error::new(format!("no item {handle} in the inbox (it may have ended)")).try_("grove inbox");
        if !handle.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(not_found());
        }
        if handle.len() < 4 {
            return Err(
                Error::new(format!("an item handle needs at least 4 hex digits: {handle}"))
                    .try_("grove inbox"),
            );
        }
        let handle = handle.to_ascii_lowercase();
        let matches: Vec<&Item> = self
            .items
            .iter()
            .filter(|i| digest(i.id.as_bytes()).starts_with(&handle))
            .collect();
        match matches.as_slice() {
            [one] => Ok(one),
            [] => Err(not_found()),
            many => Err(Error::new(format!(
                "{handle} names {} items; give more of the handle",
                many.len()
            ))
            .details(many.iter().map(|i| format!("{}  {}", i.short, i.id)).collect())
            .try_("grove inbox")),
        }
    }
}

pub use crate::forge::read::Mode as ForgeMode;
pub use crate::sources::State;

/// Load the setup (grove.toml at HEAD, the repositories) and derive the inbox, reading the forges as `forge` says.
pub fn derive(ctx: &Context, forge: ForgeMode) -> Result<Inbox> {
    let setup = Setup::load(ctx)?;
    collect_with(ctx, &setup, forge)
}

/// Refresh the forges' cache now (`ForgeMode::Refresh`) or when stale (`ForgeMode::Auto`), for the dashboard's
/// background thread: the forge source's state.
pub fn refresh_forges(ctx: &Context, mode: ForgeMode) -> Result<State> {
    let setup = Setup::load(ctx)?;
    Ok(forge::refresh(ctx, &setup, mode))
}

/// Derive the inbox from this host's facts: git, pot's runs, pins, hosts, landing plans and releases, and the
/// forges (refreshed when the cache is older than its TTL).
pub fn collect(ctx: &Context, setup: &Setup) -> Result<Inbox> {
    collect_with(ctx, setup, crate::forge::read::Mode::Auto)
}

/// `collect`, reading the forges as `forge` says: the dashboard reads the cache alone (`Mode::Cached`) and
/// refreshes it on a thread of its own (`forge::refresh`).
///
/// The sources are read at once, on scoped threads, each chain in the order its reads depend on: git; the pins
/// (tuteur per repository, 8 at a time); pot's runs, then the landing plans and the releases, which need both; the
/// host reports, then the hosts and `pot doctor`; the forges. Their drafts are put together in one fixed order, so
/// the result does not depend on which finishes first.
pub fn collect_with(ctx: &Context, setup: &Setup, forge: crate::forge::read::Mode) -> Result<Inbox> {
    let (git_read, pins_read, pot_read, hosts_read, forge_read, runner_read, facts_read) =
        std::thread::scope(|scope| {
            let git = scope.spawn(|| git::items(ctx, setup));
            let pins = scope.spawn(|| pins::items(ctx, setup));
            let pot = scope.spawn(|| {
                let sources = crate::sources::Sources::load();
                let (run_drafts, pot) = runs::items(ctx, setup, &sources);
                let (plans, landing) = plans::load(ctx, setup);
                let plan_drafts = plans::items(ctx, &plans);
                let settling = plans::read_entries(ctx, setup, &plans);
                let release_drafts = release::items(ctx, setup, &sources, &plans);
                (run_drafts, pot, plan_drafts, settling, landing, release_drafts)
            });
            let hosts = scope.spawn(|| {
                let reports = crate::hosts::reports(ctx);
                (hosts::items(ctx, setup, &reports), doctor::items(ctx, &reports))
            });
            let forge = scope.spawn(|| forge::items(ctx, setup, forge));
            let runner = scope.spawn(|| runner::items(ctx, setup));
            let facts = scope.spawn(|| fact_items(ctx, setup));
            (
                git.join().expect("the git reader does not panic"),
                pins.join().expect("the pins reader does not panic"),
                pot.join().expect("the pot reader does not panic"),
                hosts.join().expect("the hosts reader does not panic"),
                forge.join().expect("the forge reader does not panic"),
                runner.join().expect("the runner reader does not panic"),
                facts.join().expect("the facts reader does not panic"),
            )
        });
    let (mut drafts, git, folds) = git_read;
    let (run_drafts, pot, mut plan_drafts, settling, landing, release_drafts) = pot_read;
    let ((host_drafts, hosts), (doctor_drafts, doctor)) = hosts_read;
    let (forge_drafts, forge, forge_at, open_pulls) = forge_read;
    drafts.extend(run_drafts);
    let (runner_drafts, runner) = runner_read;
    drafts.extend(runner_drafts);
    let (fact_drafts, facts) = facts_read;
    drafts.extend(fact_drafts);
    let (pin_drafts, tuteur) = pins_read?;
    drafts.extend(pin_drafts);
    drafts.extend(host_drafts);
    drafts.extend(doctor_drafts);
    let ended = plans::settle(ctx, &mut plan_drafts, &settling, &open_pulls);
    drafts.extend(plan_drafts);
    let mut release_drafts = release::unheld(release_drafts?, &ended);
    release::hand_off(ctx, setup, &mut release_drafts, &open_pulls);
    drafts.extend(release_drafts);
    drafts.extend(forge_drafts);

    let inside_pot = std::env::var_os("POT_POLICY").is_some();
    let mut items: Vec<Item> = drafts.into_iter().map(|d| finish(ctx, d, inside_pot)).collect();
    let mut sources = Sources {
        git,
        tuteur,
        pot,
        hosts,
        doctor,
        landing,
        forge,
        runner,
        asks: State::Ok,
        facts,
    };
    // Asks last: an ask that ends when another item ends reads the others.
    let (ask_drafts, asks) = asks::items(ctx, setup, &items, &|id| source_ok(&sources, id));
    sources.asks = asks;
    items.extend(ask_drafts.into_iter().map(|d| finish(ctx, d, inside_pot)));
    let folds: BTreeMap<String, String> = folds.into_iter().collect();
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for repo in &setup.repos {
        names
            .entry(repo_identity(ctx, repo))
            .or_insert_with(|| repo.name.clone());
    }
    for item in &mut items {
        item.folded_into = folds.get(&item.id).cloned();
        item.repo_name = item.repo.as_ref().and_then(|r| names.get(r)).cloned();
    }
    pins::fold(&mut items);
    assign_shorts(&mut items);
    sort(&mut items);

    apply_hidden(ctx, &mut items, &sources);

    let summary = Summary::of(&items);
    let mut inbox = Inbox {
        host: ctx.host.clone(),
        observed_at: crate::observe::Time(ctx.now),
        cached: false,
        hidden: HiddenCount::of(&items),
        items,
        summary,
        housekeeping: Vec::new(),
        agents: Vec::new(),
        elsewhere: Vec::new(),
        sources,
        forge_at,
        theme: setup.config.theme.clone(),
    };
    inbox.recount();
    Ok(inbox)
}

/// The items from repository facts, tree and notes (`task.review`; `check.failed`, `check.unrun`;
/// `facts.unpushed`), and their one source's state: each reader's reasons, each said once.
fn fact_items(ctx: &Context, setup: &Setup) -> (Vec<Draft>, State) {
    // On threads of their own, as the other sources are.
    let (tasks, checks, notes) = std::thread::scope(|scope| {
        let tasks = scope.spawn(|| tasks::items(ctx, setup));
        let checks = scope.spawn(|| checks::items(ctx, setup));
        let notes = notes::items(ctx, setup);
        (
            tasks.join().expect("the tasks reader does not panic"),
            checks.join().expect("the checks reader does not panic"),
            notes,
        )
    });
    let state = State::merge([tasks.1, checks.1, notes.1]);
    let drafts = [tasks.0, checks.0, notes.0].into_iter().flatten().collect();
    (drafts, state)
}

/// Whether the source that would produce the item `id` read fine, so an item it no longer produces has ended
/// (an unread source is not an ended item).
fn source_ok(sources: &Sources, id: &str) -> bool {
    let state = match id.split(':').next().unwrap_or_default() {
        "git.unpushed" | "git.behind" | "git.dirty" | "git.worktrees" => &sources.git,
        "run" | "stop" => &sources.pot,
        "pin" => &sources.tuteur,
        "host" | "report" => &sources.hosts,
        "doctor" => return sources.doctor == State::Ok && sources.hosts == State::Ok,
        "plan" => &sources.landing,
        "release" => return sources.git == State::Ok && sources.landing == State::Ok,
        "pr" | "ci" | "credential" => &sources.forge,
        "runner" => &sources.runner,
        "ask" => &sources.asks,
        "task" | "check" | "check-unrun" | "facts-push" => &sources.facts,
        _ => return false,
    };
    *state == State::Ok
}

/// Mark the hidden items, and drop the entries that are spent (best effort: hiding is only a preference).
fn apply_hidden(ctx: &Context, items: &mut [Item], sources: &Sources) {
    let dir = ctx.state_dir();
    let hidden = mark_hidden(ctx, items);
    let revs: BTreeMap<&str, &str> = items.iter().map(|i| (i.id.as_str(), i.rev.as_str())).collect();
    let spent = |id: &str, e: &crate::hide::Entry| {
        crate::hide::spent(e, revs.get(id).copied(), source_ok(sources, id), ctx.now)
    };
    if hidden.items.iter().any(|(id, e)| spent(id, e)) {
        let _ = crate::hide::update(&dir, |h| {
            let before = h.items.len();
            h.items.retain(|id, e| !spent(id, e));
            h.items.len() != before
        });
    }
}

/// Mark the hidden items: by an entry of `hidden.json` that still hides the item's rev, else by the scratch rule.
/// Returns what `hidden.json` holds. It writes nothing, so it also serves grove's saved inbox, whose items may be
/// older than the entries.
pub(crate) fn mark_hidden(ctx: &Context, items: &mut [Item]) -> crate::hide::Hidden {
    let hidden = crate::hide::load(&ctx.state_dir());
    for item in items.iter_mut() {
        item.hidden = hidden
            .items
            .get(&item.id)
            .filter(|e| e.hides(&item.rev, ctx.now))
            .cloned()
            .or_else(|| {
                in_scratch(ctx, item).then(|| crate::hide::Entry {
                    how: crate::hide::SCRATCH.into(),
                    rev: item.rev.clone(),
                    until: None,
                    at: time(ctx.now),
                })
            });
    }
    hidden
}

/// Whether an item is in a scratch place, hidden by default (§12), and shown by `--all`: a pot run whose workspace
/// is under a temporary directory and is no checkout grove knows (agents clone there to test, and stop there for
/// grants nobody needs to give); or a `git.*` item of a worktree, not a main checkout, under a temporary directory
/// (a job's own, such as vault-sync's; tiers note §6.2).
fn in_scratch(ctx: &Context, item: &Item) -> bool {
    let fact = |name: &str| item.facts.get(name).and_then(|f| f.value.as_ref().ok());
    if item.kind.starts_with("git.") {
        return fact("checkout").is_some_and(|c| {
            c["main"] == false
                && c["path"]
                    .as_str()
                    .is_some_and(|p| under_temporary(ctx, Path::new(p)))
        });
    }
    if !item.kind.starts_with("run.") || item.repo.is_some() {
        return false;
    }
    let Some(path) = fact("workspace").and_then(Value::as_str).map(Path::new) else {
        return false;
    };
    under_temporary(ctx, path)
}

/// Whether `path` is under a temporary directory (`/tmp`, `/var/tmp` or `$TMPDIR`) and outside the home directory.
pub(crate) fn under_temporary(ctx: &Context, path: &Path) -> bool {
    if path.starts_with(&ctx.home) {
        return false;
    }
    let mut temporary = vec![std::path::PathBuf::from("/tmp"), "/var/tmp".into()];
    if let Some(dir) = std::env::var_os("TMPDIR").filter(|d| !d.is_empty()) {
        temporary.push(dir.into());
    }
    temporary.iter().any(|t| path.starts_with(t))
}

/// In the inbox's order (`order`), with the runs of one thread next to each other: the thread stands where its newest
/// item would.
pub(crate) fn sort(items: &mut Vec<Item>) {
    items.sort_by(|a, b| {
        let (ga, ta, ia) = order(a);
        let (gb, tb, ib) = order(b);
        // Tasks: the most overdue first (`surface_on` ascending; Daniel, 2026-12-23). Else newest first.
        let time = if a.group == "tasks" && b.group == "tasks" {
            ta.0.cmp(&tb.0)
        } else {
            ta.cmp(&tb)
        };
        ga.cmp(&gb).then(time).then(ia.cmp(ib))
    });
    let mut rest: Vec<Item> = std::mem::take(items);
    while !rest.is_empty() {
        let first = rest.remove(0);
        let key = thread_key(&first).map(str::to_string);
        items.push(first);
        if key.is_some() {
            let (same, others) = rest.into_iter().partition(|i| thread_key(i) == key.as_deref());
            items.extend::<Vec<Item>>(same);
            rest = others;
        }
    }
}

/// What makes two runs one thread: the name they claim, else Axel's id.
fn thread_key(item: &Item) -> Option<&str> {
    ["thread", "thread_axel"]
        .iter()
        .find_map(|name| item.facts.get(*name)?.value.as_ref().ok()?.as_str())
}

/// Sort key: group order, then newest first (no time last; the tasks group oldest first, in `sort`), then id.
fn order(item: &Item) -> (usize, std::cmp::Reverse<Option<&str>>, &str) {
    let group = GROUPS
        .iter()
        .position(|g| *g == item.group)
        .unwrap_or(GROUPS.len());
    // `Reverse(None)` sorts after every `Reverse(Some(_))`, so items without a time come last.
    (group, std::cmp::Reverse(item.at.as_deref()), &item.id)
}

fn finish(ctx: &Context, d: Draft, inside_pot: bool) -> Item {
    let where_ = d.host.unwrap_or_else(|| ctx.host.clone());
    let id = if d.id.is_empty() {
        prefix(d.kind, &where_)
    } else {
        format!("{}:{}", prefix(d.kind, &where_), d.id)
    };
    let class = step::class_of(&d.next);
    let merges = merge::merges(d.kind, &d.facts, &d.next);
    let verb = d.verb.unwrap_or_else(|| words::verb(d.kind));
    let why_not = if d.next.is_empty() {
        None
    } else if inside_pot {
        Some("grove is inside a pot run (POT_POLICY is set)".to_string())
    } else if where_ != ctx.host {
        Some(format!(
            "it runs on {where_}; grove shows it and never runs it here"
        ))
    } else if class == Class::Manual {
        Some(MANUAL.to_string())
    } else {
        d.blocked
    };
    Item {
        short: digest(id.as_bytes())[..6].to_string(),
        rev: digest(d.rev.to_string().as_bytes())[..12].to_string(),
        id,
        kind: d.kind,
        verb,
        group: d.group,
        tier: tier::of(d.kind, verb, &d.facts, &where_, &ctx.host),
        sentence: words::sentence(d.kind, &d.title, &d.facts),
        title: d.title,
        repo: d.repo,
        at: d.at,
        facts: d.facts,
        class,
        where_,
        runs_here: why_not.is_none(),
        why_not,
        next: d.next,
        merges,
        alternatives: d.also,
        signs: d.signs,
        signer: d.signer,
        hidden: None,
        ends_when: d.ends_when,
        folded_into: None,
        repo_name: None,
        chosen: None,
        acted: None,
    }
}

/// An id's first parts: `git.dirty:HOST`, `run:HOST`, `stop:HOST`, `runner:HOST`, `pin:HOST`, `host:HOST`, `report:HOST`,
/// `doctor:HOST`; and `plan`, `release`, `pr`, `ci` and `task`, whose ids are the same on every host.
fn prefix(kind: &str, host: &str) -> String {
    if kind.starts_with("plan.") {
        return "plan".into();
    }
    if kind == "release.unreleased" {
        return "release".into();
    }
    if kind == "forge.pr" {
        return "pr".into();
    }
    if kind == "forge.ci" {
        return "ci".into();
    }
    if kind == "task.review" {
        return "task".into();
    }
    if kind == "check.failed" {
        return "check".into();
    }
    if kind == "check.unrun" {
        return "check-unrun".into();
    }
    if kind == "facts.unpushed" {
        return "facts-push".into();
    }
    if kind == "forge.credential" {
        return format!("credential:{host}");
    }
    let short = match kind {
        "run.review" => "run",
        "run.stopped" => "stop",
        "runner.stopped" => "runner",
        "pin.behind" => "pin",
        "host.step" => "host",
        "host.report" => "report",
        "pot.doctor" => "doctor",
        other => other,
    };
    format!("{short}:{host}")
}

/// Lengthen the handles that two items share until each is unique.
pub(crate) fn assign_shorts(items: &mut [Item]) {
    let digests: Vec<String> = items.iter().map(|i| digest(i.id.as_bytes())).collect();
    for (i, item) in items.iter_mut().enumerate() {
        let mut len = 6;
        while len < 64
            && digests
                .iter()
                .enumerate()
                .any(|(j, d)| j != i && d[..len] == digests[i][..len])
        {
            len += 1;
        }
        item.short = digests[i][..len].to_string();
    }
}

/// SHA-256, as lowercase hex.
pub fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut hex, b| {
            use std::fmt::Write;
            let _ = write!(hex, "{b:02x}");
            hex
        })
}

/// A repository's identity for `repo` and ids: `host/owner/name` from its forge remote, else `HOST:PATH`.
pub fn repo_identity(ctx: &Context, repo: &crate::discover::Repo) -> String {
    repo.forge.as_ref().map_or_else(
        || format!("{}:{}", ctx.host, repo.path.display()),
        |f| f.id().to_string(),
    )
}

/// A fact's value for people: strings as they are, lists joined, objects as `key value` pairs without the
/// empty ones. Paths under the home directory start with `~`.
pub fn shown_value(ctx: &Context, value: &Value) -> String {
    match value {
        Value::Null => "-".into(),
        Value::String(s) => tilde_text(ctx, s),
        Value::Array(items) if items.is_empty() => "none".into(),
        // A plan's `settled` fact (tiers note §4): `ENTRY: STATE; …`.
        Value::Array(items)
            if items
                .iter()
                .all(|i| i.get("entry").is_some() && i.get("state").is_some()) =>
        {
            items
                .iter()
                .map(|i| {
                    format!(
                        "{}: {}",
                        shown_value(ctx, &i["entry"]),
                        shown_value(ctx, &i["state"])
                    )
                })
                .collect::<Vec<_>>()
                .join("; ")
        }
        Value::Array(items) => items
            .iter()
            .map(|v| shown_value(ctx, v))
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(map) => map
            .iter()
            .filter(|(_, v)| !matches!(v, Value::Null | Value::Bool(false)) && v.as_u64() != Some(0))
            .map(|(k, v)| format!("{k} {}", shown_value(ctx, v)))
            .collect::<Vec<_>>()
            .join(", "),
        other => other.to_string(),
    }
}

/// Text for people: the home directory as `~`.
pub fn tilde_text(ctx: &Context, text: &str) -> String {
    let home = ctx.home.display().to_string();
    if text == home {
        return "~".into();
    }
    text.replace(&format!("{home}/"), "~/")
}

/// What a signing step signs, for people: the lines `grove do`, its prompt and `grove show` print under `signs`.
pub fn signs_lines(ctx: &Context, signs: &Signs) -> Vec<String> {
    let mut lines = vec![
        ctx.tilde(&signs.file),
        format!(
            "sha256 {}, {}",
            signs.sha256,
            if signs.matches_head {
                "the plan at HEAD"
            } else {
                "NOT the plan at HEAD"
            }
        ),
        format!(
            "namespace {}, key {}",
            signs.namespace,
            signs
                .key
                .as_deref()
                .map_or_else(|| "unknown (git config user.signingkey)".into(), |k| ctx.tilde(k))
        ),
    ];
    lines.extend(signs.entries.iter().cloned());
    lines.extend(signs.tags.iter().map(|t| format!("tag {t}")));
    lines
}

/// One line of an item's lead (§13), for a view to style: the dashboard's detail pane draws the heading bold and the
/// steps as a highlighted block; `grove show` prints them as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lead {
    /// `Verb · title`.
    Heading(String),
    /// The plain sentence: what happened, and what you would do.
    Text(String),
    /// One step, as lines: `cd DIR` on its own line, then the argv (or a manual step's text).
    Step(Vec<String>),
    /// What is not the command: its class and where it runs, when it ends, the alternatives.
    Note(String),
    Blank,
}

/// The item's lead: the verb and title, the sentence, each step, then its class and where it runs, when it ends,
/// and its alternatives. Ids, revs, digests and facts are `details`.
pub fn lead(ctx: &Context, item: &Item) -> Vec<Lead> {
    let mut lines = vec![
        Lead::Heading(format!("{} · {}", item.verb, tilde_text(ctx, &item.title))),
        Lead::Text(tilde_text(ctx, &item.sentence)),
        Lead::Blank,
    ];
    if item.next.is_empty() {
        lines.push(Lead::Note("nothing to run".into()));
    }
    for step in &item.next {
        lines.push(Lead::Step(if item.kind == asks::KIND {
            step.literal_lines()
        } else {
            step.lines(|p: &Path| ctx.tilde(p))
                .into_iter()
                .map(|l| tilde_text(ctx, &l))
                .collect()
        }));
    }
    lines.push(Lead::Blank);
    let class = match &item.why_not {
        None if item.next.is_empty() => None,
        None => Some(format!("{}, runs here ({})", item.class.name(), item.where_)),
        Some(why) => Some(format!("{}, not here: {why}", item.class.name())),
    };
    // Who acts first, when it is not the person here (tiers note §7.5).
    let tier = match item.tier {
        AGENTS => Some("for agents".to_string()),
        ELSEWHERE => Some(format!("on {}", item.where_)),
        _ => None,
    };
    let class = match (class, tier) {
        (Some(class), Some(tier)) => Some(format!("{class} · {tier}")),
        (class, tier) => class.or(tier),
    };
    if let Some(class) = class {
        lines.push(Lead::Note(class));
    }
    if let Some(signs) = &item.signs {
        lines.push(Lead::Note(format!("signs {}", ctx.tilde(&signs.file))));
    }
    if let Some(hidden) = &item.hidden {
        lines.push(Lead::Note(format!("hidden: {}", hidden.display())));
    }
    if let Some(acted) = &item.acted {
        lines.push(Lead::Note(format!(
            "{}: grove ran a {} step on it after these facts were read",
            acted.display(ctx.now),
            acted.class
        )));
    }
    lines.push(Lead::Note(format!("ends when {}", item.ends_when)));
    lines
}

/// The internals behind the lead: kind, handle, id, repository, time, what is signed, rev, then the facts with
/// their sources and ages.
pub fn details(ctx: &Context, item: &Item) -> String {
    let mut about = output::Table::default();
    about.row(["kind", item.kind]);
    about.row(["short", &item.short]);
    about.row(["id", &tilde_text(ctx, &item.id)]);
    if let Some(repo) = &item.repo {
        about.row(["repo", &tilde_text(ctx, repo)]);
    }
    if let Some(at) = &item.at {
        about.row(["at", at]);
    }
    if let Some(signs) = &item.signs {
        for (n, line) in signs_lines(ctx, signs).into_iter().enumerate() {
            about.row([if n == 0 { "signs" } else { "" }.to_string(), line]);
        }
    }
    if let Some(folded) = &item.folded_into {
        about.row(["folded into", folded]);
    }
    about.row(["rev", &item.rev]);
    let mut out = about.render("  ");
    out.push_str("\nfacts\n");
    let mut facts = output::Table::default();
    for (name, fact) in &item.facts {
        let value = match &fact.value {
            Ok(v) => shown_value(ctx, v),
            Err(_) => "?".into(),
        };
        facts.row([name.clone(), value, fact.provenance(ctx.now)]);
    }
    out.push_str(&facts.render("  "));
    out
}

/// The alternatives, as `grove show` lists them: key, verb, class, and the steps on one line.
pub fn alternatives_table(ctx: &Context, item: &Item) -> String {
    let mut table = output::Table::default();
    for alt in &item.alternatives {
        let steps: Vec<String> = alt.next.iter().map(|s| shown_step(ctx, s)).collect();
        table.row([
            alt.key.to_string(),
            alt.verb.to_string(),
            alt.class.name().to_string(),
            steps.join(" && "),
        ]);
    }
    table.render("  ")
}

/// The lead as text: the heading, the sentence, the steps indented (numbered when there are several), the notes.
pub fn lead_text(lines: &[Lead]) -> String {
    use std::fmt::Write;
    let steps = lines.iter().filter(|l| matches!(l, Lead::Step(_))).count();
    let mut out = String::new();
    let mut n = 0;
    for line in lines {
        match line {
            Lead::Heading(text) | Lead::Text(text) | Lead::Note(text) => {
                let _ = writeln!(out, "{text}");
            }
            Lead::Step(step) => {
                n += 1;
                for (i, text) in step.iter().enumerate() {
                    let number = if steps < 2 {
                        String::new()
                    } else if i == 0 {
                        format!("{n}  ")
                    } else {
                        "   ".into()
                    };
                    let _ = writeln!(out, "  {number}{text}");
                }
            }
            Lead::Blank => out.push('\n'),
        }
    }
    out
}

/// One item in full, as `grove show` prints it: the lead (verb and title, the sentence, the command, its class and
/// where it runs), the alternatives with the `grove do` that runs each, then the details and the facts.
pub fn detail(ctx: &Context, item: &Item) -> String {
    use std::fmt::Write;
    let mut out = lead_text(&lead(ctx, item));
    if !item.alternatives.is_empty() {
        let _ = write!(out, "\nalso (grove do {} --alt KEY)\n", item.short);
        out.push_str(&alternatives_table(ctx, item));
    }
    out.push_str("\ndetails\n");
    out.push_str(&details(ctx, item));
    out
}

/// A step for people.
pub fn shown_step(ctx: &Context, step: &Step) -> String {
    tilde_text(ctx, &step.display(|p: &Path| ctx.tilde(p)))
}

/// Text for a person in plain ASCII, every other character escaped (`asks::ascii`): for argv shown without a
/// context (the dashboard's history before its first read).
pub fn plain(text: &str) -> String {
    crate::asks::ascii(text)
}

/// A step of the item `id` as one line: an ask's literally (`Step::literal`: no `~`, look-alikes escaped), as its
/// dialog shows it; any other item's as `shown_step`.
pub fn shown_step_of(ctx: &Context, id: &str, step: &Step) -> String {
    if id.starts_with("ask:") {
        step.literal()
    } else {
        shown_step(ctx, step)
    }
}

/// RFC 3339 for a commit's time.
pub fn time(at: SystemTime) -> String {
    output::timestamp(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_hex() {
        assert_eq!(
            digest(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    fn item(id: &str) -> Item {
        Item {
            id: id.into(),
            short: String::new(),
            rev: String::new(),
            kind: "git.dirty",
            verb: "See changes",
            group: "repos",
            tier: HOUSEKEEPING,
            title: String::new(),
            sentence: String::new(),
            repo: None,
            at: None,
            facts: BTreeMap::new(),
            class: Class::None,
            where_: "h".into(),
            runs_here: true,
            why_not: None,
            next: Vec::new(),
            alternatives: Vec::new(),
            signs: None,
            signer: None,
            merges: None,
            hidden: None,
            ends_when: "",
            folded_into: None,
            repo_name: None,
            chosen: None,
            acted: None,
        }
    }

    #[test]
    fn shorts_lengthen_only_on_collision() {
        let mut items = vec![item("a"), item("b")];
        assign_shorts(&mut items);
        assert_eq!(items[0].short.len(), 6);
        // The same id twice cannot happen, but it shows the lengthening stops at the full digest.
        let mut same = vec![item("a"), item("a")];
        assign_shorts(&mut same);
        assert_eq!(same[0].short.len(), 64);
    }

    #[test]
    fn find_by_id_and_prefix() {
        let mut items = vec![item("git.dirty:h:/x"), item("git.dirty:h:/y")];
        assign_shorts(&mut items);
        let inbox = Inbox {
            host: "h".into(),
            observed_at: crate::observe::Time(SystemTime::UNIX_EPOCH),
            cached: false,
            items,
            hidden: HiddenCount::default(),
            summary: Summary {
                items: 2,
                runs_here: 0,
                elsewhere: 0,
                needs_you: 0,
                agents: 0,
                housekeeping: 2,
            },
            housekeeping: Vec::new(),
            agents: Vec::new(),
            elsewhere: Vec::new(),
            sources: Sources {
                git: State::Ok,
                tuteur: State::Ok,
                pot: State::Ok,
                hosts: State::Ok,
                doctor: State::Ok,
                landing: State::Ok,
                forge: State::Ok,
                runner: State::Ok,
                asks: State::Ok,
                facts: State::Ok,
            },
            forge_at: None,
            theme: crate::theme::Theme::default(),
        };
        assert_eq!(inbox.find("git.dirty:h:/y").unwrap().id, "git.dirty:h:/y");
        let short = inbox.items[0].short.clone();
        assert_eq!(inbox.find(&short[..4]).unwrap().id, inbox.items[0].id);
        assert!(inbox.find("abc").unwrap_err().message.contains("at least 4"));
        assert!(inbox.find("nothing").unwrap_err().message.contains("no item"));
    }

    #[test]
    fn values_for_people() {
        let ctx = Context {
            home: "/home/u".into(),
            host: "h".into(),
            now: SystemTime::UNIX_EPOCH,
            json: false,
            agent: None,
        };
        let v = serde_json::json!({"dirty": true, "modified": 1, "staged": 0, "path": "/home/u/src/a", "n": null});
        assert_eq!(shown_value(&ctx, &v), "dirty true, modified 1, path ~/src/a");
        assert_eq!(shown_value(&ctx, &serde_json::json!([])), "none");
    }
}
