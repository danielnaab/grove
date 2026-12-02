//! The inbox: what needs a person, as items derived from facts each time (`docs/concepts/inbox.md`).
//!
//! Producers turn facts into items, one module per source: `git` (unpushed, behind, dirty), `runs` (pot runs in
//! review, stops), `pins` (pins behind their provider's latest release), `hosts` (switches, stale reports) and
//! `doctor` (rows pot doctor marks, here and in reports), `plans` (landing plans to sign or land), `release`
//! (providers with unreleased commits) and `forge` (pull requests and red CI, from the forge adapters).
//! Nothing is stored: an item that the producers no longer emit has ended.
//!
//! - `id` says what an item is about (`KIND:HOST:…`), never its state, so it is stable across refreshes.
//! - `short` is the first 6 hex digits of SHA-256 of the id, lengthened while two items share one.
//! - `rev` is the first 12 hex digits of SHA-256 of the canonical JSON of the facts whose change makes the item
//!   new (`serde_json::Value` objects keep their keys sorted, which makes the JSON canonical).
//!
//! Collecting reads only (a forge refresh writes only grove's forge cache); it marks hidden items and drops spent
//! entries from grove's own `hidden.json`. Steps run only through `act` (`grove do`).

mod doctor;
pub mod forge;
mod git;
mod hosts;
mod pins;
mod plans;
mod release;
mod runs;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::SystemTime;

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::commands::Setup;
use crate::context::Context;
use crate::error::{Error, Result};
use crate::fact::Fact;
use crate::output;
use crate::step::{self, Class, Step};

/// Groups, in the order the inbox shows them.
pub const GROUPS: [&str; 5] = ["release", "runs", "repos", "hosts", "forge"];

/// The tier of items a person decides on: signs, merges, grants, reviews, red CI, plans, hosts, releases.
pub const NEEDS_YOU: &str = "needs_you";
/// The tier of chores that can wait: checkouts behind, dirty or unpushed, pins behind, old worktrees. Shown as one
/// line per repository.
pub const HOUSEKEEPING: &str = "housekeeping";

/// An item kind's tier (`docs/concepts/inbox.md` §12).
pub fn tier_of(kind: &str) -> &'static str {
    if kind.starts_with("git.") || kind == "pin.behind" {
        HOUSEKEEPING
    } else {
        NEEDS_YOU
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub id: String,
    pub short: String,
    pub rev: String,
    pub kind: &'static str,
    pub group: &'static str,
    /// `needs_you` or `housekeeping`.
    pub tier: &'static str,
    pub title: String,
    /// The repository's identity (`host/owner/name` from its forge remote, else `HOST:PATH`), when the item is
    /// about one.
    pub repo: Option<String>,
    /// When the item's state began, when grove knows it: a commit's time (RFC 3339, UTC), or pot's time as pot
    /// prints it (local, no zone).
    pub at: Option<String>,
    pub facts: BTreeMap<String, Fact<Value>>,
    pub class: Class,
    #[serde(rename = "where")]
    pub where_: String,
    pub runs_here: bool,
    pub why_not: Option<String>,
    pub next: Vec<Step>,
    /// What a signing step signs, shown before it runs (and what a landing signs: `tags`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signs: Option<Signs>,
    /// How the item is hidden (`grove snooze`, `grove dismiss`), when it is.
    pub hidden: Option<crate::hide::Entry>,
    pub ends_when: &'static str,
    /// The cleanup item (`git.worktrees`) this item is folded into: it is about an old worktree, and is listed
    /// there, not on its own. Its id still works everywhere.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folded_into: Option<String>,
    /// The repository's name, for the housekeeping lines.
    #[serde(skip)]
    pub repo_name: Option<String>,
}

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
    /// Why no step may run here, when the producer knows (a production repository).
    pub blocked: Option<String>,
    pub signs: Option<Signs>,
    pub ends_when: &'static str,
}

/// What a signing step signs (inbox note §3): the file and its SHA-256 as observed, whether it is byte-identical
/// to its checkout's `HEAD` blob, the namespace and the key's path, and what the file asks for. `grove do` signs
/// only when the file still has this digest and still equals `HEAD`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Signs {
    pub file: std::path::PathBuf,
    pub sha256: String,
    pub matches_head: bool,
    pub namespace: &'static str,
    /// From `git config user.signingkey`; null when it is not a key's path (the step is then manual).
    pub key: Option<std::path::PathBuf>,
    /// A plan's entries, as the lander renders them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<String>,
    /// The tags a landing signs: `TAG at SHA`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

impl Draft {
    /// A fact for `facts`.
    pub fn fact(value: impl Serialize, source: &str, at: SystemTime) -> Fact<Value> {
        Fact::known(serde_json::to_value(value).expect("facts serialize"), source, at)
    }
}

