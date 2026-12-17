//! Items from git, read now: `git.unpushed`, `git.behind` (as of the last fetch) and `git.dirty`, per checkout;
//! and `git.worktrees`, one per repository whose old worktrees fold into it (`docs/concepts/inbox.md` §12).
//!
//! One `git status` per checkout, plus `git log -1` of HEAD and the upstream for a checkout that has an item, and
//! for each worktree the landed test of [`landed`] (two to four reads, three more when merged; see there).
//! A checkout git cannot read gives no items and makes the git source `failed` (exit 3).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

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
        // Every worktree pays for the merged test, not only those with items: a clean landed worktree has none, and
        // is old all the same. The main checkout is never old. A worktree under a temporary directory is a job's
        // own, which removes it: it is hidden as scratch, not folded (tiers note §6.2).
        let landed = (checkout.worktree && path != setup.repos[i].path && !super::under_temporary(ctx, path))
            .then(|| landed(setup, i, path, &status))
            .flatten();
        let drafts = checkout_items(ctx, setup, i, path, &status, landed.is_some());
        let old = landed.map(|behind| old_worktree(ctx, path, &status, &drafts, behind));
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
    /// The paths `git status` reports, to tell the worktree's own changes from its submodules'.
    changed: Vec<String>,
    submodules: Submodules,
    /// Whether `git worktree remove --force` is offered: it has submodules, each clean and published, and is clean.
    force: bool,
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

/// How far behind the default branch a worktree's `HEAD` is, when its work landed: `HEAD` is an ancestor of the
/// default branch and behind it, and is not on its first-parent history. A worktree with no commits of its own
/// sits on that history (made from the default branch, before it moved on or level with it: an agent may still
/// be reading there), and so does a branch merged by fast-forward, which grove cannot tell from it: neither has
/// landed. A branch merged by a merge commit is its second parent, so not on it. A squash or rebase merge leaves
/// `HEAD` no ancestor at all: not landed either.
///
/// Reads, each about a millisecond (the `git status` every checkout pays is about 6): the default branch
/// (`symbolic-ref`, and up to two `rev-parse` when the remote has no `HEAD`), `merge-base --is-ancestor`; for an
/// ancestor, the first-parent walk and the count; for a landed one, the submodule check of [`submodules`].
fn landed(setup: &Setup, i: usize, path: &Path, status: &Status) -> Option<u64> {
    let oid = status.oid.as_deref()?;
    let default = default_branch(setup, i, path)?;
    if !git::is_ancestor(path, oid, &default).ok()? {
        return None;
    }
    if git::on_first_parent(path, oid, &default).ok().flatten()? {
        return None;
    }
    let behind = git::count(path, &format!("{oid}..{default}")).ok().flatten()?;
    (behind > 0).then_some(behind)
}

fn old_worktree(ctx: &Context, path: &Path, status: &Status, drafts: &[Draft], behind: u64) -> Old {
    let submodules = submodules(path);
    let dirty = status.tree.dirty;
    Old {
        force: submodules.git_dirs > 0
            && submodules.unclean.is_empty()
            && submodules.unpublished.is_empty()
            && !dirty,
        submodules,
        path: path.to_path_buf(),
        branch: status.branch.clone(),
        tip: status.oid.clone(),
        changed: status.changed.clone(),
        merged: true,
        behind,
        dirty,
        items: drafts
            .iter()
            .map(|d| format!("{}:{}:{}", d.kind, ctx.host, d.id))
            .collect(),
    }
}

/// An old worktree's submodules, checked as the lead did by hand before `git worktree remove --force`, which
/// git needs for a worktree with submodules (tiers note §6.1). Reads only.
///
/// `--force` deletes the worktree's admin dir (`.git/worktrees/NAME`), and with it every submodule git dir under its
/// `modules/`: every branch, tag, stash, note and reflog in them, whether or not the index still names the
/// submodule. So every git dir there is checked, found by walking the directories, not from the index; and each
/// checked-out submodule must be clean.
#[derive(Default, serde::Serialize)]
struct Submodules {
    /// Every gitlink, recursively into each initialized submodule's own.
    count: usize,
    /// The submodule git dirs `--force` would delete: under the worktree's admin dir, or a checked-out submodule's.
    git_dirs: usize,
    /// Submodules with staged, modified or untracked files, or that git could not read (by path).
    unclean: Vec<String>,
    /// Submodule git dirs that would lose a commit, or that git could not read (by their name under `modules/`).
    unpublished: Vec<String>,
    /// The worktree's own gitlinks, to tell its own changes from its submodules'.
    #[serde(skip)]
    top: Vec<String>,
    /// Why not `--force`, naming the first submodule that fails.
    #[serde(skip)]
    why_not: Option<String>,
}

