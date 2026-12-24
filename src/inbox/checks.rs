//! Items from commit facts (`docs/concepts/commit-facts.md` §5): `check.failed` and `check.unrun`, from `check/1`
//! notes on the main checkout's `HEAD^{tree}` and `exports/1` at its `HEAD`.
//!
//! Each repository is read once, at its deciding checkout (`tasks::deciding`: of two clones, one decides for the
//! repository's facts), through [`facts::RepoStore`]: the tree's documents and the notes on `HEAD^{tree}`, so only
//! lines about that tree are read at all, whichever commit wrote them (a merge whose tree is the gated commit's
//! carries its result).
//!
//! - `check.failed`: per export whose newest valid line (`check::newest`) says `fail`. On this host, a run id that
//!   fits `^[0-9a-f]{4}$` gives `pot runs RUN` in the checkout (read); another host's gives a manual step (it is
//!   shown, never run: the run's log is on that host); a run id that fails its pattern gives no step.
//! - `check.unrun`: per export of an `exports/1` document at `HEAD` that produces `check/1` and needs no param,
//!   with no valid line on the tree. `pot dispatch --recipe NAME --params {}` in the checkout (local), only when NAME
//!   fits `^[A-Za-z][A-Za-z0-9_-]*$`; otherwise no step. A production repository's item is blocked.
//!
//! Every step is a fixed template: nothing from a line or a document but a NAME or RUN that passed its pattern
//! reaches argv. Text from them is escaped (`facts::shown`) in titles, ids and facts.
//!
//! The source is `failed` (exit 3) when a repository's facts could not be read, an `exports/1` document is unknown,
//! or a notes document is (not `NAME-MAJOR`) or has problems (a ref not read, an invalid line, a note over 1 MiB);
//! the valid lines beside an invalid one still count. Tree documents of other contracts are `tasks.rs`'s to report
//! (the inbox merges the reasons, the same ones once). A notes contract grove does not know gives no items and is no
//! failure.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use serde_json::{Value, json};

use super::{Draft, repo_identity, tasks};
use crate::commands::Setup;
use crate::context::Context;
use crate::discover::Repo;
use crate::fact::Fact;
use crate::sources::State;
use crate::sources::facts::{self, Document, RepoFacts, check, exports, shown};
use crate::step::{Class, Step};

pub const FAILED: &str = "check.failed";
pub const UNRUN: &str = "check.unrun";

/// The inbox group of both kinds.
const GROUP: &str = "checks";

/// The source of the `here` fact: this host's name (`GROVE_HOST`, else the hostname).
const HOST_SOURCE: &str = "host name";

