//! Acting on items (`docs/concepts/inbox.md` §4): the confirm policy, the prompt, and running steps.
//!
//! The policy is one function, and so is the question a confirm class asks, so every front end (the CLI's line
//! prompt, the dashboard's dialog) agrees on what needs a `y` and what the person saw before giving it:
//!
//! - `read` and `local` run at once at a terminal; without one only with `--execute` (logged as such).
//! - `push`, `sign`, `merge` and `host` need a fresh `y` at a terminal, one per invocation, and never run without
//!   one.
//!
//! Steps run as the person: argv exec'd without a shell, in the step's `cwd`, with grove's environment and the
//! terminal's stdin, stdout and stderr. Output is never captured. Each step's start and end go to the action log.

use std::io::{BufRead, Write};
use std::process::{Command, Stdio};
use std::time::Instant;

use serde::Serialize;

use crate::context::Context;
use crate::error::Result;
use crate::inbox::Item;
use crate::log::{self, Confirmed};
use crate::step::{Class, Step};

/// What the policy says to do with an item that may run here.
#[derive(Debug, PartialEq, Eq)]
pub enum Policy {
    /// Run without asking.
    Run(Confirmed),
    /// Ask for a fresh `y`.
    Ask,
    /// A person has to decide; the reason.
    NeedsYou(String),
}

/// The confirm policy for a class, given whether stdin is a terminal and whether `--execute` was given.
pub fn policy(class: Class, tty: bool, execute: bool) -> Policy {
    match class {
        Class::Read | Class::Local if tty => Policy::Run(Confirmed::Key),
        Class::Read | Class::Local if execute => Policy::Run(Confirmed::Execute),
        Class::Read | Class::Local => {
            Policy::NeedsYou("no terminal; read and local steps run without one only with --execute".into())
        }
        Class::Push | Class::Sign | Class::Merge | Class::Host if tty => Policy::Ask,
        Class::Push | Class::Sign | Class::Merge | Class::Host => Policy::NeedsYou(format!(
            "{} steps need a fresh y at a terminal, and never run without one",
            class.name()
        )),
        Class::None => Policy::NeedsYou("there is nothing to run".into()),
        Class::Manual => Policy::NeedsYou("a step is for a person to do".into()),
    }
}

/// Why an item may not run, and a command that helps (when one does).
pub type Refusal = (String, Option<String>);

/// May this item run here: is it the state the person saw (`rev`), and does nothing forbid it here (another
/// host's, manual, production, inside a pot run)?
pub fn may_run(item: &Item, rev: Option<&str>) -> std::result::Result<(), Refusal> {
    if let Some(rev) = rev.filter(|r| *r != item.rev) {
        return Err((
            format!("it changed since rev {rev}; it is now rev {}", item.rev),
            Some(format!("grove show {}", item.short)),
        ));
    }
    match &item.why_not {
        Some(why) => Err((why.clone(), None)),
        None => Ok(()),
    }
}

/// The variables that mark an agent's (or a pot run's) environment, as homelab's `pot-runner-grant` checks them.
pub const AGENT_MARKERS: [&str; 4] = ["CLAUDECODE", "CODEX_SANDBOX", "POT", "POT_POLICY"];

/// The first agent marker set in this environment (non-empty), if any.
pub fn agent_marker() -> Option<&'static str> {
    marker_in(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty()))
}

fn marker_in(set: impl Fn(&str) -> bool) -> Option<&'static str> {
    AGENT_MARKERS.into_iter().find(|name| set(name))
}

/// How an item that may run is confirmed: the policy for its class, or why a person has to decide. A confirm class
/// (`push`, `sign`, `merge`, `host`) is refused under an agent marker, whatever the terminal: the `y` is a person's.
/// It is a guard against an agent answering by mistake, not a boundary (an agent can unset a variable); the lead
/// runs `grove do` in a Rex pane, which starts without them.
pub fn confirm(
    item: &Item,
    tty: bool,
    execute: bool,
    agent: Option<&str>,
) -> std::result::Result<Policy, Refusal> {
    if item.class >= Class::Push
        && item.class != Class::Manual
        && let Some(marker) = agent
    {
        return Err((
            format!(
                "an agent marker is set ({marker}): {} steps need a person's fresh y, in a terminal without one",
                item.class.name()
            ),
            Some(format!(
                "grove do {} in a pane of your own (a Rex pane starts without it)",
                item.short
            )),
        ));
    }
    match policy(item.class, tty, execute) {
        Policy::NeedsYou(why) => {
            let try_ = matches!(item.class, Class::Read | Class::Local)
                .then(|| format!("grove do {} --execute", item.short));
            Err((why, try_))
        }
        policy => Ok(policy),
    }
}

