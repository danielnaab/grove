//! `grove inbox`: what needs you, as items (`docs/reference/cli/inbox.md`). Derived each time; changes nothing.
//!
//! Four tiers (`docs/concepts/tiers.md`): what needs you, listed in full, then what is for agents and the
//! housekeeping, one line per repository, and what is for another host, one line per host (`--tier TIER` lists one
//! tier in full instead; `--housekeeping` is `--tier housekeeping`). `--json` has every item, each with its `tier`.
//!
//! A full read saves its inbox in grove's state (`inbox::saved`); `--cached` prints that instead of reading, with the
//! hidden items marked as they are now, and reads in full only when nothing is saved. One full read runs at a time:
//! another waits for it, or with `--no-wait` prints the saved inbox instead.
//!
//! Exit: 3 when a source could not be read (the list may be missing items), else 10 when an item that needs you is
//! visible, else 11 when an item for agents is, else 0: housekeeping or elsewhere alone is 0 (Daniel, 2026-12-02;
//! tiers note §7.1), and `--tier` does not change it.

use std::fmt::Write;

use super::Setup;
use crate::context::Context;
use crate::error::Result;
use crate::exit::Exit;
use crate::inbox::{self, AGENTS, ELSEWHERE, GROUPS, HOUSEKEEPING, Inbox, Item, NEEDS_YOU};
use crate::output::{self, Table, plural};

pub fn run(ctx: &Context, address: Option<&str>, all: bool, tier: Option<&str>, how: Read) -> Result<Exit> {
    // Resolve the address first, so a bad one fails before anything is read. Without one, a saved inbox needs no
    // setup at all: no config, no repository.
    let mut setup = address.map(|_| Setup::load(ctx)).transpose()?;
    let target = match (&setup, address) {
        (Some(setup), Some(a)) => Some(setup.target(ctx, Some(a))?),
        _ => None,
    };
    let mut inbox = obtain(ctx, &mut setup, how)?;
    if let (Some(target), Some(setup)) = (&target, &setup) {
        let which = match target {
            crate::address::Target::Derived(_) => setup.observed(&setup.observer(ctx), target).0,
            _ => setup.indices(target),
        };
        let repos: Vec<String> = which
            .into_iter()
            .map(|i| inbox::repo_identity(ctx, &setup.repos[i]))
            .collect();
        inbox.retain(|item| item.repo.as_ref().is_some_and(|r| repos.contains(r)));
    }
    if !all {
        inbox.drop_hidden();
    }
    // The exit says what the inbox holds, whichever tier is listed.
    let exit = exit(&inbox);
    if let Some(tier) = tier {
        inbox.only_tier(tier);
    }
    match tier {
        _ if ctx.json => output::print_json("inbox", &inbox),
        Some(tier) if tier != NEEDS_YOU => print_tier(ctx, &inbox, tier),
        _ => print_human(ctx, &inbox),
    }
    Ok(exit)
}

/// How `grove inbox` gets its inbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Read {
    /// Read in full, after any full read already running (one at a time per state directory).
    Full,
    /// Read in full, unless one is already running: then print what the last one saved (`--no-wait`).
    NoWait,
    /// The saved inbox; a full read only when nothing is saved (`--cached`).
    Cached,
}

impl Read {
    /// From `--cached` and `--no-wait`.
    pub fn of(cached: bool, no_wait: bool) -> Read {
        match (cached, no_wait) {
            (true, _) => Read::Cached,
            (false, true) => Read::NoWait,
            (false, false) => Read::Full,
        }
    }
}

/// The inbox, saved or read as `how` says. A full read holds grove's inbox lock (`inbox::saved::Lock`) while it reads
/// and saves, so two never run at once: a second waits for the first (`Full`; `Cached` and `NoWait` with nothing saved,
/// which then print what the first saved), or prints the saved inbox instead (`NoWait`).
fn obtain(ctx: &Context, setup: &mut Option<Setup>, how: Read) -> Result<Inbox> {
    use inbox::saved::{self, Lock};
    // Inside a pot run grove reads no forge cache, and the saved inbox holds forge facts; what it reads there (every
    // forge fact unknown) must not replace it either. So there it reads in full, without the lock or the save.
    if std::env::var_os("POT_POLICY").is_some() {
        let setup = match setup {
            Some(setup) => setup,
            None => setup.insert(Setup::load(ctx)?),
        };
        return inbox::collect(ctx, setup);
    }
    let saved_if = |wanted: bool| if wanted { saved::load(ctx) } else { None };
    if let Some(saved) = saved_if(how == Read::Cached) {
        return Ok(saved);
    }
    let lock = match Lock::try_take(ctx) {
        Lock::Busy => {
            if let Some(saved) = saved_if(how == Read::NoWait) {
                return Ok(saved);
            }
            // Nothing saved yet: wait for the running read. `--cached` and `--no-wait` then print what it saved;
            // a plain `grove inbox` reads in full itself.
            let lock = Lock::take(ctx);
            if let Some(saved) = saved_if(how != Read::Full) {
                return Ok(saved);
            }
            lock
        }
        lock => lock,
    };
    let setup = match setup {
        Some(setup) => setup,
        None => setup.insert(Setup::load(ctx)?),
    };
    let inbox = inbox::collect(ctx, setup)?;
    // Best effort: what was read is printed even when it cannot be saved.
    let _ = saved::save(ctx, &inbox);
    drop(lock);
    Ok(inbox)
}

