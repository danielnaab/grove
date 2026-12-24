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
//! or 8 MiB): the same rule as `grove status` and `grove facts`; when a clone of a repository another checkout
//! shares has a `HEAD` that cannot be read; and when choosing between clones came down to a time one of them cannot
//! tell (shallow, or a history that cannot be read without fetching). A document of a contract grove does not know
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
    let (deciding, unreadable) = deciding(ctx, &setup.repos);
    let mut drafts = Vec::new();
    let mut failed = unreadable;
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
            // (reason, path) of each document not read, said once per reason below.
            let mut unread: Vec<(String, String)> = Vec::new();
            for doc in &facts.documents {
                if let Err(why) = &doc.value {
                    unread.push((shown(why), shown(&doc.path)));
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
                        // The tasks still show, without steps; the source says why (the document was read, so it is
                        // not among those not read).
                        failed.push(format!(
                            "{}: {}: tasks without steps: {}",
                            repo.name,
                            shown(&doc.path),
                            shown(&why)
                        ));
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
            failed.extend(unread_reasons(&repo.name, &unread));
        }
    }
    let state = if failed.is_empty() {
        State::Ok
    } else {
        State::Failed(failed.join("; "))
    };
    (drafts, state)
}

/// A repository's documents not read, for the source's reason: `NAME: PATH: REASON` for one, `NAME: N documents not
/// read (KIND)` for several of one kind; in the order each kind first came. The kind is the reason without
/// `serde_json`'s trailing ` at line L column C`, so documents not JSON for one error at different places are one
/// entry.
fn unread_reasons(name: &str, unread: &[(String, String)]) -> Vec<String> {
    let mut kinds: Vec<(&str, Vec<(&str, &str)>)> = Vec::new();
    for (reason, path) in unread {
        let kind = kind(reason);
        match kinds.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, docs)) => docs.push((reason, path)),
            None => kinds.push((kind, vec![(reason, path)])),
        }
    }
    kinds
        .into_iter()
        .map(|(kind, docs)| match docs.as_slice() {
            [(reason, path)] => format!("{name}: {path}: {reason}"),
            _ => format!("{name}: {} documents not read ({kind})", docs.len()),
        })
        .collect()
}

/// `reason` without a trailing ` at line L column C` (`serde_json`'s position of an error), when it has one.
fn kind(reason: &str) -> &str {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    reason
        .rsplit_once(" at line ")
        .filter(|(_, at)| {
            at.split_once(" column ")
                .is_some_and(|(line, column)| digits(line) && digits(column))
        })
        .map_or(reason, |(kind, _)| kind)
}

/// The checkouts whose tasks count, and the source's reasons for how they were chosen: a shared checkout whose `HEAD`
/// could not be read (`NAME: HEAD unreadable`), and a choice whose facts-change time could not be read
/// (`NAME: shallow, cannot tell whether it is newer than OTHER`, `NAME: history unreadable, …`).
///
/// Per repository identity (two clones of one forge repository share one), one clone decides for all its tasks
/// ([`pick`]): of the clones no other is ahead of, the one whose facts documents changed last. So a stale clone
/// (behind, or never fetched) cannot bring back a task the other re-dated, even with newer commits of other files.
/// A clone whose `HEAD` cannot be read is left out, and named, so the source is partial rather than quietly decided
/// by the other.
fn deciding<'a>(ctx: &Context, repos: &'a [Repo]) -> (Vec<&'a Repo>, Vec<String>) {
    let identities: Vec<String> = repos.iter().map(|r| repo_identity(ctx, r)).collect();
    let shared = |id: &String| identities.iter().filter(|i| *i == id).count() > 1;
    // Only where two checkouts share an identity: a few git reads each, none for the rest.
    let heads = crate::parallel::map(&identities.iter().zip(repos).collect::<Vec<_>>(), |(id, r)| {
        if shared(id) { head(r) } else { Ok(Head::default()) }
    });
    // Per identity, in the order each first came, its readable clones in path order.
    let mut groups: Vec<(String, Vec<(&Repo, Head)>)> = Vec::new();
    let mut reasons = Vec::new();
    for ((repo, head), identity) in repos.iter().zip(heads).zip(identities.iter().cloned()) {
        let head = match head {
            Ok(head) => head,
            Err(why) => {
                reasons.push(format!("{}: {why}", repo.name));
                continue;
            }
        };
        match groups.iter_mut().find(|(id, _)| *id == identity) {
            Some((_, clones)) => clones.push((repo, head)),
            None => groups.push((identity, vec![(repo, head)])),
        }
    }
    let chosen = groups
        .iter()
        .map(|(_, clones)| pick(clones, &mut reasons))
        .collect();
    (chosen, reasons)
}

