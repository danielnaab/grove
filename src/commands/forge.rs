//! `grove forge [ADDRESS] [--refresh | --cached] [--json]`: open pull requests, review requests and CI, read only,
//! from the forges in `[forges]` (`docs/reference/cli/forge.md`, forge note §11).
//!
//! Exit: 0 when every configured forge read fine, none is configured, or a credential command is absent (or grove
//! is inside a pot run); 3 when a forge or a repository was unreadable (the rest of the output is complete); 1 for
//! a bad address. Never 10: the forge view decides nothing.

use std::fmt::Write;

use super::Setup;
use crate::context::Context;
use crate::error::Result;
use crate::exit::Exit;
use crate::fact::Fact;
use crate::forge::read::{self, ForgeView, Mode, RepoView, Report};
use crate::output::{self, Table, plural};
use crate::sources::State;

pub fn run(ctx: &Context, address: Option<&str>, mode: Mode) -> Result<Exit> {
    let setup = Setup::load(ctx)?;
    let target = address.map(|a| setup.target(ctx, Some(a))).transpose()?;
    let which = target.as_ref().map(|target| match target {
        crate::address::Target::Derived(_) => setup.observed(&setup.observer(ctx), target).0,
        _ => setup.indices(target),
    });
    let report = read::read(ctx, &setup, which.as_deref(), mode);
    let state = report.state();
    if ctx.json {
        output::print_json("forge", &report);
    } else if setup.config.forges.is_empty() {
        crate::outln!("no [forges] in grove.toml: grove reads no forge");
        crate::outln!("  try: grove config check (the [forges.NAME] table: docs/reference/config.md)");
    } else {
        print_human(ctx, &report);
    }
    Ok(match state {
        State::Failed(_) => Exit::Partial,
        _ => Exit::Ok,
    })
}

/// `now`, `4m ago`.
fn when(ctx: &Context, at: std::time::SystemTime) -> String {
    if at >= ctx.now {
        "now".into()
    } else {
        output::age(ctx.now, at)
    }
}

fn refreshed(ctx: &Context, forge: &ForgeView) -> String {
    let mut text = match &forge.refresh.value {
        Ok(_) => when(ctx, forge.refresh.observed_at),
        Err(_) => format!("unknown ({})", when(ctx, forge.refresh.observed_at)),
    };
    if forge.requests.not_modified > 0 {
        let _ = write!(
            text,
            " ({} of {} unchanged)",
            forge.requests.not_modified, forge.requests.total
        );
    }
    text
}

fn count<T>(fact: &Fact<T>, n: impl FnOnce(&T) -> usize) -> String {
    fact.get().map_or_else(|| "?".into(), |v| n(v).to_string())
}

