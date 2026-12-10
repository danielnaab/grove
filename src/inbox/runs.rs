//! Items from pot's runs (`pot runs --json`, runs/1 or runs/2): `run.review` per run in review, and `run.stopped` per
//! workspace whose newest run is a stop that no grant has covered since.
//!
//! Stops collapse per workspace: only the newest run of a workspace matters, since starting it again (or a newer
//! run) supersedes the older stops. pot's ids are four hex digits and repeat, so a run's id carries its start
//! time. A stop whose checkout was removed since ends. No pot on `PATH` gives no items; a pot that fails makes the source `failed` (exit 3).

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;
use std::time::SystemTime;

use serde_json::{Value, json};

use super::{Alt, Draft, repo_identity};
use crate::commands::Setup;
use crate::context::Context;
use crate::fact::Fact;
use crate::sources::{Run, Sources, State};
use crate::step::{Class, Step};

pub fn items(ctx: &Context, setup: &Setup, sources: &Sources) -> (Vec<Draft>, State) {
    let runs = match sources.all_runs() {
        Ok(runs) => runs,
        Err(state) => return (Vec::new(), state.clone()),
    };
    let mut drafts: Vec<Draft> = runs
        .iter()
        .filter(|r| r.state == "review")
        .map(|r| review(ctx, setup, r))
        .collect();

    // The runs of each workspace, newest last.
    let mut by_workspace: BTreeMap<String, Vec<&Run>> = BTreeMap::new();
    for run in runs {
        if let Some(key) = workspace_key(run) {
            by_workspace.entry(key).or_default().push(run);
        }
    }
    for (key, mut runs) in by_workspace {
        runs.sort_by(|a, b| a.started.cmp(&b.started));
        let Some((newest, older)) = runs.split_last() else {
            continue;
        };
        // A stop in a checkout that was removed since (an agent's worktree, `wt rm`) has nothing left to grant: it
        // ends, and the older stops it superseded stay superseded.
        if let Some(stop) = newest
            .stop
            .as_ref()
            .filter(|s| newest.state == "stopped" && !s.granted_since && !removed(newest))
        {
            let superseded: Vec<&str> = older
                .iter()
                .filter(|r| r.state == "stopped")
                .map(|r| r.id.as_str())
                .collect();
            drafts.push(stopped(ctx, setup, &key, newest, stop, &superseded));
        }
    }
    (drafts, State::Ok)
}

/// The run's checkout is gone from this host. A run without a path is not: there is nothing to look at.
fn removed(run: &Run) -> bool {
    run.workspaces.first().is_some_and(|p| !p.exists())
}

/// A workspace's identity as pot names it (`repo:…`), else its path. A run without a workspace has none.
fn workspace_key(run: &Run) -> Option<String> {
    run.workspace_id
        .clone()
        .or_else(|| run.workspaces.first().map(|p| p.display().to_string()))
}

/// The workspace's name and the repository it is a checkout of, when grove knows it.
fn workspace(ctx: &Context, setup: &Setup, run: &Run) -> (String, Option<String>, std::path::PathBuf) {
    let Some(path) = run.workspaces.first() else {
        return ("(no workspace)".into(), None, ctx.home.clone());
    };
    let repo = setup.repos.iter().find(|r| {
        r.checkouts
            .iter()
            .any(|c| c.path == *path || path.canonicalize().is_ok_and(|p| p == c.path))
    });
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    (name, repo.map(|r| repo_identity(ctx, r)), path.clone())
}

