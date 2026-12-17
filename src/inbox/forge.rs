//! Items from forge facts (forge note §12, inbox note §1), read through the forge adapters' library structs, never
//! by parsing `grove forge` output.
//!
//! - `forge.pr`, `pr:FORGE_HOST/OWNER/NAME#N`: an open pull request that is yours, an agent's (`agent/*`), an
//!   upgrade bot's (tuteur's `patterns/upgrade`, or a branch in `[inbox] upgrade_branches`), or requests your
//!   review; also a review request in a repository grove has no checkout of. tuteur's carries the `pin.behind`
//!   items it fixes (`pins::fold`). Next: `grove open . --pr
//!   N` in the checkout (read); without a checkout, opening its URL is for you to do (manual).
//! - `forge.ci`, `ci:FORGE_HOST/OWNER/NAME@BRANCH`: red CI on a default branch. Next: `grove open . --ci` (read).
//! - The ids use the canonical forge identity (decision 6), so they are the same on every host and whatever a
//!   remote's spelling. `rev` covers head SHA, CI state, `review_requested` and `draft` (a PR), SHA and state (CI).
//! - Unknown forge facts produce no new items and end none: a failed refresh serves the cache with its ages.
//!
//! Forge writes (merge, re-run, comment) stay with their owners' tools (`fj`, `gh`, `asst land --plan`): a
//! merge-ready pull request offers Merge as `gh pr merge` or `fj pr merge` argv (`merge`, reserved-steps note §1);
//! grove itself only reads.

use std::collections::BTreeMap;
use std::time::SystemTime;

use serde_json::json;

use super::land::{self, Land};
use super::merge::{self, Merge};
use super::{Alt, Draft};
use crate::commands::Setup;
use crate::context::Context;
use crate::fact::Fact;
use crate::forge::api::State as CiState;
use crate::forge::read::{self, Mode, PullView, RepoView, Report};
use crate::sources::State;
use crate::step::{Class, Step};

/// Each repository's open pull requests as the forge facts have them, by the repository's identity. A repository
/// whose pull requests are unknown is not in it.
pub type OpenPulls = BTreeMap<String, Pulls>;

/// One repository's open pull requests (head branch and number), and when the forge listed them: a list from the
/// cache can be older than a plan, so a pull request missing from it may have been opened since.
#[derive(Debug, Clone)]
pub struct Pulls {
    pub observed_at: SystemTime,
    pub pulls: Vec<(String, u64)>,
}

/// The forge items, the forge source's state, when the forges' facts were last refreshed (the oldest of them; none
/// when a forge has no successful refresh), and the open pull requests (for a prepared release's Write plan).
pub fn items(ctx: &Context, setup: &Setup, mode: Mode) -> (Vec<Draft>, State, Option<SystemTime>, OpenPulls) {
    if setup.config.forges.is_empty() {
        return (
            Vec::new(),
            State::Absent("no [forges] in grove.toml".into()),
            None,
            OpenPulls::new(),
        );
    }
    let report = read::read(ctx, setup, None, mode);
    let refreshed = report
        .forges
        .iter()
        .map(|f| f.refresh.get().map(|_| f.refresh.observed_at))
        .collect::<Option<Vec<_>>>()
        .and_then(|at| at.into_iter().min());
    let open = report
        .repos
        .iter()
        .filter_map(|r| {
            let pulls = r.pulls.get()?;
            Some((
                r.id.clone(),
                Pulls {
                    observed_at: r.pulls.observed_at,
                    pulls: pulls
                        .iter()
                        .filter(|p| !r.closed.contains(&p.pull.number))
                        .map(|p| (p.pull.head.clone(), p.pull.number))
                        .collect(),
                },
            ))
        })
        .collect();
    (drafts(ctx, setup, &report), report.state(), refreshed, open)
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
fn drafts(ctx: &Context, setup: &Setup, report: &Report) -> Vec<Draft> {
    let mut out = Vec::new();
    for repo in &report.repos {
        let source = report
            .forges
            .iter()
            .find(|f| f.name == repo.forge)
            .map_or("forge", |f| f.kind);
        let config = setup.config.forges.iter().find(|f| f.name == repo.forge);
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
                verb: None,
                also: Vec::new(),
                blocked: None,
                signs: None,
                signer: None,
                ends_when: "CI on the default branch is green, or a newer commit is",
            });
        }
        let Some(pulls) = repo.pulls.get() else {
            continue;
        };
        // A pull request grove read closed after this list was fetched has ended (tiers note §5).
        let open = pulls.iter().filter(|p| !repo.closed.contains(&p.pull.number));
        for p in open.filter(|p| p.mine || p.agent || p.upgrade || p.review_requested) {
            let why = if p.review_requested {
                "review requested"
            } else if p.upgrade {
                "an upgrade bot's"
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
                        "upgrade": p.upgrade,
                        "ci": { "state": p.ci.state, "contexts": p.ci.contexts },
                        "url": p.pull.url,
                        "mergeable": p.pull.mergeable,
                    }),
                    source,
                    repo.pulls.observed_at,
                ),
            );
            let draft = if p.pull.draft { ", draft" } else { "" };
            let open = vec![Step::run(
                ["grove", "open", ".", "--pr", &p.pull.number.to_string()],
                &repo.path,
                Class::Read,
            )];
            let landing = landing(ctx, setup, repo, p);
            if let Some(land) = &landing {
                facts.insert("land".to_string(), Fact::known(land.fact.clone(), "git", ctx.now));
            }
            let merging = config.and_then(|c| {
                let authority = authority(setup, repo, p, landing.as_ref());
                merge::plan(ctx, c.kind, &c.host, repo, p, authority.as_deref())
            });
            if let Some(m) = &merging {
                facts.insert(
                    "merge".to_string(),
                    Fact::known(m.fact.clone(), source, repo.pulls.observed_at),
                );
            }
            let (verb, next, also) = choices(landing.as_ref(), merging.as_ref(), &p.pull.head, open);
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
                    "land": landing.as_ref().map(|l| &l.fact),
                    "mergeable": merging.as_ref().map(|m| &m.fact["mergeable"]),
                    "merger": merging.as_ref().map(|m| &m.fact["merger"]),
                    "approvals": merging.as_ref().map(|m| &m.fact["approvals"]["have"]),
                }),
                next,
                verb,
                also,
                blocked: None,
                signs: None,
                signer: landing.and_then(|l| l.signer),
                ends_when: "the pull request is closed or merged",
            });
        }
    }
    for forge in &report.forges {
        if let (Some(why), Some(config)) = (
            &forge.credential,
            setup.config.forges.iter().find(|f| f.name == forge.name),
        ) {
            out.push(credential(ctx, config, why));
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
                verb: None,
                also: Vec::new(),
                blocked: None,
                signs: None,
                signer: None,
                ends_when: "the pull request is closed or merged, or no longer requests your review",
            });
        }
    }
    out
}

