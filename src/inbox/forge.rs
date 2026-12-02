//! Items from forge facts (forge note §12, inbox note §1), read through the forge adapters' library structs, never
//! by parsing `grove forge` output.
//!
//! - `forge.pr`, `pr:FORGE_HOST/OWNER/NAME#N`: an open pull request that is yours, an agent's (`agent/*`), or
//!   requests your review; also a review request in a repository grove has no checkout of. Next: `grove open . --pr
//!   N` in the checkout (read); without a checkout, opening its URL is for you to do (manual).
//! - `forge.ci`, `ci:FORGE_HOST/OWNER/NAME@BRANCH`: red CI on a default branch. Next: `grove open . --ci` (read).
//! - The ids use the canonical forge identity (decision 6), so they are the same on every host and whatever a
//!   remote's spelling. `rev` covers head SHA, CI state, `review_requested` and `draft` (a PR), SHA and state (CI).
//! - Unknown forge facts produce no new items and end none: a failed refresh serves the cache with its ages.
//!
//! Forge writes (merge, re-run, comment) stay with their owners' tools (`fj`, `gh`, `asst land --plan`); grove
//! only opens the page.

use std::collections::BTreeMap;
use std::time::SystemTime;

use serde_json::json;

use super::Draft;
use crate::commands::Setup;
use crate::context::Context;
use crate::fact::Fact;
use crate::forge::api::State as CiState;
use crate::forge::read::{self, Mode, Report};
use crate::sources::State;
use crate::step::{Class, Step};

/// The forge items, the forge source's state, and when the forges' facts were last refreshed (the oldest of them;
/// none when a forge has no successful refresh).
pub fn items(ctx: &Context, setup: &Setup, mode: Mode) -> (Vec<Draft>, State, Option<SystemTime>) {
    if setup.config.forges.is_empty() {
        return (
            Vec::new(),
            State::Absent("no [forges] in grove.toml".into()),
            None,
        );
    }
    let report = read::read(ctx, setup, None, mode);
    let refreshed = report
        .forges
        .iter()
        .map(|f| f.refresh.get().map(|_| f.refresh.observed_at))
        .collect::<Option<Vec<_>>>()
        .and_then(|at| at.into_iter().min());
    (drafts(&report), report.state(), refreshed)
}

/// Refresh the forges' cache (`Mode::Refresh` now, `Mode::Auto` when stale) and return the source's state. The
/// dashboard calls it on a background thread; the inbox then reads the cache.
pub fn refresh(ctx: &Context, setup: &Setup, mode: Mode) -> State {
    if setup.config.forges.is_empty() {
        return State::Absent("no [forges] in grove.toml".into());
    }
    read::read(ctx, setup, None, mode).state()
}