/// The item, where it runs, its class, each step and what a signing step signs: shown before anything runs, by
/// `grove do` and by the dashboard.
pub fn header(ctx: &Context, item: &Item) -> Vec<String> {
    let mut lines = vec![
        format!(
            "{}  {}  {}",
            item.kind,
            item.short,
            crate::inbox::tilde_text(ctx, &item.title)
        ),
        format!("  on {}, class {}", item.where_, item.class.name()),
    ];
    if let Some(key) = item.chosen {
        lines.push(format!("  alternative {key}: {}", item.verb));
    }
    if item.kind == crate::inbox::asks::KIND {
        // The title is the agent's: escaped, as every string the ask's lines show.
        lines[0] = format!(
            "{}  {}  {}",
            item.kind,
            item.short,
            crate::asks::quoted(&item.title)
        );
        lines.extend(crate::inbox::asks::shown(item));
        return lines;
    }
    for (n, step) in item.next.iter().enumerate() {
        lines.push(format!("  {}  {}", n + 1, crate::inbox::shown_step(ctx, step)));
    }
    if let Some(signs) = &item.signs {
        for (n, line) in crate::inbox::signs_lines(ctx, signs).iter().enumerate() {
            lines.push(format!("  {}  {line}", if n == 0 { "signs" } else { "     " }));
        }
    }
    if let Some(signer) = signer(item) {
        lines.push(format!("  signed with {signer}"));
    }
    if let Some(merges) = &item.merges {
        for (n, line) in crate::inbox::merge::lines(merges).iter().enumerate() {
            lines.push(format!("  {}  {line}", if n == 0 { "merges" } else { "      " }));
        }
    } else if item.kind == "forge.pr" && item.class >= Class::Push {
        lines
            .push("  the forge marks the pull request merged when its commit reaches the base branch".into());
    }
    lines
}

/// Which key a signing step without a file signs with (a release tag), when the item has such a step.
fn signer(item: &Item) -> Option<&str> {
    item.signer
        .as_deref()
        .filter(|_| item.next.iter().any(|s| s.class() == Class::Sign))
}

/// What a confirm class asks before its fresh `y`: host, class, the steps and what is signed.
pub fn question(ctx: &Context, item: &Item) -> String {
    if item.kind == crate::inbox::asks::KIND {
        return crate::inbox::asks::question(item);
    }
    let steps: Vec<String> = item
        .next
        .iter()
        .map(|s| crate::inbox::shown_step(ctx, s))
        .collect();
    let mut question = format!(
        "run {} on {}: {}",
        item.class.name(),
        item.where_,
        steps.join("; ")
    );
    if let Some(signs) = &item.signs {
        question.push_str(", signing ");
        question.push_str(&crate::inbox::signs_lines(ctx, signs).join("; "));
    }
    if let Some(signer) = signer(item) {
        question.push_str(", signed with ");
        question.push_str(signer);
    }
    if let Some(merges) = &item.merges {
        question.push_str(", merging ");
        question.push_str(&merged(merges));
    }
    question.push('?');
    question
}

/// `HOST/OWNER/NAME #N into BASE at SHA, a merge commit`.
fn merged(m: &crate::inbox::merge::Merges) -> String {
    format!(
        "{} #{} into {} at {}, a {}",
        m.repo, m.number, m.base, m.head_sha, m.style
    )
}

/// What several Lands and Merges ask before their one fresh `y`: every pull request and its steps, as shown.
pub fn question_many(ctx: &Context, items: &[&Item]) -> String {
    let host = items.first().map_or("", |i| i.where_.as_str());
    if items.iter().all(|i| i.merges.is_none()) {
        let steps: Vec<String> = items
            .iter()
            .flat_map(|i| i.next.iter().map(|s| crate::inbox::shown_step(ctx, s)))
            .collect();
        return format!(
            "land {} pull requests on {host} (push): {}?",
            items.len(),
            steps.join("; ")
        );
    }
    let each: Vec<String> = items
        .iter()
        .map(|i| {
            let steps: Vec<String> = i.next.iter().map(|s| crate::inbox::shown_step(ctx, s)).collect();
            let what = match &i.merges {
                Some(m) => format!("merge {}", merged(m)),
                None => format!("land {}", i.title),
            };
            format!("{what}: {}", steps.join("; "))
        })
        .collect();
    let verb = if items.iter().all(|i| i.merges.is_some()) {
        "merge"
    } else {
        "land and merge"
    };
    let class = items.iter().map(|i| i.class).max().unwrap_or(Class::Push).name();
    format!(
        "{verb} {} pull requests on {host} ({class}): {}?",
        items.len(),
        each.join(" | ")
    )
}

