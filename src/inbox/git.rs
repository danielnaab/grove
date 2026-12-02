//! Items from git, read now: `git.unpushed`, `git.behind` (as of the last fetch) and `git.dirty`, per checkout;
//! and `git.worktrees`, one per repository whose old worktrees fold into it (`docs/concepts/inbox.md` §12).
//!
//! One `git status` per checkout, plus `git log -1` of HEAD and the upstream for a checkout that has an item.
//! A checkout git cannot read gives no items and makes the git source `failed` (exit 3).

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::json;

use super::{Alt, Draft, repo_identity, time};
use crate::commands::Setup;
use crate::context::Context;
use crate::git::{self, Commit, Status};
use crate::observe::tree_display;
use crate::parallel;
use crate::sources::State;
use crate::step::{Class, Step};

/// A member item's id and the id of the cleanup item it is folded into.
pub type Fold = (String, String);

pub fn items(ctx: &Context, setup: &Setup) -> (Vec<Draft>, State, Vec<Fold>) {
    let checkouts: Vec<(usize, &crate::discover::Checkout)> = setup
        .repos
        .iter()
        .enumerate()
        .flat_map(|(i, r)| r.checkouts.iter().map(move |c| (i, c)))
        .collect();
    let read = parallel::map(&checkouts, |&(i, checkout)| {
        let path = checkout.path.as_path();
        let status = match git::status(path) {
            Ok(Ok(status)) => status,
            Ok(Err(reason)) | Err(crate::error::Error { message: reason, .. }) => return Err(reason),
        };
        let drafts = checkout_items(ctx, setup, i, path, &status);
        // Only a worktree with items can fold, so only those pay for the extra reads.
        let old = (checkout.worktree && path != setup.repos[i].path && !drafts.is_empty())
            .then(|| old_worktree(ctx, setup, i, path, &status, &drafts))
            .flatten();
        Ok((drafts, old))
    });
    let mut drafts = Vec::new();
    let mut state = State::Ok;
    let mut old: BTreeMap<usize, Vec<Old>> = BTreeMap::new();
    for (result, (i, checkout)) in read.into_iter().zip(&checkouts) {
        match result {
            Ok((found, worktree)) => {
                drafts.extend(found);
                if let Some(worktree) = worktree {
                    old.entry(*i).or_default().push(worktree);
                }
            }
            Err(reason) => {
                if state == State::Ok {
                    state = State::Failed(format!("{}: {reason}", ctx.tilde(&checkout.path)));
                }
            }
        }
    }
    let mut folds = Vec::new();
    for (i, worktrees) in old {
        let cleanup = cleanup(ctx, setup, i, &worktrees);
        let cleanup_id = format!("{}:{}:{}", cleanup.kind, ctx.host, cleanup.id);
        for worktree in &worktrees {
            for member in &worktree.items {
                folds.push((member.clone(), cleanup_id.clone()));
            }
        }
        drafts.push(cleanup);
    }
    (drafts, state, folds)
}

/// An old worktree: one whose branch is merged into its repository's default branch (and behind it). Unmerged work
/// is never old, however far behind: a workstream can stay open for a long time (Daniel, 2026-12-02).
struct Old {
    path: std::path::PathBuf,
    branch: Option<String>,
    tip: Option<String>,
    merged: bool,
    behind: u64,
    dirty: bool,
    /// The ids of its items.
    items: Vec<String>,
}

/// The default branch's remote-tracking ref: the primary remote's `HEAD`, else its `main` or `master`.
fn default_branch(setup: &Setup, i: usize, path: &Path) -> Option<String> {
    let remote = setup.repos[i].primary_remote()?.name.clone();
    if let Some(branch) = git::remote_head(path, &remote).ok().flatten() {
        return Some(format!("{remote}/{branch}"));
    }
    ["main", "master"]
        .into_iter()
        .map(|b| format!("{remote}/{b}"))
        .find(|r| {
            git::rev_parse(path, &format!("refs/remotes/{r}"))
                .ok()
                .flatten()
                .is_some()
        })
}

fn old_worktree(
    ctx: &Context,
    setup: &Setup,
    i: usize,
    path: &Path,
    status: &Status,
    drafts: &[Draft],
) -> Option<Old> {
    let default = default_branch(setup, i, path)?;
    let behind = git::count(path, &format!("HEAD..{default}")).ok().flatten()?;
    let merged = behind > 0 && git::is_ancestor(path, "HEAD", &default).ok()?;
    if !merged {
        return None;
    }
    Some(Old {
        path: path.to_path_buf(),
        branch: status.branch.clone(),
        tip: status.oid.clone(),
        merged,
        behind,
        dirty: status.tree.dirty,
        items: drafts
            .iter()
            .map(|d| format!("{}:{}:{}", d.kind, ctx.host, d.id))
            .collect(),
    })
}

/// `git.worktrees`: one cleanup item for a repository's old worktrees. Its steps are `git worktree remove PATH`
/// per worktree, as text: removing a checkout is the person's call, so grove never runs them (class `manual`).
fn cleanup(ctx: &Context, setup: &Setup, i: usize, worktrees: &[Old]) -> Draft {
    let repo = &setup.repos[i];
    let main = repo.path.display().to_string();
    let now = ctx.now;
    let next = worktrees
        .iter()
        .map(|w| {
            let mut text = format!("git -C {main} worktree remove {}", w.path.display());
            if w.dirty {
                text.push_str(" (dirty: look first; git refuses to remove it)");
            }
            Step::manual(text)
        })
        .collect();
    let listed: Vec<serde_json::Value> = worktrees
        .iter()
        .map(|w| {
            json!({
                "path": w.path,
                "branch": w.branch,
                "tip": w.tip,
                "merged": w.merged,
                "behind": w.behind,
                "dirty": w.dirty,
            })
        })
        .collect();
    let default = default_branch(setup, i, &repo.path);
    let mut facts = BTreeMap::new();
    facts.insert("worktrees".into(), Draft::fact(&listed, "git", now));
    facts.insert("default_branch".into(), Draft::fact(&default, "git", now));
    let rev: Vec<serde_json::Value> = worktrees
        .iter()
        .map(|w| json!([w.path, w.tip, w.dirty]))
        .collect();
    Draft {
        host: None,
        kind: "git.worktrees",
        group: "repos",
        id: main,
        title: format!(
            "{}: {}",
            repo.name,
            crate::output::plural(worktrees.len(), "old worktree")
        ),
        repo: Some(repo_identity(ctx, repo)),
        at: None,
        facts,
        rev: json!(rev),
        next,
        verb: None,
        also: Vec::new(),
        blocked: None,
        signs: None,
        signer: None,
        ends_when: "no old worktree of the repository has an item (each removed, or at work again)",
    }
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
        verb: None,
        also: upstream
            .map(|_| {
                let range = if kind == "git.unpushed" {
                    format!("{branch}@{{u}}..{branch}")
                } else {
                    format!("{branch}..{branch}@{{u}}")
                };
                vec![Alt::new(
                    "log",
                    "See commits",
                    vec![Step::run(
                        ["git", "-C", dir, "log", "--oneline", &range],
                        path,
                        Class::Read,
                    )],
                )]
            })
            .unwrap_or_default(),
        blocked: c.blocked.clone(),
        signs: None,
        signer: None,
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
        verb: None,
        also: vec![Alt::new(
            "status",
            "Git status",
            vec![Step::run(["git", "-C", &c.dir, "status"], c.path, Class::Read)],
        )],
        blocked: None,
        signs: None,
        signer: None,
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