#[allow(clippy::too_many_lines)] // the two kinds' facts, side by side
fn drafts(report: &Report) -> Vec<Draft> {
    let mut out = Vec::new();
    for repo in &report.repos {
        let source = report
            .forges
            .iter()
            .find(|f| f.name == repo.forge)
            .map_or("forge", |f| f.kind);
        if let Some(ci) = repo.ci.get().filter(|c| c.state == CiState::Failure) {
            let failing: Vec<_> = ci
                .contexts
                .iter()
                .filter(|c| c.state == CiState::Failure)
                .collect();
            let names: Vec<&str> = failing.iter().map(|c| c.name.as_str()).collect();
            let mut facts = BTreeMap::new();
            facts.insert(
                "ci".to_string(),
                Fact::known(
                    json!({
                        "forge": repo.forge,
                        "repo": repo.id,
                        "branch": ci.reference,
                        "sha": ci.sha,
                        "state": ci.state,
                        "failing": failing,
                    }),
                    source,
                    repo.ci.observed_at,
                ),
            );
            out.push(Draft {
                host: None,
                kind: "forge.ci",
                group: "forge",
                id: format!("{}@{}", repo.id, ci.reference),
                title: format!(
                    "{} {}: CI failure ({})",
                    repo.name,
                    ci.reference,
                    names.join(", ")
                ),
                repo: Some(repo.id.clone()),
                at: None,
                facts,
                rev: json!({ "sha": ci.sha, "state": ci.state }),
                next: vec![Step::run(["grove", "open", ".", "--ci"], &repo.path, Class::Read)],
                also: Vec::new(),
                blocked: None,
                signs: None,
                ends_when: "CI on the default branch is green, or a newer commit is",
            });
        }
        let Some(pulls) = repo.pulls.get() else {
            continue;
        };
        for p in pulls.iter().filter(|p| p.mine || p.agent || p.review_requested) {
            let why = if p.review_requested {
                "review requested"
            } else if p.mine {
                "yours"
            } else {
                "an agent's"
            };
            let mut facts = BTreeMap::new();
            facts.insert(
                "pull".to_string(),
                Fact::known(
                    json!({
                        "forge": repo.forge,
                        "repo": repo.id,
                        "number": p.pull.number,
                        "title": p.pull.title,
                        "author": p.pull.author,
                        "head": p.pull.head,
                        "head_sha": p.pull.head_sha,
                        "base": p.pull.base,
                        "draft": p.pull.draft,
                        "review_requested": p.review_requested,
                        "mine": p.mine,
                        "agent": p.agent,
                        "ci": { "state": p.ci.state, "contexts": p.ci.contexts },
                        "url": p.pull.url,
                    }),
                    source,
                    repo.pulls.observed_at,
                ),
            );
            let draft = if p.pull.draft { ", draft" } else { "" };
            out.push(Draft {
                host: None,
                kind: "forge.pr",
                group: "forge",
                id: format!("{}#{}", repo.id, p.pull.number),
                title: format!(
                    "{} #{}: {} ({why}{draft}, CI {})",
                    repo.name, p.pull.number, p.pull.title, p.ci.state
                ),
                repo: Some(repo.id.clone()),
                at: p.pull.updated_at.clone(),
                facts,
                rev: json!({
                    "head_sha": p.pull.head_sha,
                    "ci": p.ci.state,
                    "review_requested": p.review_requested,
                    "draft": p.pull.draft,
                }),
                next: vec![Step::run(
                    ["grove", "open", ".", "--pr", &p.pull.number.to_string()],
                    &repo.path,
                    Class::Read,
                )],
                also: Vec::new(),
                blocked: None,
                signs: None,
                ends_when: "the pull request is closed or merged",
            });
        }
    }
    for forge in &report.forges {
        let Some(hits) = forge.review_requested.get() else {
            continue;
        };
        for hit in hits.iter().filter(|h| !h.checked_out) {
            let mut facts = BTreeMap::new();
            facts.insert(
                "pull".to_string(),
                Fact::known(
                    json!({
                        "forge": forge.name,
                        "repo": hit.repo,
                        "number": hit.number,
                        "title": hit.title,
                        "author": hit.author,
                        "review_requested": true,
                        "checked_out": false,
                        "url": hit.url,
                    }),
                    forge.kind,
                    forge.review_requested.observed_at,
                ),
            );
            out.push(Draft {
                host: None,
                kind: "forge.pr",
                group: "forge",
                id: format!("{}#{}", hit.repo, hit.number),
                title: format!(
                    "{} #{}: {} (review requested, not checked out)",
                    hit.repo, hit.number, hit.title
                ),
                repo: Some(hit.repo.clone()),
                at: hit.updated_at.clone(),
                facts,
                rev: json!({ "review_requested": true, "updated_at": hit.updated_at }),
                next: vec![Step::manual(format!("open {} in a browser", hit.url))],
                also: Vec::new(),
                blocked: None,
                signs: None,
                ends_when: "the pull request is closed or merged, or no longer requests your review",
            });
        }
    }
    out
}