#[allow(clippy::too_many_lines)] // two tables and the unknown lines, in the order they print
fn print_human(ctx: &Context, report: &Report) {
    let mut forges = Table::new(["FORGE", "REPOS", "OPEN PRS", "REVIEW", "CI RED", "REFRESHED"]);
    for forge in &report.forges {
        let repos: Vec<&RepoView> = report.repos.iter().filter(|r| r.forge == forge.name).collect();
        let open: Option<usize> = repos.iter().map(|r| r.pulls.get().map(Vec::len)).sum();
        let red = repos
            .iter()
            .filter(|r| {
                r.ci.get()
                    .is_some_and(|c| c.state == crate::forge::api::State::Failure)
            })
            .count();
        forges.row([
            forge.name.clone(),
            repos.len().to_string(),
            open.map_or_else(|| "?".into(), |n| n.to_string()),
            count(&forge.review_requested, Vec::len),
            red.to_string(),
            refreshed(ctx, forge),
        ]);
    }
    crate::out!("{}", forges.render(""));

    let mut rows = Table::new(["REPO", "PR", "HEAD", "AUTHOR", "CI", "NOTE"]);
    let mut any = false;
    for repo in &report.repos {
        if let Some(ci) = repo
            .ci
            .get()
            .filter(|c| c.state == crate::forge::api::State::Failure)
        {
            let failing: Vec<&str> = ci
                .contexts
                .iter()
                .filter(|c| c.state == crate::forge::api::State::Failure)
                .map(|c| c.name.as_str())
                .collect();
            rows.row([
                repo.name.clone(),
                "-".into(),
                ci.reference.clone(),
                "-".into(),
                "failure".into(),
                failing.join(", "),
            ]);
            any = true;
        }
        for pull in repo.pulls.get().into_iter().flatten() {
            let mut notes = Vec::new();
            if pull.review_requested {
                notes.push("review requested");
            }
            if pull.mine {
                notes.push("yours");
            }
            if pull.agent {
                notes.push("agent");
            }
            if pull.pull.draft {
                notes.push("draft");
            }
            rows.row([
                repo.name.clone(),
                format!("#{}", pull.pull.number),
                pull.pull.head.clone(),
                pull.pull.author.clone(),
                pull.ci.state.clone(),
                notes.join(", "),
            ]);
            any = true;
        }
    }
    if any {
        crate::outln!();
        crate::out!("{}", rows.render(""));
    }
    let elsewhere: Vec<_> = report
        .forges
        .iter()
        .filter_map(|f| f.review_requested.get())
        .flatten()
        .filter(|h| !h.checked_out)
        .collect();
    if !elsewhere.is_empty() {
        crate::outln!();
        crate::outln!("review requested in repositories not checked out:");
        for hit in elsewhere {
            crate::outln!("  {} #{}: {} ({})", hit.repo, hit.number, hit.title, hit.author);
        }
    }
    crate::outln!();
    crate::outln!("{}", summary(report));
    for forge in &report.forges {
        for (what, reason) in [
            ("refresh", forge.refresh.value.as_ref().err()),
            ("me", forge.me.value.as_ref().err()),
            ("review requests", forge.review_requested.value.as_ref().err()),
        ] {
            if let Some(reason) = reason {
                crate::outln!("? {}: {what}: {reason}", forge.name);
            }
        }
    }
    for repo in &report.repos {
        let inert = report
            .forges
            .iter()
            .any(|f| f.name == repo.forge && matches!(f.state, State::Absent(_)));
        if inert {
            continue;
        }
        for (what, reason) in [
            ("pulls", repo.pulls.value.as_ref().err()),
            ("ci", repo.ci.value.as_ref().err()),
        ] {
            if let Some(reason) = reason {
                crate::outln!("? {}: {what}: {reason}", repo.name);
            }
        }
    }
}

/// `2 forges, 6 repos, 3 open PRs (1 waiting on you), 1 red default branch`.
fn summary(report: &Report) -> String {
    let open: usize = report
        .repos
        .iter()
        .filter_map(|r| r.pulls.get())
        .map(Vec::len)
        .sum();
    let waiting: usize = report
        .repos
        .iter()
        .filter_map(|r| r.pulls.get())
        .flatten()
        .filter(|p| p.review_requested)
        .count()
        + report
            .forges
            .iter()
            .filter_map(|f| f.review_requested.get())
            .flatten()
            .filter(|h| !h.checked_out)
            .count();
    let red = report
        .repos
        .iter()
        .filter(|r| {
            r.ci.get()
                .is_some_and(|c| c.state == crate::forge::api::State::Failure)
        })
        .count();
    let mut line = format!(
        "{}, {}, {}",
        plural(report.forges.len(), "forge"),
        plural(report.repos.len(), "repo"),
        plural(open, "open PR")
    );
    if waiting > 0 {
        let _ = write!(line, " ({waiting} waiting on you)");
    }
    let _ = write!(
        line,
        ", {} red default branch{}",
        red,
        if red == 1 { "" } else { "es" }
    );
    line
}
