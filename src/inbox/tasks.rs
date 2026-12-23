//! Items from repository facts' `tasks/1` (`docs/concepts/repository-facts.md` §5): `task.review` per active task
//! whose `surface_on` (the earlier of its `review_on` and `due`, worked out by notebook-kit) is on or before today,
//! the host's local date. grove compares that one date with today; it never reads a task's frontmatter.
//!
//! Each repository's documents are read at its main checkout's `HEAD` (never a worktree's, never the working tree),
//! production repositories too: reading a blob changes nothing. The item's one step prints the task as committed,
//! `git -C CHECKOUT show HEAD:PATH --` (read; §7, decisions 1 and 4). Nothing in a document becomes argv but PATH,
//! and only once `facts::Files::has` says it is a regular file in the commit's tree (§4); otherwise the item has no
//! step. Of two clones of one repository, only the deciding one is read (`deciding`).
//!
//! The source is `failed` (exit 3) when a repository's facts could not be read, or a `*.facts.json` document
//! is unknown (not JSON, no contract, not `tasks/1`'s shape, over 1 MiB, past the repository's 64 documents
//! or 8 MiB): the same rule as `grove status` and `grove facts`. A document of a contract grove does not know
//! gives no items and is no failure.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::json;

use super::{Draft, repo_identity};
use crate::commands::Setup;
use crate::context::Context;
use crate::date::Date;
use crate::discover::Repo;
use crate::sources::State;
use crate::sources::facts::{self, Document, TreeStore, shown, tasks::Task};
use crate::step::{Class, Step};

pub const KIND: &str = "task.review";

pub fn items(ctx: &Context, setup: &Setup) -> (Vec<Draft>, State) {
    let today = crate::date::today(ctx.now);
    let deciding = deciding(ctx, &setup.repos);
    let mut drafts = Vec::new();
    let mut failed = Vec::new();
    // Ids already made: one item per id, whichever document and task comes first, in path order.
    let mut seen = std::collections::HashSet::new();
    // 8 repositories at a time (`parallel::map`'s workers): their parsed `tasks/1` are dropped once their drafts are
    // made, so what is held does not grow with the number of repositories.
    for chunk in deciding.chunks(8) {
        let paths: Vec<&Path> = chunk.iter().map(|r| r.path.as_path()).collect();
        let read = facts::at_heads(
            &TreeStore,
            &paths,
            Some(facts::tasks::CONTRACT),
            facts::Keep::Parsed,
        );
        for (&repo, read) in chunk.iter().zip(read) {
            let facts = match read {
                Ok(f) => f,
                Err(why) => {
                    failed.push(format!("{}: {why}", repo.name));
                    continue;
                }
            };
            for doc in &facts.documents {
                if let Err(why) = &doc.value {
                    failed.push(format!("{}: {}: {}", repo.name, shown(&doc.path), shown(why)));
                    continue;
                }
                let Some(tasks) = doc.tasks() else { continue };
                let surfaced: Vec<&Task> = tasks.tasks.iter().filter(|t| t.surfaces(today)).collect();
                if surfaced.is_empty() {
                    continue;
                }
                // The tree is listed once per document, and only when a task surfaces.
                let files = match facts::Files::at(&repo.path, &doc.commit) {
                    Ok(files) => files,
                    Err(why) => {
                        // The tasks still show, without steps; the source says why.
                        failed.push(format!("{}: {}: {}", repo.name, shown(&doc.path), shown(&why)));
                        facts::Files::default()
                    }
                };
                for task in surfaced {
                    // One item per task path: the first document (in path order) and the first task win.
                    if seen.insert(id(ctx, repo, task)) {
                        drafts.push(draft(ctx, repo, doc, task, &files, today));
                    }
                }
            }
        }
    }
    let state = if failed.is_empty() {
        State::Ok
    } else {
        State::Failed(failed.join("; "))
    };
    (drafts, state)
}

/// The checkouts whose tasks count: per repository identity (two clones of one forge repository share one), the one
/// whose `HEAD` commit is newest decides for all its tasks, so a stale clone (behind, or never fetched) cannot bring
/// back a task the other re-dated; with the same commit time, the first in path order. A checkout whose `HEAD` time
/// cannot be read is older than any that can.
fn deciding<'a>(ctx: &Context, repos: &'a [Repo]) -> Vec<&'a Repo> {
    let identities: Vec<String> = repos.iter().map(|r| repo_identity(ctx, r)).collect();
    let shared = |id: &String| identities.iter().filter(|i| *i == id).count() > 1;
    // `HEAD`'s time only where two checkouts share an identity: one git read each, none for the rest.
    let times = crate::parallel::map(&identities.iter().zip(repos).collect::<Vec<_>>(), |(id, r)| {
        if shared(id) {
            crate::git::commit(&r.path, "HEAD").ok().flatten().map(|c| c.time)
        } else {
            None
        }
    });
    let mut chosen: Vec<(String, &Repo, Option<std::time::SystemTime>)> = Vec::new();
    for ((repo, time), identity) in repos.iter().zip(times).zip(identities.iter().cloned()) {
        match chosen.iter_mut().find(|(id, _, _)| *id == identity) {
            Some(slot) if time > slot.2 => *slot = (identity, repo, time),
            Some(_) => {}
            None => chosen.push((identity, repo, time)),
        }
    }
    chosen.into_iter().map(|(_, repo, _)| repo).collect()
}

