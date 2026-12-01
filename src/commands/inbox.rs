//! `grove inbox`: what needs you, as items (`docs/reference/cli/inbox.md`). Derived each time; changes nothing.
//!
//! Exit: 3 when a source could not be read (the list may be missing items), else 10 when any item is listed,
//! else 0.

use std::fmt::Write;

use super::Setup;
use crate::context::Context;
use crate::error::Result;
use crate::exit::Exit;
use crate::inbox::{self, GROUPS, Inbox, Item};
use crate::output::{self, Table, plural};
use crate::sources::State;

pub fn run(ctx: &Context, address: Option<&str>, all: bool) -> Result<Exit> {
    let setup = Setup::load(ctx)?;
    // Resolve the address first, so a bad one fails before anything is read.
    let target = address.map(|a| setup.target(ctx, Some(a))).transpose()?;
    let mut inbox = inbox::collect(ctx, &setup)?;
    if let Some(target) = &target {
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
    let exit = exit(&inbox);
    if ctx.json {
        output::print_json("inbox", &inbox);
    } else {
        print_human(ctx, &inbox);
    }
    Ok(exit)
}

pub fn exit(inbox: &Inbox) -> Exit {
    if inbox.sources.partial() {
        Exit::Partial
    } else if inbox.visible() == 0 {
        Exit::Ok
    } else {
        Exit::NeedsYou
    }
}

fn print_human(ctx: &Context, inbox: &Inbox) {
    let mut table = Table::default();
    for item in &inbox.items {
        table.row([
            item.short.clone(),
            item.kind.to_string(),
            inbox::tilde_text(ctx, &item.title),
            item.class.name().to_string(),
        ]);
    }
    let rendered = table.render("  ");
    let mut group = None;
    for (line, item) in rendered.lines().zip(&inbox.items) {
        if group != Some(item.group) {
            if group.is_some() {
                println!();
            }
            println!("{}", item.group);
            group = Some(item.group);
        }
        println!("{line}");
        print_steps(ctx, item);
    }
    if !inbox.items.is_empty() {
        println!();
    }
    println!("{}", summary_line(inbox));
    for (what, state) in [
        ("git", &inbox.sources.git),
        ("runs", &inbox.sources.pot),
        ("pins", &inbox.sources.tuteur),
        ("hosts", &inbox.sources.hosts),
        ("doctor", &inbox.sources.doctor),
        ("landing", &inbox.sources.landing),
        ("forge", &inbox.sources.forge),
    ] {
        // No release.plans, or no [forges], is a choice, not something unknown.
        let chosen = match (what, state) {
            ("landing", State::Absent(_)) => true,
            ("forge", State::Absent(d)) => d.starts_with("no [forges]"),
            _ => false,
        };
        if chosen {
            continue;
        }
        // No pot is said once, by `runs`.
        if what == "doctor"
            && matches!(inbox.sources.pot, State::Absent(_))
            && matches!(state, State::Absent(_))
        {
            continue;
        }
        if let State::Absent(detail) | State::Failed(detail) = state {
            println!("? {what}: {detail}");
        }
    }
}

/// `next:` lines under an item, and why it may not run here.
pub fn print_steps(ctx: &Context, item: &Item) {
    for step in &item.next {
        println!("    next: {}", inbox::shown_step(ctx, step));
    }
    if let Some(why) = &item.why_not {
        println!("    not here: {why}");
    }
    if let Some(hidden) = &item.hidden {
        println!("    hidden: {}", hidden.display());
    }
}

/// `8 items: 2 runs, 6 repos; 2 cannot run here`, or `nothing needs you`.
fn summary_line(inbox: &Inbox) -> String {
    let hidden = inbox.hidden.total();
    // Hidden items not listed: say how to see them.
    let listed_hidden = inbox.items.iter().any(|i| i.hidden.is_some());
    if inbox.items.is_empty() {
        return if hidden > 0 {
            format!("nothing needs you ({hidden} hidden: grove inbox --all)")
        } else {
            "nothing needs you".into()
        };
    }
    let groups: Vec<String> = GROUPS
        .iter()
        .filter_map(|g| {
            let n = inbox.items.iter().filter(|i| i.group == *g).count();
            (n > 0).then(|| format!("{n} {g}"))
        })
        .collect();
    let mut line = format!("{}: {}", plural(inbox.items.len(), "item"), groups.join(", "));
    let blocked = inbox.items.iter().filter(|i| !i.runs_here).count();
    if blocked > 0 {
        let _ = write!(line, "; {blocked} cannot run here");
    }
    if hidden > 0 {
        let _ = write!(line, "; {hidden} hidden");
        if !listed_hidden {
            line.push_str(" (grove inbox --all)");
        }
    }
    line
}