/// Whether a step of the item merges a pull request: then `grove do` reads its forge facts past the cache before it
/// shows anything (reserved-steps note §1.3).
pub fn merges(item: &Item) -> bool {
    item.merges.is_some()
}

/// Read the forge facts of these items' repositories again past the cache (a narrowed refresh), so the inbox
/// derived next shows the head, CI and `mergeable` as they are now. Nothing when none merges. When they cannot be
/// read now (the forge fails, the credential is missing), why: the cache's facts are not shown as current, and the
/// merge runs nothing.
pub fn reread_merges(
    ctx: &Context,
    setup: &crate::commands::Setup,
    items: &[&Item],
) -> std::result::Result<(), String> {
    let merging: Vec<&Item> = items.iter().copied().filter(|i| merges(i)).collect();
    if merging.is_empty() {
        return Ok(());
    }
    let repos: Vec<String> = merging.iter().flat_map(|i| i.touches()).collect();
    let which: Vec<usize> = setup
        .repos
        .iter()
        .enumerate()
        .filter(|(_, r)| repos.contains(&crate::inbox::repo_identity(ctx, r)))
        .map(|(i, _)| i)
        .collect();
    if setup.config.forges.is_empty() || which.is_empty() {
        return Err(format!("{} is on no forge grove reads here", repos.join(", ")));
    }
    let report = crate::forge::read::read(ctx, setup, Some(&which), crate::forge::read::Mode::Refresh);
    let mut why = Vec::new();
    for repo in &report.repos {
        let forge = report.forges.iter().find(|f| f.name == repo.forge);
        if let Some(Err(e)) = forge.map(|f| &f.refresh.value) {
            why.push(format!("{}: {e}", repo.name));
        } else if let Err(e) = &repo.pulls.value {
            why.push(format!("{}: {e}", repo.name));
        }
    }
    if report.repos.is_empty() {
        why.push(format!("{}: not on a forge grove reads", repos.join(", ")));
    }
    if why.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "could not read its forge facts again, so the merge runs nothing ({})",
            why.join("; ")
        ))
    }
}

/// Re-derive the inbox and check that `shown` may run as the person saw it: still in the inbox, with the same rev,
/// steps and signed file, and nothing forbids it here (inside a pot run, another host's, manual, production). The
/// dashboard calls it after its key, and after the `y` of a confirm class; `grove do --rev` is the CLI's form. The
/// forges are read from the cache, as the dashboard showed them.
pub fn prepare(ctx: &Context, shown: &Item) -> std::result::Result<Item, Refusal> {
    if std::env::var_os("POT_POLICY").is_some() {
        return Err((
            "grove is inside a pot run (POT_POLICY is set): grove runs nothing there".into(),
            Some("run grove on the host, outside pot".into()),
        ));
    }
    // A merge is re-derived past the cache: its head, CI and `mergeable` as the forge has them now.
    if merges(shown) {
        let setup = crate::commands::Setup::load(ctx).map_err(|e| (e.message, e.try_.or(e.fix)))?;
        reread_merges(ctx, &setup, &[shown])
            .map_err(|why| (why, Some("grove forge --refresh".to_string())))?;
    }
    let inbox = crate::inbox::derive(ctx, crate::inbox::ForgeMode::Cached)
        .map_err(|e| (e.message, e.try_.or(e.fix)))?;
    let Some(mut item) = inbox.items.into_iter().find(|i| i.id == shown.id) else {
        return Err((
            format!("{} is no longer in the inbox (it may have ended)", shown.short),
            Some("grove inbox".into()),
        ));
    };
    if let Some(key) = shown.chosen {
        let chosen = if key == "merge" {
            item.merge()
        } else {
            item.choose(key)
        };
        item = chosen.ok_or_else(|| {
            (
                format!("{} no longer offers {key}", shown.short),
                Some(format!("grove show {}", shown.short)),
            )
        })?;
    }
    may_run(&item, Some(&shown.rev))?;
    if item.next != shown.next || item.signs != shown.signs || item.merges != shown.merges {
        return Err((
            "its steps changed since they were shown".into(),
            Some(format!("grove show {}", item.short)),
        ));
    }
    Ok(item)
}

