//! Items from pot runners' published status (`pot-runner-status/1`): `runner.stopped` per repository whose runner's
//! newest run stopped for a grant that no grant has covered since (reserved-steps note §2.4).
//!
//! A runner's state is in its own `0700` home, so grove reads the status file a root service on that host writes
//! (`[hosts.HOST.runners.NAME] status = PATH`, for this host only). The grant runs as Daniel, through homelab's
//! `pot-runner-grant` wrapper, with a bundle of this host's checkout of the repository at its `HEAD`: grove builds
//! that argv from its own reads (the name, checked against the pattern; the checkout; its `HEAD`), never from text
//! in the status. Class `sign`: it grants in the person's name (inbox note, Decision 1). Bundling only reads the
//! checkout, so a production checkout does not block it.
//!
//! A status file that is missing, unparsable, not the contract, or older than an hour makes the `runner` source
//! `failed` (exit 3), and gives no items. No runners configured for this host: `absent`, which says nothing.

use std::collections::BTreeMap;

use serde_json::json;

use super::{Alt, Draft, repo_identity};
use crate::commands::Setup;
use crate::context::Context;
use crate::sources::State;
use crate::sources::runner::{self, RunnerRepo, RunnerStatus, RunnerStop};
use crate::step::{Class, Step};

/// The wrapper homelab puts on the runner host's `PATH` (`nixos/modules/pot-runner.nix`).
pub const GRANT: &str = "pot-runner-grant";

pub fn items(ctx: &Context, setup: &Setup) -> (Vec<Draft>, State) {
    let runners = setup.config.runners_on(&ctx.host);
    if runners.is_empty() {
        return (
            Vec::new(),
            State::Absent(format!("no runners on {} in grove.toml", ctx.host)),
        );
    }
    let mut drafts = Vec::new();
    let mut failed = Vec::new();
    for config in runners {
        let path = ctx.expand(&config.status);
        match runner::read(&path, ctx.now) {
            Ok(status) => {
                let source = ctx.tilde(&path);
                for repo in &status.repos {
                    if let Some(stop) = repo
                        .stop
                        .as_ref()
                        .filter(|s| s.reason == "grant" && !s.granted_since)
                    {
                        drafts.push(stopped(ctx, setup, &config.name, &source, &status, repo, stop));
                    }
                }
            }
            Err(why) => failed.push(format!("{} ({}): {why}", config.name, ctx.tilde(&path))),
        }
    }
    let state = if failed.is_empty() {
        State::Ok
    } else {
        State::Failed(failed.join("; "))
    };
    (drafts, state)
}

/// The repository's canonical identity (forge note §5): the status's URL rewritten to a configured forge's.
fn identity(setup: &Setup, url: &str) -> String {
    crate::forge::parse(url).map_or_else(
        || url.to_string(),
        |f| crate::forge::canonical(&setup.config.forges, f).id().to_string(),
    )
}

fn stopped(
    ctx: &Context,
    setup: &Setup,
    name: &str,
    source: &str,
    status: &RunnerStatus,
    repo: &RunnerRepo,
    stop: &RunnerStop,
) -> Draft {
    let now = ctx.now;
    let at = status.observed_at;
    let id = identity(setup, &repo.url);
    let checkout = setup
        .repos
        .iter()
        .find(|r| repo_identity(ctx, r).eq_ignore_ascii_case(&id));
    let commit = checkout.and_then(|r| crate::git::rev_parse(&r.path, "HEAD").ok().flatten());

    let mut facts = BTreeMap::new();
    facts.insert(
        "runner".into(),
        Draft::fact(
            json!({ "name": name, "status": source, "observed_at": status.observed_text, "pot": status.pot }),
            source,
            at,
        ),
    );
    facts.insert("run".into(), Draft::fact(&stop.run, source, at));
    facts.insert(
        "started".into(),
        Draft::fact(repo.newest.as_ref().and_then(|n| n.started.clone()), source, at),
    );
    facts.insert("reason".into(), Draft::fact(&stop.reason, source, at));
    facts.insert("wanted".into(), Draft::fact(&stop.wanted, source, at));
    facts.insert("fix".into(), Draft::fact(&stop.fix, source, at));
    facts.insert(
        "granted_since".into(),
        Draft::fact(stop.granted_since, source, at),
    );
    facts.insert(
        "checkout".into(),
        Draft::fact(checkout.map(|r| &r.path), "git", now),
    );
    facts.insert("commit".into(), Draft::fact(&commit, "git", now));

    let next = match (crate::config::runner_name(&repo.name), checkout, &commit) {
        (false, _, _) => Step::manual(format!(
            "the runner names the repository {:?}, which is not [a-z0-9][a-z0-9-]*: look with {GRANT} status on {}",
            repo.name, status.host
        )),
        (true, None, _) => Step::manual(format!("clone or pull {id} here first")),
        (true, Some(r), None) => Step::manual(format!("{} has no commit at HEAD", ctx.tilde(&r.path))),
        (true, Some(r), Some(sha)) => Step::run(
            [
                GRANT,
                "grant",
                &repo.name,
                "--from",
                &r.path.display().to_string(),
                "--commit",
                sha,
            ],
            &ctx.home,
            Class::Sign,
        ),
    };
    let host = if status.host.is_empty() {
        ctx.host.clone()
    } else {
        status.host.clone()
    };
    Draft {
        host: Some(host),
        kind: "runner.stopped",
        group: "runs",
        id: format!("{name}:{id}"),
        title: format!(
            "{}: {name}'s pot run {} stopped for a {}",
            escape(&repo.name),
            escape(&stop.run),
            escape(&stop.reason)
        ),
        repo: checkout.map(|r| repo_identity(ctx, r)).or(Some(id)),
        at: repo.newest.as_ref().and_then(|n| n.started.clone()),
        // Not the commit: the checkout's main moves with every synthesis, and the item must not come back each time.
        rev: json!({ "wanted": stop.wanted }),
        facts,
        next: vec![next],
        verb: None,
        also: vec![Alt::new(
            "status",
            "Runner status",
            vec![Step::run([GRANT, "status"], &ctx.home, Class::Read)],
        )],
        blocked: None,
        signs: None,
        signer: None,
        ends_when: "the runner's newest run of the repository is not stopped for a grant, or a grant covers it since",
    }
}

/// Text from a status file, for a title: control characters and the bidirectional formatting characters (which can
/// make a line read as another) as `\u{XXXX}`, so the title shows what the file says. Kept here until grove has one
/// escaping helper for every source (grove#51 adds one for asks).
fn escape(text: &str) -> String {
    let bidi = |c: char| matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    text.chars()
        .fold(String::with_capacity(text.len()), |mut out, c| {
            if c.is_control() || bidi(c) {
                use std::fmt::Write;
                let _ = write!(out, "\\u{{{:x}}}", u32::from(c));
            } else {
                out.push(c);
            }
            out
        })
}

#[cfg(test)]
mod tests {
    #[test]
    fn escape() {
        assert_eq!(super::escape("meetings"), "meetings");
        assert_eq!(
            super::escape("a\u{202e}b\u{1b}[31m\n"),
            "a\\u{202e}b\\u{1b}[31m\\u{a}"
        );
        assert_eq!(super::escape("\u{2066}\u{61c}é"), "\\u{2066}\\u{61c}é");
    }
}