/// Land for a pull request that is yours or an agent's, in a repository checked out here, that is no draft.
fn landing(ctx: &Context, setup: &Setup, repo: &RepoView, p: &PullView) -> Option<Land> {
    if !(p.mine || p.agent) || p.pull.draft {
        return None;
    }
    let checkout = setup.repos.iter().find(|r| r.path == repo.path)?;
    let remote = checkout.primary_remote()?;
    land::plan(
        ctx,
        &repo.path,
        &remote.name,
        &land::Head {
            branch: &p.pull.head,
            sha: &p.pull.head_sha,
            base: &p.pull.base,
            ci: &p.ci.state,
        },
    )
}

/// The authority paths a candidate's head touches: Land's, or read with git in its checkout; `None` when unknown
/// (no checkout here, or its head not fetched).
fn authority(setup: &Setup, repo: &RepoView, p: &PullView, land: Option<&Land>) -> Option<Vec<String>> {
    p.merge.as_ref()?;
    if let Some(land) = land {
        return serde_json::from_value(land.fact["authority_paths"].clone()).ok()?;
    }
    let checkout = setup.repos.iter().find(|r| r.path == repo.path)?;
    let remote = checkout.primary_remote()?;
    land::authority_paths(&repo.path, &remote.name, &p.pull.base, &p.pull.head_sha)
}

/// A pull request's verb, next and alternatives (reserved-steps note §1.4). Merge is Enter's action when the merge
/// is yours, ready, and no authority rule makes it a deliberate choice; Land then waits in the menu. Otherwise the
/// choice is Land's (below), with Merge in the menu when it is ready; a merge waiting on your approval opens the pull
/// request, with Land in the menu.
fn choices(
    land: Option<&Land>,
    merging: Option<&Merge>,
    head: &str,
    open: Vec<Step>,
) -> (Option<&'static str>, Vec<Step>, Vec<Alt>) {
    let ready = merging.and_then(|m| m.steps.clone());
    let (verb, next, mut also) = land_choices(land, open.clone());
    let Some(m) = merging else {
        return (verb, next, also);
    };
    if let Some(steps) = ready.clone().filter(|_| merge::enter_merges(&m.fact, head)) {
        let mut menu = vec![Alt::new("open", "Open PR", open)];
        if let Some(land) = land.filter(|l| l.fact["fast_forward"] != json!(false)) {
            menu.push(Alt::new("land", "Land", land.steps.clone()));
        }
        return (Some("Merge"), steps, menu);
    }
    // A release branch keeps Land and tag as Enter's (§1.4's first row); elsewhere a merge waiting on your approval
    // opens the pull request.
    if merge::needs_approval(&m.fact) && land::release_version(head).is_none() {
        // Enter opens it: the approval is given in the browser. Land stays in the menu when it is offered.
        let mut menu = Vec::new();
        if let Some(land) = land.filter(|l| l.fact["fast_forward"] != json!(false)) {
            menu.push(Alt::new("land", "Land", land.steps.clone()));
            if let Some((_, steps)) = &land.tag {
                menu.push(Alt::new("tag", "Land and tag", steps.clone()));
            }
        }
        return (None, open, menu);
    }
    if let Some(steps) = ready {
        also.push(Alt::new("merge", "Merge", steps));
    }
    (verb, next, also)
}