fn review(ctx: &Context, setup: &Setup, run: &Run) -> Draft {
    let (name, repo, path) = workspace(ctx, setup, run);
    let mut title = format!("{name}: pot run {} in review", run.id);
    if let Some(n) = run.commits {
        let _ = write!(
            title,
            ", {}",
            crate::output::plural(usize::try_from(n).unwrap_or(0), "commit")
        );
    }
    if !run.attention.is_empty() {
        let _ = write!(title, " ({})", run.attention.join("; "));
    }
    title.push_str(&thread_suffix(run));
    let now = ctx.now;
    let mut facts = BTreeMap::new();
    facts.insert("run".into(), Draft::fact(&run.id, "pot", now));
    facts.insert("state".into(), Draft::fact(&run.state, "pot", now));
    facts.insert("started".into(), Draft::fact(&run.started, "pot", now));
    facts.insert("ended".into(), Draft::fact(&run.ended, "pot", now));
    facts.insert("workspace".into(), Draft::fact(&path, "pot", now));
    facts.insert(
        "commits".into(),
        Draft::fact(
            json!({ "total": run.commits, "unsigned": run.unsigned }),
            "pot",
            now,
        ),
    );
    facts.insert("attention".into(), Draft::fact(&run.attention, "pot", now));
    place(&mut facts, run, now);
    Draft {
        host: None,
        kind: "run.review",
        group: "runs",
        id: format!("{}:{}", run.id, run.started.as_deref().unwrap_or("?")),
        title,
        repo,
        at: run.ended.clone().or_else(|| run.started.clone()),
        rev: json!({ "state": run.state, "attention": run.attention }),
        facts,
        next: vec![Step::run(
            ["pot", "review", &run.id, "--fetch"],
            &path,
            Class::Read,
        )],
        // pot's own commands for a run in review (pot.md, `pot review`, `pot runs`): its record and commits, its
        // log, and dropping its clone. Taking the commits is git's, once fetched (`git merge pot-ID`).
        verb: None,
        also: [
            Alt::new(
                "show",
                "Show run",
                vec![Step::run(["pot", "review", &run.id], &path, Class::Read)],
            ),
            Alt::new(
                "log",
                "Run log",
                vec![Step::run(["pot", "runs", &run.id], &path, Class::Read)],
            ),
            Alt::new(
                "discard",
                "Discard run",
                vec![Step::run(
                    ["pot", "review", &run.id, "--discard"],
                    &path,
                    Class::Local,
                )],
            ),
        ]
        .into_iter()
        .chain(pane(run, &path))
        .collect(),
        blocked: None,
        signs: None,
        signer: None,
        ends_when: "the run is fetched or discarded",
    }
}

fn stopped(
    ctx: &Context,
    setup: &Setup,
    key: &str,
    run: &Run,
    stop: &crate::sources::Stop,
    superseded: &[&str],
) -> Draft {
    let (name, repo, path) = workspace(ctx, setup, run);
    let now = ctx.now;
    let mut facts = BTreeMap::new();
    facts.insert("run".into(), Draft::fact(&run.id, "pot", now));
    facts.insert("started".into(), Draft::fact(&run.started, "pot", now));
    facts.insert("workspace".into(), Draft::fact(&path, "pot", now));
    facts.insert("reason".into(), Draft::fact(&stop.reason, "pot", now));
    facts.insert("wanted".into(), Draft::fact(&stop.wanted, "pot", now));
    facts.insert("fix".into(), Draft::fact(&stop.fix, "pot", now));
    facts.insert(
        "granted_since".into(),
        Draft::fact(stop.granted_since, "pot", now),
    );
    facts.insert("supersedes".into(), Draft::fact(superseded, "pot", now));
    place(&mut facts, run, now);
    let reason = if stop.reason.is_empty() {
        "a reason pot gives"
    } else {
        &stop.reason
    };
    Draft {
        host: None,
        kind: "run.stopped",
        group: "runs",
        id: key.to_string(),
        title: format!(
            "{name}: pot run {} stopped for a {reason}{}",
            run.id,
            thread_suffix(run)
        ),
        repo,
        at: run.started.clone(),
        rev: json!({ "wanted": stop.wanted }),
        facts,
        next: vec![grant_step(stop.fix.as_deref(), &run.id, &path)],
        verb: None,
        also: [Alt::new(
            "log",
            "Run log",
            vec![Step::run(["pot", "runs", &run.id], &path, Class::Read)],
        )]
        .into_iter()
        .chain(pane(run, &path))
        .collect(),
        blocked: None,
        signs: None,
        signer: None,
        ends_when: "a grant covers it, a newer run of the workspace starts, or its checkout is removed",
    }
}

/// Where a run belongs, when pot says (runs/2): the thread it claims and the Rex pane it was started from. Neither
/// is in the item's `rev`: they never change what there is to do.
fn place(facts: &mut BTreeMap<String, Fact<Value>>, run: &Run, now: SystemTime) {
    if let Some(thread) = &run.thread {
        if let Some(name) = &thread.name {
            facts.insert("thread".into(), Draft::fact(name, "pot", now));
        }
        for (tool, id) in &thread.external {
            facts.insert(format!("thread_{tool}"), Draft::fact(id, "pot", now));
        }
    }
    if let Some(block) = &run.rex_block {
        facts.insert("rex_block".into(), Draft::fact(block, "pot", now));
    }
}

