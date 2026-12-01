//! Items from git, read now: `git.unpushed`, `git.behind` (as of the last fetch) and `git.dirty`, per checkout.
//!
//! One `git status` per checkout, plus `git log -1` of HEAD and the upstream for a checkout that has an item.
//! A checkout git cannot read gives no items and makes the git source `failed` (exit 3).

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::json;

use super::{Draft, repo_identity, time};
use crate::commands::Setup;
use crate::context::Context;
use crate::git::{self, Commit, Status};
use crate::observe::tree_display;
use crate::parallel;
use crate::sources::State;
use crate::step::{Class, Step};

pub fn items(ctx: &Context, setup: &Setup) -> (Vec<Draft>, State) {
    let checkouts: Vec<(usize, &Path)> = setup
        .repos
        .iter()
        .enumerate()
        .flat_map(|(i, r)| r.checkouts.iter().map(move |c| (i, c.path.as_path())))
        .collect();
    let read = parallel::map(&checkouts, |&(i, path)| {
        let status = match git::status(path) {
            Ok(Ok(status)) => status,
            Ok(Err(reason)) | Err(crate::error::Error { message: reason, .. }) => return Err(reason),
        };
        Ok(checkout_items(ctx, setup, i, path, &status))
    });
    let mut drafts = Vec::new();
    let mut state = State::Ok;
    for (result, (_, path)) in read.into_iter().zip(&checkouts) {
        match result {
            Ok(found) => drafts.extend(found),
            Err(reason) => {
                if state == State::Ok {
                    state = State::Failed(format!("{}: {reason}", ctx.tilde(path)));
                }
            }
        }
    }
    (drafts, state)
}

/// What every item of one checkout shares.
struct Checkout<'a> {
    ctx: &'a Context,
    setup: &'a Setup,
    repo: usize,
    path: &'a Path,
    dir: String,
    label: String,
    identity: String,
    /// Why no step may run here: the repository is production on this host.
    blocked: Option<String>,
}

fn checkout_items(ctx: &Context, setup: &Setup, i: usize, path: &Path, status: &Status) -> Vec<Draft> {
    let repo = &setup.repos[i];
    let c = Checkout {
        ctx,
        setup,
        repo: i,
        path,
        dir: path.display().to_string(),
        label: checkout_label(ctx, setup, i, path),
        identity: repo_identity(ctx, repo),
        blocked: setup
            .groups
            .is_production(i)
            .then(|| format!("{} is production on {}: observed only", repo.name, ctx.host)),
    };
    let mut drafts = Vec::new();
    if let Some(branch) = &status.branch {
        drafts.extend(branch_item(&c, branch, status));
    }
    if status.tree.dirty {
        drafts.push(dirty(&c, status));
    }
    drafts
}

/// `git.unpushed` or `git.behind` for a checkout's branch, if either.
fn branch_item(c: &Checkout, branch: &str, status: &Status) -> Option<Draft> {
    let (ctx, path, dir, label) = (c.ctx, c.path, &c.dir, &c.label);
    let now = ctx.now;
    let upstream = status.upstream.as_ref().filter(|u| !u.gone);
    let ahead = upstream.and_then(|u| u.ahead).unwrap_or(0);
    let behind = upstream.and_then(|u| u.behind).unwrap_or(0);
    let repo = &c.setup.repos[c.repo];
    let no_upstream = status.upstream.is_none() && !repo.remotes.is_empty();

    let (kind, title, next, ends_when) = if ahead > 0 || no_upstream {
        let (title, argv) = if let Some(u) = upstream {
            (
                format!("{label}: {branch} {ahead} ahead of {}", u.name),
                vec!["git", "-C", dir, "push"],
            )
        } else {
            let remote = repo.primary_remote().map_or("origin", |r| r.name.as_str());
            (
                format!("{label}: {branch} has no upstream"),
                vec!["git", "-C", dir, "push", "-u", remote, branch],
            )
        };
        (
            "git.unpushed",
            title,
            Step::run(argv, path, Class::Push),
            "the branch is level with its upstream",
        )
    } else if behind > 0 && !status.tree.dirty {
        let name = upstream.map_or("its upstream", |u| u.name.as_str());
        (
            "git.behind",
            format!("{label}: {branch} {behind} behind {name}"),
            Step::run(
                ["git", "-C", dir, "merge", "--ff-only", "@{u}"],
                path,
                Class::Local,
            ),
            "the branch is level with its upstream, or ahead of it",
        )
    } else {
        return None;
    };

    let head = git::commit(path, "HEAD").ok().flatten();
    let up: Option<Commit> = upstream.and_then(|_| git::commit(path, "@{u}").ok().flatten());
    let sha = |c: &Option<Commit>| c.as_ref().map(|c| c.sha.clone());
    let mut facts = BTreeMap::new();
    facts.insert("branch".into(), Draft::fact(branch, "git", now));
    facts.insert(
        "upstream".into(),
        Draft::fact(upstream.map(|u| &u.name), "git", now),
    );
    facts.insert("ahead".into(), Draft::fact(ahead, "git", now));
    facts.insert("behind".into(), Draft::fact(behind, "git", now));
    facts.insert("tip".into(), Draft::fact(sha(&head), "git", now));
    facts.insert("upstream_tip".into(), Draft::fact(sha(&up), "git", now));
    // An unpushed branch dates from its tip; a branch behind, from the upstream's tip.
    let at = if kind == "git.unpushed" { &head } else { &up };
    Some(Draft {
        host: None,
        kind,
        group: "repos",
        id: format!("{dir}:{branch}"),
        title,
        repo: Some(c.identity.clone()),
        at: at.as_ref().map(|c| time(c.time)),
        rev: json!({ "tip": sha(&head), "upstream": sha(&up) }),
        facts,
        next: vec![next],
        blocked: c.blocked.clone(),
        signs: None,
        ends_when,
    })
}

fn dirty(c: &Checkout, status: &Status) -> Draft {
    let now = c.ctx.now;
    let mut changed = status.changed.clone();
    changed.sort();
    let mut facts = BTreeMap::new();
    facts.insert("tree".into(), Draft::fact(&status.tree, "git", now));
    facts.insert("changed".into(), Draft::fact(&changed, "git", now));
    Draft {
        host: None,
        kind: "git.dirty",
        group: "repos",
        id: c.dir.clone(),
        title: format!("{}: {}", c.label, tree_display(&status.tree)),
        repo: Some(c.identity.clone()),
        at: None,
        rev: json!({ "changed": changed }),
        facts,
        next: Vec::new(),
        blocked: None,
        signs: None,
        ends_when: "the tree is clean",
    }
}

/// `beta`, or `gamma (~/src/worktrees/gamma/feature)` for a worktree.
fn checkout_label(ctx: &Context, setup: &Setup, i: usize, path: &Path) -> String {
    let repo = &setup.repos[i];
    if path == repo.path {
        repo.name.clone()
    } else {
        format!("{} ({})", repo.name, ctx.tilde(path))
    }
}