/// Land's choice: Land is Enter's action when it is ready (CI green at the head, a fast-forward, no authority path
/// touched), Land and tag when tuteur's check says ok; otherwise Enter opens the pull request and Land waits in the
/// menu, a deliberate choice. A head that is not a fast-forward offers no Land: git would refuse the push.
fn land_choices(land: Option<&Land>, open: Vec<Step>) -> (Option<&'static str>, Vec<Step>, Vec<Alt>) {
    let Some(land) = land.filter(|l| l.fact["fast_forward"] != json!(false)) else {
        return (None, open, Vec::new());
    };
    let mut also = vec![Alt::new("land", "Land", land.steps.clone())];
    if let Some((_, steps)) = &land.tag {
        also.push(Alt::new("tag", "Land and tag", steps.clone()));
    }
    if !land.ready {
        return (None, open, also);
    }
    let (verb, next) = if let Some((_, steps)) = &land.tag {
        also.retain(|a| a.key != "tag");
        ("Land and tag", steps.clone())
    } else {
        also.retain(|a| a.key != "land");
        ("Land", land.steps.clone())
    };
    also.insert(0, Alt::new("open", "Open PR", open));
    (Some(verb), next, also)
}

/// `forge.credential`, `credential:HOST:FORGE`: the forge's read credential is missing (its command is not
/// configured, not on `PATH`, or failed: a missing file), so its facts are unknown. The steps say how to make a read
/// token (forge note §9: Forgejo's `read:repository`, `read:issue` and `read:user`; GitHub's `gh auth login`, or a
/// fine-grained token with read access) and save it without echoing it, where the credential command reads it. They
/// are for a person (class `manual`): grove handles no token. It ends when the credential command prints one.
fn credential(ctx: &Context, forge: &crate::config::ForgeConfig, why: &str) -> Draft {
    let argv = forge.credential.clone().unwrap_or_default();
    // `cat PATH` (the setup guide's form): the file to save the token in.
    let file = match argv.as_slice() {
        [cat, path] if cat == "cat" => Some(ctx.expand(path)),
        _ => None,
    };
    let save = |file: &std::path::Path| {
        let shown = ctx.tilde(file);
        let dir = file.parent().map_or_else(|| "~".to_string(), |d| ctx.tilde(d));
        Step::manual(format!(
            "save it without echoing it (paste, then Enter): mkdir -p {dir}; (umask 077; read -rs t; printf '%s\\n' \"$t\" > {shown})"
        ))
    };
    let mut next = Vec::new();
    match forge.kind {
        crate::config::ForgeKind::Forgejo => {
            next.push(Step::manual(format!(
                "create a token at {}/user/settings/applications with scopes read:repository, read:issue and \
                 read:user (nothing write:)",
                forge.url
            )));
            match &file {
                Some(file) => next.push(save(file)),
                None => next.push(Step::manual(credential_says(&argv))),
            }
        }
        crate::config::ForgeKind::GitHub => match (&file, argv.first().map(String::as_str)) {
            (None, Some("gh")) => next.push(Step::manual("gh auth login, then check: gh auth token")),
            (Some(file), _) => {
                let settings = if forge.host == "github.com" {
                    "https://github.com/settings/personal-access-tokens/new".to_string()
                } else {
                    format!("{}/settings/tokens", forge.url)
                };
                next.push(Step::manual(format!(
                    "create a fine-grained token at {settings}: your repositories, Pull requests read, Commit \
                     statuses read, Metadata read"
                )));
                next.push(save(file));
            }
            (None, _) => next.push(Step::manual(credential_says(&argv))),
        },
    }
    if argv.is_empty() {
        next.push(Step::manual(format!(
            "set [forges.{}] credential in grove.toml, such as [\"cat\", \"~/.config/grove-forge/{}\"]",
            forge.name, forge.name
        )));
    }
    let mut facts = BTreeMap::new();
    facts.insert(
        "credential".to_string(),
        Fact::known(
            json!({ "forge": forge.name, "kind": forge.kind.name(), "url": forge.url, "command": argv, "why": why }),
            "grove.toml",
            ctx.now,
        ),
    );
    Draft {
        host: None,
        kind: "forge.credential",
        group: "forge",
        id: forge.name.clone(),
        title: format!("forge {}: no read credential ({why})", forge.name),
        repo: None,
        at: None,
        facts,
        rev: json!({ "why": why, "command": forge.credential }),
        next,
        verb: None,
        also: Vec::new(),
        blocked: None,
        signs: None,
        signer: None,
        ends_when: "the credential command prints a token (the next forge refresh)",
    }
}

/// What a credential command must do, when grove does not know where it reads from.
fn credential_says(argv: &[String]) -> String {
    format!(
        "make the credential command ({}) print the token on its first line",
        argv.join(" ")
    )
}