#[derive(Debug, Serialize)]
pub struct Summary {
    pub items: usize,
    /// Items with steps that may run on this host.
    pub runs_here: usize,
    /// Items for another host.
    pub elsewhere: usize,
    /// Items in the `needs_you` tier.
    pub needs_you: usize,
    /// Items in the `housekeeping` tier, not counting those folded into a cleanup item.
    pub housekeeping: usize,
}

impl Summary {
    fn of(host: &str, items: &[Item]) -> Summary {
        Summary {
            items: items.len(),
            runs_here: items.iter().filter(|i| i.runs_here && !i.next.is_empty()).count(),
            elsewhere: items.iter().filter(|i| i.where_ != host).count(),
            needs_you: items.iter().filter(|i| i.tier == NEEDS_YOU).count(),
            housekeeping: items
                .iter()
                .filter(|i| i.tier == HOUSEKEEPING && i.folded_into.is_none())
                .count(),
        }
    }
}

/// One repository's housekeeping, as one line: `assistant · 14 old worktrees · 3 pins behind · 1 unpushed`.
#[derive(Debug, Clone, Serialize)]
pub struct Housekeeping {
    /// The repository's identity, as items' `repo`.
    pub repo: Option<String>,
    pub name: String,
    /// `14 old worktrees · 1 unpushed · 1 dirty · 2 behind · 3 pins behind`.
    pub summary: String,
    /// Items by kind (folded items are counted in their cleanup item's worktrees).
    pub counts: BTreeMap<&'static str, usize>,
    /// The items' ids, in the inbox's order; not those folded into a cleanup item.
    pub items: Vec<String>,
}

/// The housekeeping items among `items`, one entry per repository, by name, each with its items.
pub fn housekeeping<'a>(items: impl IntoIterator<Item = &'a Item>) -> Vec<(Housekeeping, Vec<&'a Item>)> {
    let mut by_repo: BTreeMap<(String, Option<String>), Vec<&Item>> = BTreeMap::new();
    for item in items {
        if item.tier != HOUSEKEEPING || item.folded_into.is_some() {
            continue;
        }
        let name = item
            .repo_name
            .clone()
            .or_else(|| item.repo.clone())
            .unwrap_or_else(|| "(no repository)".into());
        by_repo.entry((name, item.repo.clone())).or_default().push(item);
    }
    by_repo
        .into_iter()
        .map(|((name, repo), items)| {
            let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
            let mut worktrees = 0;
            for item in &items {
                *counts.entry(item.kind).or_default() += 1;
                if item.kind == "git.worktrees" {
                    worktrees += item
                        .facts
                        .get("worktrees")
                        .and_then(|f| f.value.as_ref().ok())
                        .and_then(Value::as_array)
                        .map_or(0, Vec::len);
                }
            }
            let n = |kind: &str| counts.get(kind).copied().unwrap_or(0);
            let parts: Vec<String> = [
                (worktrees, output::plural(worktrees, "old worktree")),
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
            ]
            .into_iter()
            .filter(|(count, _)| *count > 0)
            .map(|(_, text)| text)
            .collect();
            let line = Housekeeping {
                repo,
                name,
                summary: parts.join(" · "),
                counts,
                items: items.iter().map(|i| i.id.clone()).collect(),
            };
            (line, items)
        })
        .collect()
}

#[derive(Debug, Serialize)]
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
        ]
        .into_iter()
        .any(|s| matches!(s, State::Failed(_)))
    }
}

/// How many of the items are hidden, and how.
#[derive(Debug, Default, Serialize)]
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

#[derive(Debug, Serialize)]
pub struct Inbox {
    pub host: String,
    pub observed_at: crate::observe::Time,
    pub items: Vec<Item>,
    pub hidden: HiddenCount,
    pub summary: Summary,
    /// The housekeeping tier, one entry per repository.
    pub housekeeping: Vec<Housekeeping>,
    pub sources: Sources,
    /// When the forges' facts were last refreshed (the oldest of them), for the dashboard's title.
    #[serde(skip)]
    pub forge_at: Option<SystemTime>,
}

impl Inbox {
    /// An inbox of these items, counted, as `collect` makes it (for the dashboard's tests).
    pub fn new(ctx: &Context, items: Vec<Item>, sources: Sources, forge_at: Option<SystemTime>) -> Inbox {
        let mut inbox = Inbox {
            host: ctx.host.clone(),
            observed_at: crate::observe::Time(ctx.now),
            hidden: HiddenCount::of(&items),
            summary: Summary::of(&ctx.host, &items),
            housekeeping: Vec::new(),
            items,
            sources,
            forge_at,
        };
        inbox.recount();
        inbox
    }