impl Submodules {
    fn fail(&mut self, why: String) {
        self.why_not.get_or_insert(why);
    }

    fn unreadable(&mut self, name: &str) {
        self.unclean.push(name.to_string());
        self.fail(format!("submodule {name} cannot be read: look first"));
    }
}

fn submodules(worktree: &Path) -> Submodules {
    let mut found = Submodules::default();
    let Ok(Some(admin)) = git::absolute_git_dir(worktree) else {
        found.unreadable(".");
        return found;
    };
    // The checked-out submodules: clean, and their git dirs (one inside the checkout is deleted too).
    let mut git_dirs: Vec<(String, PathBuf)> = Vec::new();
    let mut dirs = vec![(worktree.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = dirs.pop() {
        let Ok(Some(links)) = git::gitlinks(&dir) else {
            found.unreadable(if prefix.is_empty() {
                "."
            } else {
                prefix.trim_end_matches('/')
            });
            continue;
        };
        if prefix.is_empty() {
            found.top.clone_from(&links);
        }
        let mut inner = Vec::new();
        for link in links {
            let name = format!("{prefix}{link}");
            found.count += 1;
            let sub = dir.join(&link);
            if !sub.join(".git").exists() {
                // Not checked out: its directory must be empty (a git dir it left is found below).
                if !std::fs::read_dir(&sub).map_or(true, |mut d| d.next().is_none()) {
                    found.unclean.push(name.clone());
                    found.fail(format!("submodule {name} has local changes: look first"));
                }
                continue;
            }
            let Ok(Some(sub_git)) = git::absolute_git_dir(&sub) else {
                found.unreadable(&name);
                continue;
            };
            if git::clean(&sub).ok().flatten() != Some(true) {
                found.unclean.push(name.clone());
                found.fail(format!("submodule {name} has local changes: look first"));
            }
            if !sub_git.starts_with(&admin) {
                git_dirs.push((name.clone(), sub_git));
            }
            inner.push((sub, format!("{name}/")));
        }
        // Depth first, in the index's order.
        dirs.extend(inner.into_iter().rev());
    }
    // Every git dir under the admin dir's modules/, at any depth, and any `submodule.<name>.gitdir`.
    let mut walk = Walk {
        admin: &admin,
        git_dirs: Vec::new(),
        unknown: Vec::new(),
    };
    walk.modules(&admin.join("modules"), "");
    match git::submodule_git_dirs(worktree) {
        Ok(set) => {
            // Untested: git writes this key only with extensions.submodulePathConfig; read relative to the admin dir.
            for dir in set {
                let path = admin.join(&dir);
                if walk.git_dirs.iter().any(|(_, p)| *p == path) || !path.exists() {
                    continue;
                }
                if path.join("HEAD").is_file() {
                    walk.git_dirs.push((dir.clone(), path.clone()));
                    walk.modules(&path.join("modules"), &format!("{dir}/"));
                } else {
                    walk.unknown(&path);
                }
            }
        }
        Err(_) => found.unreadable("."),
    }
    git_dirs.extend(walk.git_dirs);
    found.git_dirs = git_dirs.len();
    for (name, dir) in &git_dirs {
        let why = match git::published(dir) {
            Ok(git::Published::Yes) => continue,
            Ok(git::Published::Worktrees) => format!("submodule {name} has worktrees of its own: look first"),
            Ok(git::Published::HeadUnreadable) => format!("submodule {name} HEAD cannot be read: look first"),
            Ok(git::Published::Head(sha)) => format!(
                "submodule {name} HEAD {} is on no remote: push it or look first",
                short(&sha)
            ),
            Ok(git::Published::Stash) => format!("submodule {name} has a stash: look first"),
            Ok(git::Published::Commit(sha)) => format!(
                "submodule {name} has commit {} on no remote (a branch, tag, other ref or reflog): push it or look \
                 first",
                short(&sha)
            ),
            Ok(git::Published::Unreadable) | Err(_) => format!("submodule {name} cannot be read: look first"),
        };
        found.unpublished.push(name.clone());
        found.fail(why);
    }
    for path in walk.unknown {
        found.fail(format!("{path} is not a git dir grove can read: look first"));
        found.unpublished.push(path);
    }
    found
}

/// What a walk of the `modules/` trees under a worktree's admin dir finds.
struct Walk<'a> {
    admin: &'a Path,
    /// Git dirs, each with its name: its path under `modules/`, one inside another's `modules/` as `OUTER/INNER`.
    git_dirs: Vec<(String, PathBuf)>,
    /// What is there but is no git dir grove can read (a partial clone, a stray file, an empty or unreadable
    /// directory), by its path from the admin dir: `--force` would delete it unchecked.
    unknown: Vec<String>,
}

impl Walk<'_> {
    fn unknown(&mut self, path: &Path) {
        let shown = path.strip_prefix(self.admin).unwrap_or(path);
        self.unknown.push(shown.display().to_string());
    }

    /// The git dirs under `modules` (an admin dir's or a git dir's `modules/`), at any depth: a directory with a
    /// `HEAD` is one, and its own `modules/` holds its submodules'; a directory without one is part of a name that
    /// holds slashes, so it must hold directories alone, and at least one. Anything else is unknown.
    fn modules(&mut self, modules: &Path, prefix: &str) {
        if !modules.exists() {
            return;
        }
        self.names(modules, prefix);
    }

    fn names(&mut self, dir: &Path, prefix: &str) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            self.unknown(dir);
            return;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            let name = format!(
                "{prefix}{}",
                path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()
            );
            if !path.is_dir() {
                self.unknown(&path);
            } else if path.join("HEAD").is_file() {
                self.git_dirs.push((name.clone(), path.clone()));
                self.modules(&path.join("modules"), &format!("{name}/"));
            } else if std::fs::read_dir(&path).is_ok_and(|d| {
                let mut any = false;
                for e in d {
                    match e {
                        Ok(e) if e.path().is_dir() => any = true,
                        _ => return false,
                    }
                }
                any
            }) {
                self.names(&path, &format!("{name}/"));
            } else {
                self.unknown(&path);
            }
        }
    }
}