pub fn exit(inbox: &Inbox) -> Exit {
    if inbox.sources.partial() {
        Exit::Partial
    } else if inbox.visible_needs_you() > 0 {
        Exit::NeedsYou
    } else if inbox.visible_in(AGENTS) > 0 {
        Exit::ForAgents
    } else {
        Exit::Ok
    }
}

/// What needs you, in full, by group; then the folded tiers' lines: per repository for agents and housekeeping, per
/// host for elsewhere.
fn print_human(ctx: &Context, inbox: &Inbox) {
    let needs: Vec<&Item> = inbox.items.iter().filter(|i| i.tier == NEEDS_YOU).collect();
    let mut table = Table::default();
    for item in &needs {
        table.row(item_row(ctx, item));
    }
    let rendered = table.render("  ");
    let mut group = None;
    for (line, item) in rendered.lines().zip(&needs) {
        if group != Some(item.group) {
            if group.is_some() {
                crate::outln!();
            }
            crate::outln!("{}", item.group);
            group = Some(item.group);
        }
        crate::outln!("{line}");
        print_steps(ctx, item);
    }
    let mut above = !needs.is_empty();
    for (tier, them) in [(AGENTS, "them"), (ELSEWHERE, "them"), (HOUSEKEEPING, "it")] {
        let lines = inbox.lines_of(tier);
        if lines.is_empty() {
            continue;
        }
        if above {
            crate::outln!();
        }
        above = true;
        let heading = inbox::tier::heading(tier).unwrap_or(tier);
        crate::outln!("{heading} (grove inbox --tier {tier} lists {them})");
        let mut table = Table::default();
        for line in lines {
            table.row([inbox::tilde_text(ctx, &line.name), line.summary.clone()]);
        }
        crate::out!("{}", table.render("  "));
    }
    if !inbox.items.is_empty() {
        crate::outln!();
    }
    crate::outln!("{}", summary_line(inbox, &needs));
    for note in inbox.source_notes() {
        crate::outln!("{note}");
    }
    print_forge_age(ctx, inbox);
    print_cached(ctx, inbox);
}

/// How old the forges' facts are: they come from the cache while it is fresh (5 minutes), so a pull request merged
/// outside grove since stays listed until they are read again.
fn print_forge_age(ctx: &Context, inbox: &Inbox) {
    if let (Some(at), inbox::State::Ok | inbox::State::Failed(_)) = (inbox.forge_at, &inbox.sources.forge) {
        crate::outln!(
            "forge read {} (grove forge --refresh reads it again)",
            output::age(ctx.now, at)
        );
    }
}

/// Under a saved inbox (`--cached`), how old it is and what reads it again.
fn print_cached(ctx: &Context, inbox: &Inbox) {
    if inbox.cached {
        crate::outln!(
            "saved {} (grove inbox reads it again)",
            output::age(ctx.now, inbox.observed_at.0)
        );
    }
}

/// `grove inbox --tier TIER` for a folded tier: that tier in full, by its lines. Items folded into a cleanup item are
/// listed by it (its steps name each worktree), not on their own.
fn print_tier(ctx: &Context, inbox: &Inbox, tier: &str) {
    let groups = inbox::lines(tier, &inbox.items);
    let listed: Vec<&Item> = groups
        .iter()
        .flat_map(|(_, items)| items.iter().copied())
        .collect();
    let mut table = Table::default();
    for item in &listed {
        table.row(item_row(ctx, item));
    }
    let rendered = table.render("  ");
    let mut lines = rendered.lines();
    for (n, (line, items)) in groups.iter().enumerate() {
        if n > 0 {
            crate::outln!();
        }
        crate::outln!("{}  {}", inbox::tilde_text(ctx, &line.name), line.summary);
        for item in items {
            if let Some(line) = lines.next() {
                crate::outln!("{line}");
            }
            print_steps(ctx, item);
        }
    }
    if !groups.is_empty() {
        crate::outln!();
    }
    let line = if listed.is_empty() {
        match tier {
            AGENTS => "nothing for agents".to_string(),
            ELSEWHERE => "nothing for another host".to_string(),
            _ => "no housekeeping".to_string(),
        }
    } else {
        let mut line = match tier {
            AGENTS => format!(
                "{} for agents in {}",
                plural(listed.len(), "item"),
                repositories(groups.len())
            ),
            ELSEWHERE => format!("{} for {}", plural(listed.len(), "item"), hosts(groups.len())),
            _ => format!(
                "{} in {}",
                plural(listed.len(), "housekeeping item"),
                repositories(groups.len())
            ),
        };
        let blocked = listed
            .iter()
            .filter(|i| !i.runs_here && !i.next.is_empty())
            .count();
        if blocked > 0 && tier != ELSEWHERE {
            let _ = write!(line, "; {blocked} cannot run here");
        }
        line
    };
    crate::outln!("{}", with_hidden(line, inbox));
    for note in inbox.source_notes() {
        crate::outln!("{note}");
    }
    print_cached(ctx, inbox);
}