    /// Count the items again: the summary and the housekeeping lines (not `hidden`, which keeps counting what was
    /// left out).
    fn recount(&mut self) {
        self.summary = Summary::of(&self.host, &self.items);
        self.housekeeping = housekeeping(&self.items).into_iter().map(|(h, _)| h).collect();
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
        ] {
            let chosen = match (what, state) {
                ("landing", State::Absent(_)) => true,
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
        self.items
            .iter()
            .filter(|i| i.hidden.is_none() && i.tier == NEEDS_YOU)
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
pub fn collect_with(ctx: &Context, setup: &Setup, forge: crate::forge::read::Mode) -> Result<Inbox> {
    let (mut drafts, git, folds) = git::items(ctx, setup);
    let sources = crate::sources::Sources::load();
    let (run_drafts, pot) = runs::items(ctx, setup, &sources);
    drafts.extend(run_drafts);
    let (pin_drafts, tuteur) = pins::items(ctx, setup)?;
    drafts.extend(pin_drafts);
    let reports = crate::hosts::reports(ctx);
    let (host_drafts, hosts) = hosts::items(ctx, setup, &reports);
    drafts.extend(host_drafts);
    let (doctor_drafts, doctor) = doctor::items(ctx, &reports);
    drafts.extend(doctor_drafts);
    let (plans, landing) = plans::load(ctx, setup);
    drafts.extend(plans::items(ctx, &plans));
    drafts.extend(release::items(ctx, setup, &sources, &plans)?);
    let (forge_drafts, forge, forge_at) = forge::items(ctx, setup, forge);
    drafts.extend(forge_drafts);

    let inside_pot = std::env::var_os("POT_POLICY").is_some();
    let mut items: Vec<Item> = drafts.into_iter().map(|d| finish(ctx, d, inside_pot)).collect();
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
    assign_shorts(&mut items);
    items.sort_by(|a, b| order(a).cmp(&order(b)));

    let sources = Sources {
        git,
        tuteur,
        pot,
        hosts,
        doctor,
        landing,
        forge,
    };
    apply_hidden(ctx, &mut items, &sources);

    let summary = Summary::of(&ctx.host, &items);
    let mut inbox = Inbox {
        host: ctx.host.clone(),
        observed_at: crate::observe::Time(ctx.now),
        hidden: HiddenCount::of(&items),
        items,
        summary,
        housekeeping: Vec::new(),
        sources,
        forge_at,
    };
    inbox.recount();
    Ok(inbox)
}

/// Mark the hidden items, and drop the entries that are spent (best effort: hiding is only a preference).
fn apply_hidden(ctx: &Context, items: &mut [Item], sources: &Sources) {
    let dir = ctx.state_dir();
    let hidden = crate::hide::load(&dir);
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
    let revs: BTreeMap<&str, &str> = items.iter().map(|i| (i.id.as_str(), i.rev.as_str())).collect();
    let source_ok = |id: &str| {
        let state = match id.split(':').next().unwrap_or_default() {
            "git.unpushed" | "git.behind" | "git.dirty" | "git.worktrees" => &sources.git,
            "run" | "stop" => &sources.pot,
            "pin" => &sources.tuteur,
            "host" | "report" => &sources.hosts,
            "doctor" => return sources.doctor == State::Ok && sources.hosts == State::Ok,
            "plan" => &sources.landing,
            "release" => return sources.git == State::Ok && sources.landing == State::Ok,
            "pr" | "ci" => &sources.forge,
            _ => return false,
        };
        *state == State::Ok
    };
    let spent = |id: &str, e: &crate::hide::Entry| {
        crate::hide::spent(e, revs.get(id).copied(), source_ok(id), ctx.now)
    };
    if hidden.items.iter().any(|(id, e)| spent(id, e)) {
        let _ = crate::hide::update(&dir, |h| {
            let before = h.items.len();
            h.items.retain(|id, e| !spent(id, e));
            h.items.len() != before
        });
    }
}

/// Whether an item is a pot run in a scratch workspace: one under a temporary directory (`/tmp`, `/var/tmp` or
/// `$TMPDIR`), outside the home directory, that is no checkout grove knows. Agents clone there to test, and stop
/// there for grants nobody needs to give; such items are hidden by default (§12), and `--all` shows them.
fn in_scratch(ctx: &Context, item: &Item) -> bool {
    if !item.kind.starts_with("run.") || item.repo.is_some() {
        return false;
    }
    let Some(path) = item
        .facts
        .get("workspace")
        .and_then(|f| f.value.as_ref().ok())
        .and_then(Value::as_str)
        .map(Path::new)
    else {
        return false;
    };
    if path.starts_with(&ctx.home) {
        return false;
    }
    let mut temporary = vec![std::path::PathBuf::from("/tmp"), "/var/tmp".into()];
    if let Some(dir) = std::env::var_os("TMPDIR").filter(|d| !d.is_empty()) {
        temporary.push(dir.into());
    }
    temporary.iter().any(|t| path.starts_with(t))
}

/// Sort key: group order, then newest first (no time last), then id.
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
    let why_not = if d.next.is_empty() {
        None
    } else if inside_pot {
        Some("grove is inside a pot run (POT_POLICY is set)".to_string())
    } else if where_ != ctx.host {
        Some(format!(
            "it runs on {where_}; grove shows it and never runs it here"
        ))
    } else if class == Class::Manual {
        Some("a step is for a person to do".to_string())
    } else {
        d.blocked
    };
    Item {
        short: digest(id.as_bytes())[..6].to_string(),
        rev: digest(d.rev.to_string().as_bytes())[..12].to_string(),
        id,
        kind: d.kind,
        group: d.group,
        tier: tier_of(d.kind),
        title: d.title,
        repo: d.repo,
        at: d.at,
        facts: d.facts,
        class,
        where_,
        runs_here: why_not.is_none(),
        why_not,
        next: d.next,
        signs: d.signs,
        hidden: None,
        ends_when: d.ends_when,
        folded_into: None,
        repo_name: None,
    }
}

/// An id's first parts: `git.dirty:HOST`, `run:HOST`, `stop:HOST`, `pin:HOST`, `host:HOST`, `report:HOST`,
/// `doctor:HOST`; and `plan`, `release`, `pr` and `ci`, whose ids are the same on every host.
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
    let short = match kind {
        "run.review" => "run",
        "run.stopped" => "stop",
        "pin.behind" => "pin",
        "host.step" => "host",
        "host.report" => "report",
        "pot.doctor" => "doctor",
        other => other,
    };
    format!("{short}:{host}")
}

/// Lengthen the handles that two items share until each is unique.
fn assign_shorts(items: &mut [Item]) {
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

/// One item in full, as `grove show` prints it and the dashboard's detail pane shows it: about the item (id, repo,
/// class and where it runs, steps, what is signed, hidden, when it ends, rev), then its facts with sources and ages.
pub fn detail(ctx: &Context, item: &Item) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{}  {}  {}",
        item.kind,
        item.short,
        tilde_text(ctx, &item.title)
    );
    let mut about = output::Table::default();
    about.row(["id", &tilde_text(ctx, &item.id)]);
    if let Some(repo) = &item.repo {
        about.row(["repo", &tilde_text(ctx, repo)]);
    }
    if let Some(at) = &item.at {
        about.row(["at", at]);
    }
    let class = match &item.why_not {
        None if item.next.is_empty() => item.class.name().to_string(),
        None => format!("{}, runs here ({})", item.class.name(), item.where_),
        Some(why) => format!("{}, not here: {why}", item.class.name()),
    };
    about.row(["class", &class]);
    if item.next.is_empty() {
        about.row(["next", "nothing to run"]);
    }
    for (n, step) in item.next.iter().enumerate() {
        let label = if item.next.len() == 1 {
            "next".to_string()
        } else {
            format!("next {}", n + 1)
        };
        about.row([label, shown_step(ctx, step)]);
    }
    if let Some(signs) = &item.signs {
        for (n, line) in signs_lines(ctx, signs).into_iter().enumerate() {
            about.row([if n == 0 { "signs" } else { "" }.to_string(), line]);
        }
    }
    if let Some(hidden) = &item.hidden {
        about.row(["hidden".to_string(), hidden.display()]);
    }
    about.row(["ends when", item.ends_when]);
    about.row(["rev", &item.rev]);
    out.push_str(&about.render("  "));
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

/// A step for people.
pub fn shown_step(ctx: &Context, step: &Step) -> String {
    tilde_text(ctx, &step.display(|p: &Path| ctx.tilde(p)))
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
            group: "repos",
            tier: HOUSEKEEPING,
            title: String::new(),
            repo: None,
            at: None,
            facts: BTreeMap::new(),
            class: Class::None,
            where_: "h".into(),
            runs_here: true,
            why_not: None,
            next: Vec::new(),
            signs: None,
            hidden: None,
            ends_when: "",
            folded_into: None,
            repo_name: None,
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
            items,
            hidden: HiddenCount::default(),
            summary: Summary {
                items: 2,
                runs_here: 0,
                elsewhere: 0,
                needs_you: 0,
                housekeeping: 2,
            },
            housekeeping: Vec::new(),
            sources: Sources {
                git: State::Ok,
                tuteur: State::Ok,
                pot: State::Ok,
                hosts: State::Ok,
                doctor: State::Ok,
                landing: State::Ok,
                forge: State::Ok,
            },
            forge_at: None,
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
        };
        let v = serde_json::json!({"dirty": true, "modified": 1, "staged": 0, "path": "/home/u/src/a", "n": null});
        assert_eq!(shown_value(&ctx, &v), "dirty true, modified 1, path ~/src/a");
        assert_eq!(shown_value(&ctx, &serde_json::json!([])), "none");
    }
}