pub fn items(ctx: &Context, setup: &Setup) -> (Vec<Draft>, State) {
    let (deciding, unreadable) = tasks::deciding(ctx, &setup.repos);
    let mut drafts = Vec::new();
    let mut failed = unreadable;
    // 8 repositories at a time, as `tasks::items`: their parsed documents are dropped once their drafts are made.
    for chunk in deciding.chunks(8) {
        let paths: Vec<&Path> = chunk.iter().map(|r| r.path.as_path()).collect();
        let read = facts::at_heads(&facts::RepoStore, &paths, None, facts::Keep::Parsed);
        for (&repo, read) in chunk.iter().zip(read) {
            match read {
                Ok(read) => {
                    let production = setup
                        .repos
                        .iter()
                        .position(|r| std::ptr::eq(r, repo))
                        .is_some_and(|i| setup.groups.is_production(i));
                    let (made, reasons) = repo_items(ctx, repo, &read, production);
                    drafts.extend(made);
                    failed.extend(reasons);
                }
                Err(why) => failed.push(format!("{}: {why}", repo.name)),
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

/// One repository's items, and the source's reasons for what in its facts was not read.
fn repo_items(ctx: &Context, repo: &Repo, read: &RepoFacts, production: bool) -> (Vec<Draft>, Vec<String>) {
    let mut unread: Vec<(String, String)> = Vec::new();
    let mut problems = Vec::new();
    for doc in &read.documents {
        if doc.notes.is_some() {
            if let Err(why) = &doc.value {
                unread.push((shown(why), shown(&doc.path)));
            }
            problems.extend(
                doc.problems()
                    .iter()
                    .map(|p| format!("{}: {}", repo.name, shown(p))),
            );
        } else if doc.contract.as_deref() == Some(exports::CONTRACT) {
            if let Err(why) = &doc.value {
                unread.push((shown(why), shown(&doc.path)));
            }
        }
    }
    let mut reasons = tasks::unread_reasons(&repo.name, &unread);
    reasons.extend(problems);

    let identity = repo_identity(ctx, repo);
    let mut drafts = Vec::new();
    let mut seen = HashSet::new();
    // The notes documents of `check/1` (one, `refs/notes/facts/check-1`, for the major grove reads).
    let notes: Vec<&Document> = read
        .documents
        .iter()
        .filter(|d| d.notes.is_some() && d.value.is_ok() && d.contract.as_deref() == Some(check::CONTRACT))
        .collect();
    let lines: Vec<&check::Line> = notes.iter().flat_map(|d| d.checks()).collect();
    for doc in &notes {
        // Who held each line, by the line's address: one lookup per item, not a scan of the note.
        let holders: HashMap<*const check::Line, &[String]> = doc
            .notes
            .iter()
            .flat_map(|n| &n.lines)
            .filter_map(|l| Some((std::ptr::from_ref(l.check.as_ref()?), l.held_by.as_slice())))
            .collect();
        for line in check::newest(doc.checks()).into_values() {
            // An export whose name is not fit for a step is no item (as `check.unrun`'s, capped in length).
            if !line.passed()
                && check::export_name_ok(&line.export)
                && seen.insert(format!("check:{}", shown(&line.export)))
            {
                let held_by = holders
                    .get(&std::ptr::from_ref(line))
                    .copied()
                    .unwrap_or_default();
                drafts.push(failed(ctx, repo, &identity, doc, line, held_by));
            }
        }
    }
    let Some(commit) = read.commit.as_deref() else {
        return (drafts, reasons);
    };
    // HEAD's tree: from a notes document when there is one, else asked of git (only when an export would need it).
    let mut tree = notes
        .first()
        .and_then(|d| d.notes.as_ref())
        .map(|n| n.tree.clone());
    let ran: HashSet<&str> = lines.iter().map(|l| l.export.as_str()).collect();
    // A `check/1` note grove could not read (over 1 MiB, past the caps, `git notes` failed) may hold the line: "not
    // read" is not "no line", so no export of this repository is called unrun (the source says why).
    // Refs past the 64-ref cap (`refs/notes/facts/*`) may be `check-1`'s too.
    let past_cap = read.documents.iter().any(|d| d.path == facts::notes::PAST_CAP);
    if past_cap
        || notes
            .iter()
            .any(|d| d.notes.as_ref().is_some_and(|n| !n.unread.is_empty()))
    {
        return (drafts, reasons);
    }
    for doc in read.documents.iter().filter(|d| d.notes.is_none()) {
        let Some(exports) = doc.exports() else {
            continue;
        };
        for export in &exports.exports {
            if !export.produces_check() || !export.runs_without_params() || ran.contains(export.name.as_str())
            {
                continue;
            }
            if !seen.insert(format!("check-unrun:{}", shown(&export.name))) {
                continue;
            }
            if tree.is_none() {
                let Ok(Some(t)) = crate::git::rev_parse(&repo.path, &format!("{commit}^{{tree}}")) else {
                    reasons.push(format!("{}: git rev-parse HEAD^{{tree}} failed", repo.name));
                    return (drafts, reasons);
                };
                tree = Some(t);
            }
            let tree = tree.as_deref().unwrap_or_default();
            drafts.push(unrun(ctx, repo, &identity, doc, export, tree, production));
        }
    }
    (drafts, reasons)
}

/// A `check.failed`: `line` is the newest of its export on the tree, and says `fail`.
fn failed(
    ctx: &Context,
    repo: &Repo,
    identity: &str,
    doc: &Document,
    line: &check::Line,
    held_by: &[String],
) -> Draft {
    let note = doc.notes.as_ref().expect("a notes document");
    let source = shown(&doc.source());
    let now = ctx.now;
    let here = line.host == ctx.host;
    // A step names the run, and another host's names the host: only when each fits its pattern.
    let run_ok = check::run_id_ok(&line.run) && check::host_ok(&line.host);
    let (export, host, run) = (shown(&line.export), shown(&line.host), shown(&line.run));
    let mut facts = BTreeMap::new();
    let mut fact = |name: &str, value: Value| {
        facts.insert(name.to_string(), Draft::fact(value, &source, now));
    };
    fact("export", json!(export));
    fact("kit", json!(shown(&line.kit)));
    fact("tree", json!(note.tree));
    fact("commit", json!(doc.commit));
    fact("host", json!(host));
    fact("run", json!(run));
    fact("outcome", json!(line.outcome));
    fact("exit", json!(line.exit));
    fact("started_at", json!(line.started_at));
    fact("ended_at", json!(line.ended_at));
    fact(
        "held_by",
        json!(held_by.iter().map(|h| shown(h)).collect::<Vec<_>>()),
    );
    facts.insert("here".into(), Draft::fact(here, HOST_SOURCE, now));

    let next = match (run_ok, here) {
        (false, _) => Vec::new(),
        (true, true) => vec![Step::run(
            ["pot", "runs", line.run.as_str()],
            &repo.path,
            Class::Read,
        )],
        // Another host's run: its log is there. Shown, never run here.
        (true, false) => vec![Step::manual(format!("on {host}: pot runs {run}"))],
    };
    Draft {
        host: None,
        kind: FAILED,
        group: GROUP,
        id: format!("{identity}:{export}"),
        title: format!(
            "{}: {export} failed on {host} (run {run}, {})",
            repo.name,
            line.day()
        ),
        repo: Some(identity.to_string()),
        at: Some(line.ended_at.clone()),
        // A new tree, or a new run (a newer fail), is a new item.
        rev: json!({ "tree": note.tree, "host": line.host, "run": line.run }),
        facts,
        next,
        verb: None,
        also: Vec::new(),
        blocked: None,
        signs: None,
        signer: None,
        ends_when: "a newer line for that tree and export passes, or HEAD^{tree} changes",
    }
}

/// A `check.unrun`: `export` produces `check/1`, needs no param, and has no line on `tree`.
fn unrun(
    ctx: &Context,
    repo: &Repo,
    identity: &str,
    doc: &Document,
    export: &exports::Export,
    tree: &str,
    production: bool,
) -> Draft {
    let source = shown(&doc.source());
    let now = ctx.now;
    let name = shown(&export.name);
    let mut facts = BTreeMap::new();
    let mut fact = |key: &str, value: Value| {
        facts.insert(key.to_string(), Draft::fact(value, &source, now));
    };
    fact("export", json!(name));
    fact("kit", json!(export.kit.as_deref().map(shown)));
    fact("produces", json!(check::CONTRACT));
    fact("commit", json!(doc.commit));
    // HEAD's tree, as git names it (`HEAD^{tree}`), whether or not a note is on it.
    facts.insert("tree".into(), Draft::fact(tree, "git", now));
    let next = if check::export_name_ok(&export.name) {
        vec![Step::run(
            [
                "pot",
                "dispatch",
                "--recipe",
                export.name.as_str(),
                "--params",
                "{}",
            ],
            &repo.path,
            Class::Local,
        )]
    } else {
        Vec::new()
    };
    Draft {
        host: None,
        kind: UNRUN,
        group: GROUP,
        id: format!("{identity}:{name}"),
        title: format!("{}: {name} not run on this tree", repo.name),
        repo: Some(identity.to_string()),
        at: None,
        rev: json!({ "tree": tree }),
        facts,
        next,
        verb: None,
        also: Vec::new(),
        blocked: production.then(|| format!("{} is production on {}: observed only", repo.name, ctx.host)),
        signs: None,
        signer: None,
        ends_when: "a line for that tree and export, or HEAD^{tree} changes, or the export is gone",
    }
}

fn text<'a>(facts: &'a BTreeMap<String, Fact<Value>>, name: &str) -> Option<&'a str> {
    facts.get(name).and_then(Fact::get).and_then(Value::as_str)
}

/// A `check.failed`'s sentence: what failed where, and how to see why. Text from the line is already escaped in the
/// facts (`facts::shown`).
pub fn failed_sentence(title: &str, facts: &BTreeMap<String, Fact<Value>>) -> String {
    let (Some(export), Some(host), Some(run)) =
        (text(facts, "export"), text(facts, "host"), text(facts, "run"))
    else {
        return format!("{title}.");
    };
    let here = facts.get("here").and_then(Fact::get) == Some(&Value::Bool(true));
    let exit = facts
        .get("exit")
        .and_then(Fact::get)
        .and_then(Value::as_i64)
        .map_or_else(String::new, |e| format!(", exit {e}"));
    let what = format!("The newest {export} run on HEAD's tree failed (run {run} on {host}{exit}).");
    if !check::run_id_ok(run) {
        format!("{what} Its run id is not one grove puts in a command; look for it in pot on {host}.")
    } else if here {
        format!("{what} See the run's log with pot runs {run}; a newer passing run clears it.")
    } else {
        format!(
            "{what} Its log is on {host}: see it there with pot runs {run}; a newer passing run clears it."
        )
    }
}

/// A `check.unrun`'s sentence: which check has no result for this tree, and how to run it.
pub fn unrun_sentence(title: &str, facts: &BTreeMap<String, Fact<Value>>) -> String {
    let Some(export) = text(facts, "export") else {
        return format!("{title}.");
    };
    if check::export_name_ok(export) {
        format!("{export} produces check/1 and has no result for HEAD's tree. Run it with pot dispatch.")
    } else {
        format!(
            "{export} produces check/1 and has no result for HEAD's tree. Its name is not one grove puts in a \
             command: run it by hand."
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    fn facts(pairs: &[(&str, Value)]) -> BTreeMap<String, Fact<Value>> {
        pairs
            .iter()
            .map(|(k, v)| {
                (
                    (*k).to_string(),
                    Fact::known(v.clone(), "t", SystemTime::UNIX_EPOCH),
                )
            })
            .collect()
    }

    #[test]
    fn failed_says_where_to_look() {
        let at = |host: &str, run: &str, here: bool| {
            failed_sentence(
                "t",
                &facts(&[
                    ("export", json!("gate")),
                    ("host", json!(host)),
                    ("run", json!(run)),
                    ("exit", json!(1)),
                    ("here", json!(here)),
                ]),
            )
        };
        assert_eq!(
            at("testhost", "0b2d", true),
            "The newest gate run on HEAD's tree failed (run 0b2d on testhost, exit 1). See the run's log with pot \
             runs 0b2d; a newer passing run clears it."
        );
        assert!(at("mac", "a03f", false).contains("Its log is on mac: see it there with pot runs a03f"));
        assert!(at("testhost", "ZZZZ", true).contains("not one grove puts in a command"));
        assert_eq!(failed_sentence("t", &BTreeMap::new()), "t.");
    }

    #[test]
    fn unrun_says_how_to_run() {
        let of = |name: &str| unrun_sentence("t", &facts(&[("export", json!(name))]));
        assert!(of("gate").ends_with("Run it with pot dispatch."));
        assert!(of("bad name").ends_with("run it by hand."));
    }
}
