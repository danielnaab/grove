//! `grove forge [ADDRESS] [--refresh | --cached] [--json]`: open pull requests, review requests and CI, read only,
//! from the forges in `[forges]` (`docs/reference/cli/forge.md`, forge note §11).
//!
//! Exit: 0 when every configured forge read fine, none is configured, or a credential command is absent (or grove
//! is inside a pot run); 3 when a forge or a repository was unreadable (the rest of the output is complete); 1 for
//! a bad address. Never 10: the forge view decides nothing.
//!
//! `grove forge ADDRESS --pr N --expect-head SHA | --expect-merged SHA` reads one pull request now, past the cache,
//! and checks it: the read checks around a Forgejo merge, whose `fj pr merge` has no head guard (reserved-steps note
//! §1.3). Exit 0 when it is as expected; 10 when it is not (a person has to look); 1 when it cannot be read.

use std::fmt::Write;

use super::Setup;
use crate::context::Context;
use crate::error::Result;
use crate::exit::Exit;
use crate::fact::Fact;
use crate::forge::read::{self, ForgeView, Mode, PullCheck, RepoView, Report};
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

/// What `--pr N` expects of the pull request.
pub enum Expect {
    /// Open at this head, CI `success` there, and it merges cleanly.
    Head(String),
    /// Merged, with a merge commit one of whose parents is this SHA.
    Merged(String),
}

#[derive(serde::Serialize)]
struct CheckBody<'a> {
    check: &'a PullCheck,
    expect: serde_json::Value,
    ok: bool,
    /// What is not as expected, in words.
    differs: Vec<String>,
}

fn short(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

/// `grove forge ADDRESS --pr N --expect-…`.
pub fn check(
    ctx: &Context,
    address: &str,
    number: u64,
    expect_head: Option<String>,
    expect_merged: Option<String>,
) -> Result<Exit> {
    let expect = match (expect_head, expect_merged) {
        (Some(sha), None) => Expect::Head(sha),
        (None, Some(sha)) => Expect::Merged(sha),
        _ => {
            return Err(crate::error::Error::new(
                "--pr checks a pull request: give --expect-head SHA or --expect-merged SHA",
            )
            .try_("grove forge --help"));
        }
    };
    let setup = Setup::load(ctx)?;
    let target = setup.target(ctx, Some(address))?;
    let crate::address::Target::One(index) = target else {
        return Err(crate::error::Error::new(format!(
            "--pr reads one repository's pull request, and {address} names a group"
        ))
        .try_("grove forge REPO --pr N --expect-head SHA"));
    };
    let check = read::pull_check(ctx, &setup, index, number).map_err(|why| {
        crate::error::Error::new(format!(
            "cannot read pull request #{number} of {}: {why}",
            setup.repos[index].name
        ))
        .try_(format!("grove forge {address} --refresh"))
    })?;
    let name = format!("{}#{number}", check.slug);
    let (ok_line, expected, differs) = compare(&name, &check, &expect);
    let ok = differs.is_empty();
    if ctx.json {
        output::print_json(
            "forge",
            CheckBody {
                check: &check,
                expect: expected,
                ok,
                differs: differs.clone(),
            },
        );
    } else if ok {
        crate::outln!("{ok_line}");
    } else {
        eprintln!("grove: {}", differs.join("; "));
        eprintln!("  try: grove open {address} --pr {number}");
    }
    Ok(if ok { Exit::Ok } else { Exit::NeedsYou })
}

/// What the pull request is, against what was expected: the line when it is as expected, the expectation as JSON,
/// and what differs, in words.
fn compare(name: &str, check: &PullCheck, expect: &Expect) -> (String, serde_json::Value, Vec<String>) {
    let p = &check.pull;
    let mut differs = Vec::new();
    let (ok_line, expected) = match expect {
        Expect::Head(sha) => {
            if p.merged {
                differs.push(format!("{name} is already merged"));
            } else if p.state != "open" {
                differs.push(format!("{name} is {}", p.state));
            }
            if !p.head_sha.eq_ignore_ascii_case(sha) {
                differs.push(format!(
                    "{name} moved: its head is {}, not {}",
                    short(&p.head_sha),
                    short(sha)
                ));
            }
            if p.state == "open" && check.ci != Some("success") {
                differs.push(format!(
                    "CI at {} is {}, not success",
                    short(&p.head_sha),
                    check.ci.unwrap_or("unknown")
                ));
            }
            if p.state == "open" {
                match p.merges_cleanly() {
                    Some(true) => {}
                    Some(false) => differs.push("the forge says it does not merge cleanly".into()),
                    None => differs.push("the forge has not said whether it merges cleanly".into()),
                }
            }
            (
                format!(
                    "{name}: open at {}, CI success, merges cleanly: as expected",
                    short(&p.head_sha)
                ),
                serde_json::json!({ "head": sha }),
            )
        }
        Expect::Merged(sha) => {
            let merge = p.merge_commit_sha.as_deref().unwrap_or_default();
            let parents = check.parents.clone().unwrap_or_default();
            if !p.merged {
                differs.push(format!("{name} is not merged (it is {})", p.state));
            } else if merge.is_empty() {
                differs.push(format!("{name} merged, but the forge names no merge commit"));
            } else if !parents.iter().any(|x| x.eq_ignore_ascii_case(sha)) {
                let shown: Vec<&str> = parents.iter().map(|x| short(x)).collect();
                differs.push(format!(
                    "{name} merged ANOTHER HEAD: merge commit {}'s parents are {}, not {}",
                    short(merge),
                    shown.join(", "),
                    short(sha)
                ));
            }
            (
                format!(
                    "{name}: merged as {}, a merge commit of {}: as expected",
                    short(merge),
                    short(sha)
                ),
                serde_json::json!({ "merged": sha }),
            )
        }
    };
    (ok_line, expected, differs)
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
            if pull.upgrade {
                notes.push("upgrade");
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
