//! Items from facts notes refs (`docs/concepts/commit-facts.md` §5): `facts.unpushed`, one per checkout (each clone's
//! main checkout: notes refs are a clone's, shared by its worktrees) and local `refs/notes/facts/X` whose commits its
//! remote-tracking `refs/notes/remotes/REMOTE/facts/X` (what `grove sync` last fetched, or the last push) does not
//! hold, a missing remote ref included.
//!
//! REMOTE is the one the default branch's (`main`'s) upstream names (`origin` for `origin/main`), whatever branch the
//! checkout has checked out; without an upstream on `main` nothing is offered (the lead's answers, 2026-12-24). Every local ref under `refs/notes/facts/` counts,
//! whatever its name: one that is not `NAME-MAJOR` is not read into facts (§2), but it is the person's notes all the
//! same. The step is a push that carries the notes refspec (`git -c remote.R.fetch=+refs/notes/facts/*:
//! refs/notes/remotes/R/facts/* -C PATH push R REF:REF`), so git moves the remote-tracking ref on the push and the
//! item ends at once; with a `cat_sort_uniq` merge of the remote ref first (class local) when the remote ref has
//! commits the local lacks, so the push is a fast-forward. grove itself never merges or pushes notes: only `grove do`
//! runs these steps, on a person's `y`. A production repository's item is shown, never run.
//!
//! The id, `facts-push:REPO_ID:CHECKOUT:REMOTE:REF`, holds the checkout, so two clones of one repository each offer
//! their own notes. Reads: `git for-each-ref` once per checkout, and when it has local facts notes another for `main`'s
//! upstream, then one `git merge-base --is-ancestor` per local ref whose remote ref differs (two when the local is not
//! held), and `git log -1` for each item's time. A checkout whose refs cannot be read makes the facts source `failed`
//! (exit 3).

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};

use super::{Draft, repo_identity, time};
use crate::commands::Setup;
use crate::context::Context;
use crate::discover::Repo;
use crate::fact::Fact;
use crate::git;
use crate::sources::State;
use crate::sources::facts::notes::{self, REMOTES};
use crate::sources::facts::shown;
use crate::step::{Class, Step};

pub const KIND: &str = "facts.unpushed";

pub fn items(ctx: &Context, setup: &Setup) -> (Vec<Draft>, State) {
    let mut failed = Vec::new();
    let repos: Vec<&Repo> = setup.repos.iter().collect();
    let read = crate::parallel::map(&repos, |repo| repo_items(ctx, setup, repo));
    let mut drafts = Vec::new();
    for (result, repo) in read.into_iter().zip(&repos) {
        match result {
            Ok((found, past)) => {
                drafts.extend(found);
                failed.extend(past.map(|why| format!("{}: {why}", repo.name)));
            }
            Err(why) => failed.push(format!("{}: {why}", repo.name)),
        }
    }
    let state = if failed.is_empty() {
        State::Ok
    } else {
        State::Failed(failed.join("; "))
    };
    (drafts, state)
}

/// One local notes ref and one remote: what the remote-tracking ref holds of it.
struct Unpushed<'a> {
    notes_ref: &'a str,
    commit: &'a str,
    remote: &'a str,
    remote_ref: String,
    /// The remote-tracking ref's commit, when there is one.
    remote_commit: Option<&'a str>,
    /// Whether the remote ref has commits the local lacks: merge it first.
    merge: bool,
}

/// The repository's items, and why some refs were not looked at (past [`notes::MAX_REFS`] local refs).
fn repo_items(ctx: &Context, setup: &Setup, repo: &Repo) -> Result<(Vec<Draft>, Option<String>), String> {
    let path = repo.path.as_path();
    let refs = notes::refs(path)?;
    let by_name: BTreeMap<&str, &str> = refs
        .iter()
        .map(|r| (r.name.as_str(), r.commit.as_str()))
        .collect();
    let i = setup
        .repos
        .iter()
        .position(|r| r.path == repo.path)
        .expect("a repository is one of the setup's");
    let blocked = setup
        .groups
        .is_production(i)
        .then(|| format!("{} is production on {}: observed only", repo.name, ctx.host));
    let mut drafts = Vec::new();
    let mut locals: Vec<&notes::Ref> = refs.iter().filter(|r| r.name.starts_with(notes::LOCAL)).collect();
    // No local facts notes (most repositories): nothing more is read.
    if locals.is_empty() {
        return Ok((drafts, None));
    }
    let Some(remote) = upstream_remote(repo)? else {
        return Ok((drafts, None));
    };
    // In the reader's order (`check-1` first), so the cap keeps the ref grove reads.
    locals.sort_by_key(|r| (notes::rank(&r.suffix), r.suffix.as_str()));
    // At most as many local refs as the reader reads; the rest are said once.
    let past = (locals.len() > notes::MAX_REFS).then(|| {
        format!(
            "not read: {} local notes refs past the first {}",
            locals.len() - notes::MAX_REFS,
            notes::MAX_REFS
        )
    });
    for local in locals.into_iter().take(notes::MAX_REFS) {
        let remote_ref = format!("{REMOTES}{}/facts/{}", remote.name, local.suffix);
        let remote_commit = by_name.get(remote_ref.as_str()).copied();
        let merge = match remote_commit {
            None => false,
            Some(theirs) => {
                if theirs == local.commit || ancestor(path, &local.commit, theirs)? {
                    // Held: nothing to push.
                    continue;
                }
                !ancestor(path, theirs, &local.commit)?
            }
        };
        let unpushed = Unpushed {
            notes_ref: &local.name,
            commit: &local.commit,
            remote: &remote.name,
            remote_ref,
            remote_commit,
            merge,
        };
        let at = git::commit(path, &local.commit)
            .ok()
            .flatten()
            .map(|c| time(c.time));
        drafts.push(draft(ctx, repo, &unpushed, at, blocked.clone()));
    }
    Ok((drafts, past))
}