/// `(review_on 2027-01-05)`, `(due 2027-01-02, overdue 3 d)`: the date `surface_on` is, `review_on` first.
fn when(task: &Task, surface_on: Date, today: Date) -> String {
    let which = if task.review_on == Some(surface_on) {
        "review_on"
    } else if task.due == Some(surface_on) {
        "due"
    } else {
        "surface_on"
    };
    let late = surface_on.days_until(today);
    if late > 0 {
        format!("{which} {surface_on}, overdue {late} d")
    } else {
        format!("{which} {surface_on}")
    }
}

/// The part of the item's id after `task:`: `REPO_ID:PATH`, the path escaped as any text from the document.
fn id(ctx: &Context, repo: &Repo, task: &Task) -> String {
    format!("{}:{}", repo_identity(ctx, repo), shown(&task.path))
}

fn draft(
    ctx: &Context,
    repo: &Repo,
    doc: &Document,
    task: &Task,
    files: &facts::Files,
    today: Date,
) -> Draft {
    let surface_on = task.surface_on.unwrap_or(today);
    let source = doc.source();
    let source = shown(&source);
    let now = ctx.now;
    let is_file = files.has(&task.path);
    let mut facts = BTreeMap::new();
    let mut fact = |name: &str, value: serde_json::Value| {
        facts.insert(name.to_string(), Draft::fact(value, &source, now));
    };
    fact("task", json!(shown(&task.id)));
    fact("title", json!(shown(&task.title)));
    fact("status", json!(task.status.as_deref().map(shown)));
    fact("updated", json!(task.updated));
    fact("review_on", json!(task.review_on));
    fact("due", json!(task.due));
    fact("surface_on", json!(task.surface_on));
    fact("tree_path", json!(shown(&task.path)));
    fact("path", json!(is_file.then(|| repo.path.join(&task.path))));
    fact("commit", json!(doc.commit));
    // Days since surface_on, as of today (0 when it is today): grove's, from the host's local date.
    facts.insert(
        "overdue_days".into(),
        Draft::fact(surface_on.days_until(today).max(0), "local date", now),
    );

    let next = if is_file {
        let checkout = repo.path.display().to_string();
        let object = format!("HEAD:{}", task.path);
        vec![Step::run(
            ["git", "-C", checkout.as_str(), "show", object.as_str(), "--"],
            &repo.path,
            Class::Read,
        )]
    } else {
        Vec::new()
    };
    Draft {
        host: None,
        kind: KIND,
        group: "tasks",
        // Escaped like every other text from the document: an id is shown (`grove show`, a short that two share).
        id: id(ctx, repo, task),
        title: format!(
            "{}: review {} ({})",
            repo.name,
            shown(task.slug()),
            when(task, surface_on, today)
        ),
        repo: Some(repo_identity(ctx, repo)),
        at: Some(surface_on.to_string()),
        // A task that was looked at and re-dated is new again.
        rev: json!({ "surface_on": task.surface_on, "status": task.status, "updated": task.updated }),
        facts,
        next,
        verb: None,
        also: Vec::new(),
        blocked: None,
        signs: None,
        signer: None,
        ends_when: "the task's surface_on moves past today, or the task is no longer active",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(review_on: Option<&str>, due: Option<&str>, surface_on: &str) -> Task {
        Task {
            id: "t".into(),
            path: "t.md".into(),
            title: String::new(),
            status: None,
            updated: None,
            due: due.and_then(Date::parse),
            review_on: review_on.and_then(Date::parse),
            active: true,
            surface_on: Date::parse(surface_on),
        }
    }

    #[test]
    fn says_which_date() {
        let today = Date::parse("2027-01-05").unwrap();
        let d = |s| Date::parse(s).unwrap();
        let both = task(Some("2027-01-05"), Some("2027-01-05"), "2027-01-05");
        assert_eq!(when(&both, d("2027-01-05"), today), "review_on 2027-01-05");
        let due = task(Some("2027-01-10"), Some("2027-01-02"), "2027-01-02");
        assert_eq!(when(&due, d("2027-01-02"), today), "due 2027-01-02, overdue 3 d");
        let odd = task(None, None, "2027-01-01");
        assert_eq!(
            when(&odd, d("2027-01-01"), today),
            "surface_on 2027-01-01, overdue 4 d"
        );
    }
}