fn item_row(ctx: &Context, item: &Item) -> [String; 4] {
    [
        item.short.clone(),
        item.verb.to_string(),
        inbox::list_title(ctx, item),
        item.class.name().to_string(),
    ]
}

/// `next:` lines under an item, and why it may not run here.
pub fn print_steps(ctx: &Context, item: &Item) {
    for step in &item.next {
        crate::outln!("    next: {}", inbox::shown_step_of(ctx, &item.id, step));
    }
    if let Some(why) = &item.why_not {
        crate::outln!("    not here: {why}");
    }
    if let Some(hidden) = &item.hidden {
        crate::outln!("    hidden: {}", hidden.display());
    }
    if let Some(acted) = &item.acted {
        crate::outln!("    {}", acted.display(ctx.now));
    }
}

/// `grove inbox`'s summary line for an inbox (hidden items already left out), as `grove watch` shows it.
pub fn summary(inbox: &Inbox) -> String {
    let needs: Vec<&Item> = inbox.items.iter().filter(|i| i.tier == NEEDS_YOU).collect();
    summary_line(inbox, &needs)
}

/// `11 need you: 4 release, 2 runs, 5 hosts; 5 cannot run here · for agents: 3 in 2 repositories · elsewhere: 4 on
/// 1 host · housekeeping: 6 in 4 repositories`, or `nothing needs you · …`.
fn summary_line(inbox: &Inbox, needs: &[&Item]) -> String {
    let mut line = if needs.is_empty() {
        let hidden = inbox.hidden.total();
        let folded =
            !inbox.agents.is_empty() || !inbox.elsewhere.is_empty() || !inbox.housekeeping.is_empty();
        if !folded && hidden > 0 && !inbox.items.iter().any(|i| i.hidden.is_some()) {
            return format!("nothing needs you ({hidden} hidden: grove inbox --all)");
        }
        "nothing needs you".to_string()
    } else {
        let groups: Vec<String> = GROUPS
            .iter()
            .filter_map(|g| {
                let n = needs.iter().filter(|i| i.group == *g).count();
                (n > 0).then(|| format!("{n} {g}"))
            })
            .collect();
        let verb = if needs.len() == 1 { "needs" } else { "need" };
        let mut line = format!("{} {verb} you: {}", needs.len(), groups.join(", "));
        let blocked = needs.iter().filter(|i| !i.runs_here).count();
        if blocked > 0 {
            let _ = write!(line, "; {blocked} cannot run here");
        }
        line
    };
    if !inbox.agents.is_empty() {
        let _ = write!(
            line,
            " · for agents: {} in {}",
            inbox.summary.agents,
            repositories(inbox.agents.len())
        );
    }
    if !inbox.elsewhere.is_empty() {
        let _ = write!(
            line,
            " · elsewhere: {} on {}",
            inbox.summary.elsewhere,
            hosts(inbox.elsewhere.len())
        );
    }
    if !inbox.housekeeping.is_empty() {
        let _ = write!(
            line,
            " · housekeeping: {} in {}",
            inbox.summary.housekeeping,
            repositories(inbox.housekeeping.len())
        );
    }
    with_hidden(line, inbox)
}

/// The line, then how many items are hidden and, when none is listed, how to see them.
fn with_hidden(mut line: String, inbox: &Inbox) -> String {
    let hidden = inbox.hidden.total();
    if hidden > 0 {
        let listed_hidden = inbox.items.iter().any(|i| i.hidden.is_some());
        let _ = write!(line, " · {hidden} hidden");
        if !listed_hidden {
            line.push_str(" (grove inbox --all)");
        }
    }
    line
}

fn repositories(n: usize) -> String {
    if n == 1 {
        "1 repository".into()
    } else {
        format!("{n} repositories")
    }
}

fn hosts(n: usize) -> String {
    if n == 1 {
        "1 host".into()
    } else {
        format!("{n} hosts")
    }
}