/// The default branch, whose upstream's remote the notes go to: `main` (the lead's answer, 2026-12-24), whatever the
/// main checkout has checked out.
const DEFAULT_BRANCH: &str = "main";

/// The remote `main`'s upstream names (`git for-each-ref --format=%(upstream:remotename) refs/heads/main`), when it is
/// one of the repository's remotes; `None` when `main` has no upstream, or the remote is one no step names (a name git
/// would read as an option, or `local`, whose notes the reader does not read).
fn upstream_remote(repo: &Repo) -> Result<Option<&git::Remote>, String> {
    let Some(name) = git::upstream_remote(&repo.path, DEFAULT_BRANCH).map_err(|e| e.message)? else {
        return Ok(None);
    };
    let remote = repo.remotes.iter().find(|r| r.name == name);
    Ok(remote.filter(|r| !r.name.starts_with('-') && r.name != "local"))
}

fn ancestor(path: &Path, a: &str, b: &str) -> Result<bool, String> {
    git::is_ancestor(path, a, b).map_err(|e| e.message)
}

fn draft(ctx: &Context, repo: &Repo, u: &Unpushed, at: Option<String>, blocked: Option<String>) -> Draft {
    let now = ctx.now;
    let dir = repo.path.display().to_string();
    let mut facts = BTreeMap::new();
    let mut fact = |name: &str, value: Value| {
        facts.insert(name.to_string(), Draft::fact(value, "git", now));
    };
    fact("notes_ref", json!(shown(u.notes_ref)));
    fact("remote", json!(shown(u.remote)));
    fact("commit", json!(u.commit));
    fact("remote_ref", json!(shown(&u.remote_ref)));
    fact("remote_commit", json!(u.remote_commit));
    fact("merge", json!(u.merge));

    let refspec = format!("{}:{}", u.notes_ref, u.notes_ref);
    let mut next = Vec::new();
    if u.merge {
        next.push(Step::run(
            [
                "git",
                "-C",
                &dir,
                "notes",
                "--ref",
                u.notes_ref,
                "merge",
                "-s",
                "cat_sort_uniq",
                &u.remote_ref,
            ],
            &repo.path,
            Class::Local,
        ));
    }
    // The notes refspec rides along, so git moves the remote-tracking ref on the push (§5; never in the config).
    let tracking = format!(
        "remote.{0}.fetch=+refs/notes/facts/*:refs/notes/remotes/{0}/facts/*",
        u.remote
    );
    next.push(Step::run(
        ["git", "-c", &tracking, "-C", &dir, "push", u.remote, &refspec],
        &repo.path,
        Class::Push,
    ));
    let first = if u.merge { " (merge first)" } else { "" };
    Draft {
        host: None,
        kind: KIND,
        group: "repos",
        id: format!(
            "{}:{}:{}:{}",
            repo_identity(ctx, repo),
            repo.path.display(),
            shown(u.remote),
            shown(u.notes_ref)
        ),
        title: format!(
            "{}: push {} to {}{first}",
            repo.name,
            shown(u.notes_ref),
            shown(u.remote)
        ),
        repo: Some(repo_identity(ctx, repo)),
        at,
        // The local ref's commit (§5): a new line here is a new item.
        rev: json!({ "commit": u.commit }),
        facts,
        next,
        verb: None,
        also: Vec::new(),
        blocked,
        signs: None,
        signer: None,
        ends_when: "the remote ref holds the local ref's commits",
    }
}

/// A `facts.unpushed`'s sentence: what is not on the remote, and why the merge comes first when it does.
pub fn sentence(title: &str, facts: &BTreeMap<String, Fact<Value>>) -> String {
    let text = |name: &str| facts.get(name).and_then(|f| f.get()).and_then(Value::as_str);
    let (Some(notes_ref), Some(remote)) = (text("notes_ref"), text("remote")) else {
        return format!("{title}.");
    };
    let merge = facts
        .get("merge")
        .and_then(|f| f.get())
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if merge {
        format!(
            "{notes_ref} here and on {remote} each have notes the other lacks. Merge {remote}'s in (each line kept \
             once), then push, so other hosts see these results."
        )
    } else {
        format!(
            "{notes_ref} has notes {remote} does not have yet. Push them, so other hosts see these results."
        )
    }
}