/// Read your writes: after `acted`'s steps ran, read again what they touched and update grove's saved inbox. The
/// forges' facts of the repositories the steps touched (`Item::touches`) are refreshed past the cache's time (a
/// narrowed refresh: only those repositories, and it leaves the rest of the cache as it was). Then each pull request
/// a step merged or landed is read by number (`reread_pulls`; only the items whose steps all exited 0, `ok`), and
/// one read closed is recorded in the forge cache. Then the inbox is derived again as of now (`forge` says how the
/// rest of the forges are read), and the saved inbox takes the touched repositories' items from it
/// (`inbox::saved::update`), but for an item whose pull request was not read closed: the saved one stays, marked
/// done and confirming.
pub fn read_again(
    ctx: &Context,
    setup: &crate::commands::Setup,
    acted: &[&Item],
    ok: &[bool],
    forge: crate::inbox::ForgeMode,
) -> Again {
    let ctx = Context {
        now: std::time::SystemTime::now(),
        ..ctx.clone()
    };
    let repos: Vec<String> = acted.iter().flat_map(|i| i.touches()).collect();
    let which: Vec<usize> = setup
        .repos
        .iter()
        .enumerate()
        .filter(|(_, r)| repos.contains(&crate::inbox::repo_identity(&ctx, r)))
        .map(|(i, _)| i)
        .collect();
    if !setup.config.forges.is_empty() && !which.is_empty() {
        crate::forge::read::read(&ctx, setup, Some(&which), crate::forge::read::Mode::Refresh);
    }
    let reread: Vec<Vec<Reread>> = acted
        .iter()
        .zip(ok.iter().chain(std::iter::repeat(&false)))
        .map(|(item, ok)| {
            if *ok {
                reread_pulls(&ctx, setup, item)
            } else {
                Vec::new()
            }
        })
        .collect();
    let ctx = Context {
        now: std::time::SystemTime::now(),
        ..ctx
    };
    let inbox = crate::inbox::collect_with(&ctx, setup, forge).ok();
    if let Some(after) = &inbox
        && std::env::var_os("POT_POLICY").is_none()
    {
        let keep: Vec<&str> = acted
            .iter()
            .zip(&reread)
            .filter(|(_, r)| r.iter().any(|r| !r.closed()))
            .map(|(i, _)| i.id.as_str())
            .collect();
        let _ = crate::inbox::saved::update(&ctx, acted, after, &keep);
    }
    Again { inbox, reread }
}

/// `read_again`, loading the setup first (the dashboard's form).
pub fn read_again_loaded(
    ctx: &Context,
    acted: &[&Item],
    ok: &[bool],
    forge: crate::inbox::ForgeMode,
) -> Again {
    match crate::commands::Setup::load(ctx) {
        Ok(setup) => read_again(ctx, &setup, acted, ok, forge),
        Err(_) => Again {
            inbox: None,
            reread: Vec::new(),
        },
    }
}

/// What `read_again` read: the inbox derived again (none when it could not be), and per acted item the pull
/// requests its steps merged or landed, read again.
pub struct Again {
    pub inbox: Option<crate::inbox::Inbox>,
    pub reread: Vec<Vec<Reread>>,
}

impl Again {
    /// How the `n`th acted item ended, in one line for people: `ended: …`, or why it is still listed.
    pub fn outcome(&self, n: usize, item: &Item) -> Vec<String> {
        let Some(after) = &self.inbox else {
            return vec!["? the inbox could not be read again: grove inbox".into()];
        };
        if after.items.iter().all(|i| i.id != item.id) {
            return vec![format!(
                "ended: {} {} is no longer in the inbox",
                item.kind, item.short
            )];
        }
        let reread = self.reread.get(n).map_or(&[][..], Vec::as_slice);
        if let Some(failed) = reread.iter().find(|r| r.unknown.is_some()) {
            if failed.state.as_deref() == Some("closed") {
                return vec![
                    format!(
                        "read {} closed but could not record it ({}): it stays in the inbox, done and confirming",
                        failed.slug_number(),
                        failed.unknown.as_deref().unwrap_or_default()
                    ),
                    "  try: grove forge --refresh".into(),
                ];
            }
            return vec![
                format!(
                    "could not read {} again ({}): it stays in the inbox, done and confirming",
                    failed.slug_number(),
                    failed.unknown.as_deref().unwrap_or_default()
                ),
                "  try: grove forge --refresh".into(),
            ];
        }
        if lands(item) && reread.iter().any(|r| r.state.as_deref() == Some("open")) {
            return vec![format!(
                "landed; the forge has not marked it merged yet: grove show {}",
                item.short
            )];
        }
        vec![format!("still in the inbox: grove show {}", item.short)]
    }
}