fn short(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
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
            let path = w.path.display();
            let text = if w.force {
                format!(
                    "git -C {main} worktree remove --force {path} ({}: each clean, every commit on a remote)",
                    crate::output::plural(w.submodules.git_dirs, "submodule")
                )
            } else if let Some(why) = &w.submodules.why_not {
                // The worktree's own changes, apart from its submodules', are named too.
                let own = w.changed.iter().any(|p| !w.submodules.top.contains(p));
                let too = if w.dirty && own {
                    "; the worktree is dirty too"
                } else {
                    ""
                };
                format!("git -C {main} worktree remove {path} ({why}{too})")
            } else if w.dirty {
                format!("git -C {main} worktree remove {path} (dirty: look first; git refuses to remove it)")
            } else {
                format!("git -C {main} worktree remove {path}")
            };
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
                "submodules": w.submodules,
                "force": w.force,
            })
        })
        .collect();
    let default = default_branch(setup, i, &repo.path);
    let mut facts = BTreeMap::new();
    facts.insert("worktrees".into(), Draft::fact(&listed, "git", now));
    facts.insert("default_branch".into(), Draft::fact(&default, "git", now));
    let rev: Vec<serde_json::Value> = worktrees
        .iter()
        .map(|w| json!([w.path, w.tip, w.dirty, w.force]))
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
        ends_when: "the repository has no old worktree (each removed, or at work again)",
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
    /// Whether this is the repository's main checkout (not a worktree).
    main: bool,
    /// Whether this is a worktree whose work landed (old): its branch is not unpushed for want of an upstream.
    landed: bool,
    /// Why no step may run here: the repository is production on this host.
    blocked: Option<String>,
}

fn checkout_items(
    ctx: &Context,
    setup: &Setup,
    i: usize,
    path: &Path,
    status: &Status,
    landed: bool,
) -> Vec<Draft> {
    let repo = &setup.repos[i];
    let c = Checkout {
        ctx,
        setup,
        repo: i,
        path,
        dir: path.display().to_string(),
        label: checkout_label(ctx, setup, i, path),
        identity: repo_identity(ctx, repo),
        main: path == repo.path,
        landed,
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
    // A landed worktree's commits are on the default branch: nothing to push, so no upstream is not unpushed.
    let no_upstream = status.upstream.is_none() && !repo.remotes.is_empty() && !c.landed;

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
    facts.insert("checkout".into(), checkout_fact(c));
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
    facts.insert("checkout".into(), checkout_fact(c));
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

/// `checkout: { path, main }`: which checkout an item is of, so the scratch rule can be read from the item alone
/// (tiers note §6.2).
fn checkout_fact(c: &Checkout) -> crate::fact::Fact<serde_json::Value> {
    Draft::fact(json!({ "path": c.path, "main": c.main }), "git", c.ctx.now)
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