/// The clone that decides among `clones` (one identity's, in path order; not empty), whatever that order:
///
/// 1. A clone with a commit beats one whose `HEAD` is unborn.
/// 2. A clone behind another (its `HEAD` an ancestor of the other's, or the same commit later in path order) does not
///    decide. Ancestry is read in any of the clones that has both commits (`git merge-base --is-ancestor`, never a
///    fetch), so it is known only where one has the other's `HEAD` (fetched, merged, or the same history).
/// 3. Of the rest (diverged, or not known to be one behind the other), the one whose facts documents changed last:
///    the committer time of the last commit reachable from its `HEAD` that touched a `*.facts.json` path, or of a
///    clone it is ahead of when that is later (it holds that change). With the same time, the first in path order. A
///    clone no such commit touched is older than any that has one. A time that cannot be read (the last such commit
///    is the shallow boundary, which seems to add every file; or `git log` fails, as in a treeless clone that never
///    fetches the trees it lacks) counts as none, and `reasons` says which comparison could not be made.
fn pick<'a>(clones: &[(&'a Repo, Head)], reasons: &mut Vec<String>) -> &'a Repo {
    let born: Vec<usize> = (0..clones.len())
        .filter(|&i| clones[i].1.commit.is_some())
        .collect();
    if clones.len() == 1 || born.is_empty() {
        return clones[0].0;
    }
    let commit = |i: usize| clones[i].1.commit.as_deref().unwrap_or_default();
    // Whether clone `i` is behind clone `j`.
    let behind = |i: usize, j: usize| {
        if commit(i) == commit(j) {
            return j < i;
        }
        clones
            .iter()
            .any(|(repo, _)| ancestor_in(&repo.path, commit(i), commit(j)))
    };
    let behind: Vec<Vec<bool>> = (0..clones.len())
        .map(|i| {
            (0..clones.len())
                .map(|j| i != j && born.contains(&i) && born.contains(&j) && behind(i, j))
                .collect()
        })
        .collect();
    let ahead: Vec<usize> = born
        .iter()
        .copied()
        .filter(|&i| !born.iter().any(|&j| behind[i][j]))
        .collect();
    match ahead.as_slice() {
        [] => return clones[born[0]].0,
        [one] => return clones[*one].0,
        _ => {}
    }
    let time = |i: usize| match clones[i].1.changed {
        Changed::At(time) => time,
        Changed::Unknown(_) => None,
    };
    // A clone holds the changes of every clone it is ahead of.
    let held = |i: usize| {
        born.iter()
            .filter(|&&r| behind[r][i])
            .map(|&r| time(r))
            .fold(time(i), Option::max)
    };
    for &i in &ahead {
        if let (Changed::Unknown(why), None) = (&clones[i].1.changed, held(i)) {
            let others: Vec<&str> = ahead
                .iter()
                .filter(|&&j| j != i)
                .map(|&j| clones[j].0.name.as_str())
                .collect();
            reasons.push(format!(
                "{}: {why}, cannot tell whether it is newer than {}",
                clones[i].0.name,
                others.join(", ")
            ));
        }
    }
    let mut winner = ahead[0];
    for &i in &ahead[1..] {
        if held(i) > held(winner) {
            winner = i;
        }
    }
    clones[winner].0
}

/// What decides between clones, of one checkout: its `HEAD` commit (`None`: unborn) and when its facts documents last
/// changed.
#[derive(Default)]
struct Head {
    commit: Option<String>,
    changed: Changed,
}

/// When a checkout's facts documents last changed, as of its `HEAD`.
enum Changed {
    /// The committer time of the last commit that touched one; `None` when none did (or `HEAD` is unborn).
    At(Option<std::time::SystemTime>),
    /// Not known: why (`shallow`, `history unreadable`).
    Unknown(&'static str),
}

impl Default for Changed {
    fn default() -> Self {
        Changed::At(None)
    }
}

/// Whether commit `a` is an ancestor of `b`, as the repository at `dir` knows: false when it lacks either. Never
/// fetches (`git::has_commit`, `git::is_ancestor`, run with `GIT_NO_LAZY_FETCH=1`; git before 2.44 ignores it, so
/// looking up the other clone's commit in a partial clone could fetch there, as any read could: `git.rs`).
fn ancestor_in(dir: &Path, a: &str, b: &str) -> bool {
    let has = |rev: &str| crate::git::has_commit(dir, rev).unwrap_or(false);
    has(a) && has(b) && crate::git::is_ancestor(dir, a, b).unwrap_or(false)
}

/// `repo`'s [`Head`]. `Err`: its `HEAD` could not be read (`HEAD unreadable`; an unborn `HEAD` is not an error).
fn head(repo: &Repo) -> Result<Head, &'static str> {
    const UNREADABLE: &str = "HEAD unreadable";
    let commit = match crate::git::rev_parse(&repo.path, "HEAD^{commit}") {
        Ok(Some(commit)) => commit,
        Ok(None) => {
            return match crate::git::head_unborn(&repo.path) {
                Ok(true) => Ok(Head::default()),
                _ => Err(UNREADABLE),
            };
        }
        Err(_) => return Err(UNREADABLE),
    };
    // `?*`: a file named only `.facts.json` is no document (`facts::is_facts_file`).
    let changed = match crate::git::last_change(&repo.path, ":(glob)**/?*.facts.json") {
        // A shallow clone's boundary commit seems to add every file: it says nothing of when the facts changed.
        Ok(Ok(Some(last))) => match crate::git::shallow_boundaries(&repo.path) {
            Ok(boundaries) if boundaries.contains(&last.sha) => Changed::Unknown("shallow"),
            Ok(_) => Changed::At(Some(last.time)),
            Err(_) => Changed::Unknown("history unreadable"),
        },
        Ok(Ok(None)) => Changed::At(None),
        // `HEAD` reads, but its history does not: a treeless clone lacks the older trees, and reads never fetch.
        Ok(Err(_)) | Err(_) => Changed::Unknown("history unreadable"),
    };
    Ok(Head {
        commit: Some(commit),
        changed,
    })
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