/// A pull request read again after a step merged or landed it (tiers note §5): its state, or why it could not be
/// read (`unknown` alone), or its state and why it was not recorded (`unknown` beside `state`: read closed, but the
/// forge cache's lock stayed busy, say). `grove do --json`'s `reread`.
#[derive(Debug, Clone, Serialize)]
pub struct Reread {
    /// `HOST/OWNER/NAME#N`.
    pub pull: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merged: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed_at: Option<crate::observe::Time>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unknown: Option<String>,
}

impl Reread {
    fn unknown(pull: String, why: String) -> Reread {
        Reread {
            pull,
            state: None,
            merged: None,
            observed_at: None,
            unknown: Some(why),
        }
    }

    /// Read closed, and recorded so.
    pub fn closed(&self) -> bool {
        self.state.as_deref() == Some("closed") && self.unknown.is_none()
    }

    /// `OWNER/NAME#N`, for people.
    pub fn slug_number(&self) -> &str {
        self.pull
            .split_once('/')
            .map_or(self.pull.as_str(), |(_, rest)| rest)
    }
}

/// Whether the item's steps land a pull request (a push the forge marks merged once it has processed it): a pull
/// request's Land or Land and tag, or a landing plan.
fn lands(item: &Item) -> bool {
    item.kind == "plan.land" || (item.kind == "forge.pr" && matches!(item.verb, "Land" | "Land and tag"))
}