/// ` · axel-trial`: the run's thread, for the end of a title. A task record's path is its file's name without `.md`;
/// text is cut to 40 characters. Nothing for a run that names none (an Axel id alone is a fact, not a name).
fn thread_suffix(run: &Run) -> String {
    let Some(name) = run.thread.as_ref().and_then(|t| t.name.as_deref()) else {
        return String::new();
    };
    let name = name
        .strip_suffix(".md")
        .map_or(name, |path| path.rsplit('/').next().unwrap_or(path));
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim();
    if name.is_empty() {
        String::new()
    } else if name.chars().count() > 40 {
        format!(" · {}…", name.chars().take(39).collect::<String>())
    } else {
        format!(" · {name}")
    }
}

/// Focus the Rex pane the run was started from: Rex's own command, by the pane's id, which stays the same when its
/// tab moves to another session. Rex says so when the pane is gone. Only for what looks like a pane's id.
fn pane(run: &Run, path: &Path) -> Option<Alt> {
    let block = run.rex_block.as_deref()?;
    let id = block.strip_prefix("block:")?;
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)) {
        return None;
    }
    Some(Alt::new(
        "pane",
        "Go to pane",
        vec![Step::run(["rex", "focus", "-s", block, block], path, Class::Read)],
    ))
}

/// pot's `fix` as a step: `pot grant …` runs (class `sign`: it grants in the person's name, Decision 1 of the
/// inbox note), anything else is text for a person.
fn grant_step(fix: Option<&str>, id: &str, path: &Path) -> Step {
    let Some(fix) = fix else {
        return Step::manual(format!("see why with: pot runs {id}"));
    };
    let words: Vec<&str> = fix.split_whitespace().collect();
    let plain = |w: &&str| {
        w.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.@:/".contains(c))
    };
    if words.len() >= 2 && words[0] == "pot" && words[1] == "grant" && words.iter().all(plain) {
        Step::run(words, path, Class::Sign)
    } else {
        Step::manual(fix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn in_thread(name: &str) -> Run {
        Run {
            thread: Some(crate::sources::Thread {
                name: Some(name.into()),
                ..Default::default()
            }),
            ..Run::default()
        }
    }

    #[test]
    fn a_thread_s_name_in_a_title() {
        let suffix = |name: &str| thread_suffix(&in_thread(name));
        assert_eq!(suffix("notebook/tasks/2026-12/axel-trial.md"), " · axel-trial");
        assert_eq!(suffix("fix the docs"), " · fix the docs");
        assert_eq!(suffix("either/or"), " · either/or");
        assert_eq!(suffix("a\u{1b}[31mb"), " · a[31mb");
        assert_eq!(suffix(" "), "");
        assert_eq!(suffix(&"x".repeat(50)).chars().count(), 3 + 40);
        assert_eq!(thread_suffix(&Run::default()), "");
    }

    #[test]
    fn a_pane_only_by_its_id() {
        let alt = |block: &str| {
            let run = Run {
                rex_block: Some(block.into()),
                ..Run::default()
            };
            pane(&run, Path::new("/w"))
        };
        assert_eq!(
            alt("block:01a2-b").unwrap().next,
            [Step::run(
                ["rex", "focus", "-s", "block:01a2-b", "block:01a2-b"],
                Path::new("/w"),
                Class::Read
            )]
        );
        for odd in ["", "--help", "left", "block:", "block:a b", "window:01"] {
            assert_eq!(alt(odd), None, "{odd}");
        }
        assert_eq!(pane(&Run::default(), Path::new("/w")), None);
    }

    #[test]
    fn only_pot_grant_runs() {
        let path = Path::new("/w");
        assert_eq!(
            grant_step(Some("pot grant agent"), "a1b2", path),
            Step::run(["pot", "grant", "agent"], path, Class::Sign)
        );
        assert_eq!(
            grant_step(Some("pot grant x; rm -r ~"), "a1b2", path),
            Step::manual("pot grant x; rm -r ~")
        );
        assert_eq!(
            grant_step(Some("declare the guarantee"), "a1b2", path),
            Step::manual("declare the guarantee")
        );
        assert_eq!(
            grant_step(None, "a1b2", path),
            Step::manual("see why with: pot runs a1b2")
        );
    }
}