/// The pull requests the item's steps merge or land, as (`HOST/OWNER/NAME`, number): a `forge.pr` run as Merge,
/// Land or Land and tag, itself; a `plan.land`, each `merge` entry's `REPO#N` (tiers note §5).
fn pulls_of(item: &Item) -> Vec<(String, u64)> {
    let fact = |name: &str| item.facts.get(name).and_then(|f| f.value.as_ref().ok());
    match item.kind {
        "forge.pr" if item.verb == "Merge" || lands(item) => fact("pull")
            .and_then(|p| Some((p.get("repo")?.as_str()?.to_string(), p.get("number")?.as_u64()?)))
            .into_iter()
            .collect(),
        "plan.land" => fact("entries")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
            .filter_map(|entry| {
                let mut words = entry.split_whitespace();
                (words.next()? == "merge").then_some(())?;
                let (repo, number) = words.next()?.rsplit_once('#')?;
                Some((repo.to_string(), number.parse().ok()?))
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// How long to wait before reading a landed pull request again while the forge still has it open: at most twice
/// more, 1 s and then 2 s later.
const LAND_RETRIES: [std::time::Duration; 2] = [
    std::time::Duration::from_secs(1),
    std::time::Duration::from_secs(2),
];

/// Read each pull request the item's steps merged or landed by number, past the cache
/// (`forge::read::pull_check`), and record the closed ones in the forge cache (`forge::read::record_closed`). A
/// landed one the forge still has open is read again (`LAND_RETRIES`). Nothing for an item that merges or lands
/// none.
pub fn reread_pulls(ctx: &Context, setup: &crate::commands::Setup, item: &Item) -> Vec<Reread> {
    let land = lands(item);
    pulls_of(item)
        .into_iter()
        .map(|(repo, number)| {
            let pull = format!("{repo}#{number}");
            let Some(index) = setup
                .repos
                .iter()
                .position(|r| crate::inbox::repo_identity(ctx, r) == repo)
            else {
                return Reread::unknown(pull, format!("{repo} is not a repository grove reads here"));
            };
            let mut waits = LAND_RETRIES.iter().filter(|_| land);
            loop {
                let now = Context {
                    now: std::time::SystemTime::now(),
                    ..ctx.clone()
                };
                let check = match crate::forge::read::pull_check(&now, setup, index, number) {
                    Ok(check) => check,
                    Err(why) => return Reread::unknown(pull, why),
                };
                if check.pull.state == "open"
                    && let Some(wait) = waits.next()
                {
                    std::thread::sleep(*wait);
                    continue;
                }
                let recorded = if check.pull.state == "open" {
                    None
                } else {
                    crate::forge::read::record_closed(&now, setup, index, &check).err()
                };
                return Reread {
                    pull,
                    state: Some(check.pull.state.clone()),
                    merged: Some(check.pull.merged),
                    observed_at: Some(check.observed_at),
                    // Read closed, but not recorded (the cache's lock stayed busy, say): it may still be listed.
                    unknown: recorded,
                };
            }
        })
        .collect()
}

/// Which front end started an action, for the log's `via`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    Cli,
    Tui,
}

impl Via {
    pub fn name(self) -> &'static str {
        match self {
            Via::Cli => "cli",
            Via::Tui => "tui",
        }
    }
}

/// Ask `question` on the controlling terminal and read the answer from it (`/dev/tty`), never from stdin: a `y`
/// piped into grove does not answer. `Err` when `/dev/tty` cannot be opened (no controlling terminal): then nothing
/// runs. A guard, not a boundary: whatever feeds the terminal itself (a pty, `script(1)`'s input) still answers.
pub fn ask_tty(question: &str) -> std::result::Result<bool, String> {
    let tty = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")
        .map_err(|e| format!("cannot open /dev/tty to ask ({e})"))?;
    let mut out = tty
        .try_clone()
        .map_err(|e| format!("cannot use /dev/tty ({e})"))?;
    Ok(ask(question, &mut std::io::BufReader::new(tty), &mut out))
}

/// Whether a confirm class can be asked here: stdin is a terminal and `/dev/tty` opens.
pub fn can_ask() -> bool {
    use std::io::IsTerminal;
    std::io::stdin().is_terminal()
        && std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/tty")
            .is_ok()
}

/// Ask `question` on `out` and read one line from `input`: only `y` runs; anything else, or end of input,
/// declines.
pub fn ask(question: &str, input: &mut impl BufRead, out: &mut impl Write) -> bool {
    let _ = write!(out, "{question} [y/N] ");
    let _ = out.flush();
    let mut answer = String::new();
    match input.read_line(&mut answer) {
        Ok(0) | Err(_) => {
            let _ = writeln!(out);
            false
        }
        Ok(_) => answer.trim() == "y",
    }
}

/// One step's outcome.
#[derive(Debug, Clone, Serialize)]
pub struct Ran {
    pub argv: Vec<String>,
    pub cwd: std::path::PathBuf,
    /// The exit code, or null when the step was killed by a signal or could not start.
    pub exit: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signal: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Ran {
    pub fn ok(&self) -> bool {
        self.exit == Some(0)
    }

    /// `exit 2`, `killed by signal 9`, `could not start: …`.
    pub fn outcome(&self) -> String {
        match (self.exit, self.signal, &self.error) {
            (_, _, Some(error)) => format!("could not start: {error}"),
            (Some(code), _, _) => format!("exit {code}"),
            (None, Some(signal), _) => format!("killed by signal {signal}"),
            (None, None, None) => "no exit code".into(),
        }
    }
}

/// Is a file to be signed still what grove showed: the same SHA-256, and byte-identical to its checkout's `HEAD`
/// blob? Checked immediately before a signing step runs, and again after it (inbox note §4, step 5).
pub fn still_shown(signs: &crate::inbox::Signs) -> std::result::Result<(), String> {
    let file = &signs.file;
    let shown = file.display();
    let bytes = std::fs::read(file).map_err(|e| format!("cannot read {shown}: {e}"))?;
    let now = crate::inbox::digest(&bytes);
    if now != signs.sha256 {
        return Err(format!(
            "{shown} is now sha256 {now}, not the SHA-256 grove showed ({})",
            signs.sha256
        ));
    }
    let dir = file.parent().unwrap_or(std::path::Path::new("/"));
    let top = crate::git::toplevel(dir)
        .ok()
        .flatten()
        .ok_or_else(|| format!("{shown} is not in a git checkout"))?;
    let rel = crate::git::canonical(file);
    let rel = rel
        .strip_prefix(&top)
        .map_err(|_| format!("{shown} is not inside {}", top.display()))?
        .to_string_lossy()
        .into_owned();
    let head = crate::git::blob(&top, "HEAD", &rel).map_err(|e| e.message)?;
    if head.as_deref() != Some(bytes.as_slice()) {
        return Err(format!(
            "{shown} is not its HEAD blob: grove signs only a committed file"
        ));
    }
    Ok(())
}

/// An ask changed, withdrawn or expired since it was shown runs nothing more: checked before each of its steps.
fn ask_still_shown(ctx: &Context, item: &Item) -> Result<()> {
    if item.kind != crate::inbox::asks::KIND {
        return Ok(());
    }
    let production = crate::commands::Setup::load(ctx)
        .map(|setup| crate::asks::production(&setup))
        .map_err(|e| crate::error::Error::new(format!("ran nothing more: {}", e.message)))?;
    crate::asks::still_shown(ctx, &production, &item.id, &item.rev).map_err(|why| {
        crate::error::Error::new(format!("ran nothing more: {why}"))
            .try_(format!("grove show {}", item.short))
    })
}

/// Numbers actions within one invocation, so `TIME-PID-N` is unique per host.
#[derive(Default)]
pub struct Counter(usize);

/// Run an item's steps in order, stopping at the first that fails. Human progress goes to stdout unless
/// `quiet` (JSON), where the steps' stdout goes to stderr, so grove's stdout stays one document.
pub fn run(
    ctx: &Context,
    item: &Item,
    confirmed: Confirmed,
    via: Via,
    counter: &mut Counter,
    quiet: bool,
) -> Result<Vec<Ran>> {
    let state = ctx.state_dir();
    let who = log::who();
    let of = item.next.len();
    let mut done = Vec::new();
    for (n, step) in item.next.iter().enumerate() {
        let Step::Run { argv, cwd, class } = step else {
            break; // a manual step never reaches here: runs_here is false
        };
        ask_still_shown(ctx, item)?;
        let signs = item.signs.as_ref().filter(|_| *class == Class::Sign);
        if let Some(signs) = signs {
            still_shown(signs).map_err(|why| {
                crate::error::Error::new(format!("signed nothing: {why}"))
                    .try_(format!("grove show {}", item.short))
            })?;
        }
        counter.0 += 1;
        let started = std::time::SystemTime::now();
        let action = format!(
            "{}-{}-{}",
            crate::output::timestamp(started).replace(['-', ':'], ""),
            std::process::id(),
            counter.0
        );
        log::append(
            &state,
            &log::Start {
                log: 1,
                event: "start",
                action: &action,
                at: crate::output::timestamp(started),
                who: &who,
                via: via.name(),
                host: &ctx.host,
                item: &item.id,
                rev: &item.rev,
                class: *class,
                confirmed,
                step: n + 1,
                of,
                argv,
                cwd,
                grove: env!("CARGO_PKG_VERSION"),
            },
        )?;
        let shown = crate::inbox::shown_step_of(ctx, &item.id, &Step::run(argv.clone(), cwd, *class));
        let shown = shown
            .split_once(" && ")
            .filter(|(cd, _)| cd.starts_with("cd "))
            .map_or(shown.as_str(), |(_, rest)| rest)
            .to_string();
        if !quiet {
            crate::outln!("step {} of {of}: {shown}", n + 1);
        }
        let _ = std::io::stdout().flush();
        let clock = Instant::now();
        let ran = spawn(argv, cwd, quiet);
        let ms = u64::try_from(clock.elapsed().as_millis()).unwrap_or(u64::MAX);
        log::append(
            &state,
            &log::End {
                log: 1,
                event: "end",
                action: &action,
                at: crate::output::timestamp(std::time::SystemTime::now()),
                exit: ran.exit,
                signal: ran.signal,
                ms,
                error: ran.error.clone(),
            },
        )?;
        if !quiet {
            crate::outln!("step {} of {of}: {}", n + 1, ran.outcome());
        }
        let ok = ran.ok();
        done.push(ran);
        if let Some(signs) = signs.filter(|_| ok) {
            still_shown(signs).map_err(|why| {
                crate::error::Error::new(format!(
                    "the file changed while it was signed, so the signature may not be over what was shown: {why}"
                ))
                .try_(format!("rm {}.sig, then grove show {}", signs.file.display(), item.short))
            })?;
        }
        if !ok {
            if !quiet {
                eprintln!(
                    "grove: step {} of {of} failed ({}): {shown}",
                    n + 1,
                    done.last().map(Ran::outcome).unwrap_or_default()
                );
            }
            break;
        }
    }
    Ok(done)
}

fn spawn(argv: &[String], cwd: &std::path::Path, quiet: bool) -> Ran {
    use std::os::unix::process::ExitStatusExt;
    let mut ran = Ran {
        argv: argv.to_vec(),
        cwd: cwd.to_path_buf(),
        exit: None,
        signal: None,
        error: None,
    };
    let Some((program, rest)) = argv.split_first() else {
        ran.error = Some("an empty argv".into());
        return ran;
    };
    let mut command = Command::new(program);
    command.args(rest).current_dir(cwd);
    if quiet {
        // Keep grove's stdout for its JSON: the step's stdout goes to the terminal's stderr.
        if let Ok(fd) = std::os::fd::AsFd::as_fd(&std::io::stderr()).try_clone_to_owned() {
            command.stdout(Stdio::from(fd));
        }
    }
    match command.status() {
        Ok(status) => {
            ran.exit = status.code();
            ran.signal = status.signal();
        }
        Err(e) => ran.error = Some(format!("{program}: {e}")),
    }
    ran
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_markers() {
        assert_eq!(marker_in(|_| false), None);
        assert_eq!(marker_in(|n| n == "CODEX_SANDBOX"), Some("CODEX_SANDBOX"));
        assert_eq!(marker_in(|n| n == "POT" || n == "CLAUDECODE"), Some("CLAUDECODE"));
    }

    #[test]
    fn confirm_policy() {
        use Class::*;
        for class in [Read, Local] {
            assert_eq!(policy(class, true, false), Policy::Run(Confirmed::Key));
            assert_eq!(policy(class, false, true), Policy::Run(Confirmed::Execute));
            assert!(matches!(policy(class, false, false), Policy::NeedsYou(_)));
        }
        for class in [Push, Sign, Merge, Host] {
            assert_eq!(policy(class, true, false), Policy::Ask);
            assert_eq!(policy(class, true, true), Policy::Ask);
            assert!(matches!(policy(class, false, true), Policy::NeedsYou(_)));
            assert!(matches!(policy(class, false, false), Policy::NeedsYou(_)));
        }
        assert!(matches!(policy(Manual, true, true), Policy::NeedsYou(_)));
        assert!(matches!(policy(None, true, true), Policy::NeedsYou(_)));
    }

    /// A checkout holding `plan.md`, committed: its path and the Signs grove showed for it.
    fn committed_plan() -> (tempfile::TempDir, crate::inbox::Signs) {
        let dir = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let ok = Command::new("git")
                .arg("-C")
                .arg(dir.path())
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@example.org",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_COUNT", "0")
                .env_remove("GIT_CONFIG_PARAMETERS")
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q"]);
        let file = dir.path().join("plan.md");
        std::fs::write(&file, "plan\n").unwrap();
        git(&["add", "plan.md"]);
        git(&["commit", "-q", "-m", "plan"]);
        let signs = crate::inbox::Signs {
            file: crate::git::canonical(&file),
            sha256: crate::inbox::digest(b"plan\n"),
            matches_head: true,
            namespace: "landing-plan",
            key: None,
            entries: Vec::new(),
            tags: Vec::new(),
        };
        (dir, signs)
    }

    #[test]
    fn a_signed_file_must_be_what_was_shown_and_head() {
        let (_dir, signs) = committed_plan();
        assert_eq!(still_shown(&signs), Ok(()));

        let mut other = signs.clone();
        other.sha256 = crate::inbox::digest(b"other\n");
        assert!(
            still_shown(&other)
                .unwrap_err()
                .contains("not the SHA-256 grove showed")
        );

        // Changed in the working tree after it was shown: neither the digest nor HEAD match.
        std::fs::write(&signs.file, "plan, edited\n").unwrap();
        assert!(
            still_shown(&signs)
                .unwrap_err()
                .contains("not the SHA-256 grove showed")
        );
        let mut edited = signs.clone();
        edited.sha256 = crate::inbox::digest(b"plan, edited\n");
        assert!(still_shown(&edited).unwrap_err().contains("not its HEAD blob"));

        std::fs::remove_file(&signs.file).unwrap();
        assert!(still_shown(&signs).unwrap_err().contains("cannot read"));
    }

    #[test]
    fn only_a_y_runs() {
        let answer = |text: &str| {
            let mut out = Vec::new();
            ask("run it?", &mut text.as_bytes(), &mut out)
        };
        assert!(answer("y\n"));
        assert!(!answer("yes\n"));
        assert!(!answer("Y\n"));
        assert!(!answer("\n"));
        assert!(!answer("n\n"));
        assert!(!answer("yy\n"));
        assert!(!answer(""));
        let mut out = Vec::new();
        ask("run it?", &mut "y\n".as_bytes(), &mut out);
        assert_eq!(String::from_utf8(out).unwrap(), "run it? [y/N] ");
    }
}
