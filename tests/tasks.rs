//! `task.review` items from repository facts' `tasks/1` (`docs/concepts/repository-facts.md` §5), beyond what
//! `docs/reference/cli/tasks.md` shows: only the main checkout's `HEAD` is read (not its working tree, not a
//! worktree), a re-dated task is new again, the date is compared with today, a document's path never reaches argv
//! unless it is a file at `HEAD`, and reading changes no repository. Today is pinned (`GROVE_TEST_TODAY`), which only
//! the `test-hooks` feature reads.
#![cfg(feature = "test-hooks")]

mod common;

use std::fmt::Write;
use std::path::Path;

use common::{World, run};
use serde_json::Value;

/// The `task.review` items of `grove inbox --json`, with today at `today`.
fn tasks(world: &World, today: &str) -> Vec<Value> {
    let mut cmd = world.grove(&["inbox", "--json"]);
    cmd.env("GROVE_TEST_TODAY", today);
    let out = run(cmd);
    // broken's documents make every inbox of this world partial.
    assert_eq!(out.code, 3, "{}", out.stderr);
    let json = out.json();
    assert_eq!(json["sources"]["facts"]["state"], "failed");
    json["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "task.review")
        .cloned()
        .collect()
}

fn ids(items: &[Value]) -> Vec<String> {
    let mut ids: Vec<String> = items
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_string())
        .collect();
    ids.sort();
    ids
}

const NOTEBOOK: &str = "task:git.example.org/daniel/notebook:notebook/tasks/2026-12/";

#[test]
fn reads_the_main_checkouts_head_only() {
    let world = World::facts();
    let items = tasks(&world, common::TODAY);
    let ids = ids(&items);
    let stray = "task:git.example.org/daniel/stray:";
    assert_eq!(
        ids,
        [
            format!("{NOTEBOOK}orchestrator-sampling.md"),
            format!("{NOTEBOOK}publish-guide.md"),
            format!("{NOTEBOOK}write-notes.md"),
            format!("{stray}../../.ssh/id_ed25519"),
            format!("{stray}notebook/tasks/gone.md"),
        ]
    );
    // The worktree's committed task and the working tree's edit are not read.
    assert!(
        !ids.iter()
            .any(|i| i.contains("draft.md") || i.contains("uncommitted.md"))
    );
    for item in &items {
        assert_eq!(item["tier"], "needs_you");
        assert_eq!(item["verb"], "Read task");
    }
}

#[test]
fn compares_surface_on_with_today() {
    let world = World::facts();
    let notebook = |today: &str| {
        let mut ids = ids(&tasks(&world, today));
        ids.retain(|i| i.starts_with(NOTEBOOK));
        ids.iter()
            .map(|i| i.trim_start_matches(NOTEBOOK).to_string())
            .collect::<Vec<_>>()
    };
    // Before publish-guide's due date, nothing; a task surfaces on its date (not the day before) and stays;
    // try-search on its review date; the completed task never does.
    assert_eq!(notebook("2027-01-01"), Vec::<String>::new());
    assert_eq!(notebook("2027-01-02"), ["publish-guide.md"]);
    assert_eq!(notebook("2027-01-04"), ["publish-guide.md"]);
    assert_eq!(
        notebook("2027-01-19"),
        ["orchestrator-sampling.md", "publish-guide.md", "write-notes.md"]
    );
    assert_eq!(
        notebook("2027-01-20"),
        [
            "orchestrator-sampling.md",
            "publish-guide.md",
            "try-search.md",
            "write-notes.md"
        ]
    );
    assert!(!notebook("2030-01-01").iter().any(|t| t.contains("pick-host")));
}

#[test]
fn a_path_that_is_no_file_at_head_never_runs() {
    let world = World::facts();
    let items = tasks(&world, common::TODAY);
    for item in items
        .iter()
        .filter(|i| i["repo"] != "git.example.org/daniel/notebook")
    {
        assert_eq!(item["next"], Value::Array(Vec::new()), "{item}");
        assert_eq!(item["class"], "none");
        assert_eq!(item["facts"]["path"]["value"], Value::Null);
        assert!(
            item["sentence"]
                .as_str()
                .unwrap()
                .contains("is not a file at HEAD"),
            "{item}"
        );
    }
    for item in items
        .iter()
        .filter(|i| i["repo"] == "git.example.org/daniel/notebook")
    {
        let checkout = world.src("notebook").display().to_string();
        let path = item["facts"]["tree_path"]["value"].as_str().unwrap();
        assert_eq!(
            item["next"][0]["argv"],
            serde_json::json!(["git", "-C", checkout, "show", format!("HEAD:{path}"), "--"])
        );
        assert_eq!(item["next"][0]["class"], "read");
        assert_eq!(
            item["facts"]["path"]["value"],
            Value::String(format!("{checkout}/{path}"))
        );
    }
}

#[test]
fn a_re_dated_task_is_new_again() {
    let world = World::facts();
    let id = format!("{NOTEBOOK}publish-guide.md");
    let rev = |world: &World| {
        tasks(world, common::TODAY)
            .iter()
            .find(|i| i["id"] == id.as_str())
            .map(|i| i["rev"].as_str().unwrap().to_string())
            .expect("publish-guide's item")
    };
    let before = rev(&world);
    // The task was looked at: its `updated` moves, and its due date stays past. Committed, as the kit would.
    let nb = world.src("notebook");
    let doc = "notebook/tasks/tasks.facts.json";
    let committed = world.git(&nb, &["show", &format!("HEAD:{doc}")]);
    let edited = committed.replace(r#""updated": "2026-12-18""#, r#""updated": "2027-01-04""#);
    assert_ne!(committed, edited);
    std::fs::write(nb.join(doc), edited).unwrap();
    world.git(&nb, &["commit", "-q", "-am", "notebook: publish-guide looked at"]);
    assert_ne!(rev(&world), before);
}

/// HEAD, its ref, local branches and tags, and the index's bytes of a checkout.
fn fingerprint(world: &World, checkout: &Path) -> String {
    let mut print = world.git(checkout, &["rev-parse", "HEAD"]);
    print += &world.git(checkout, &["rev-parse", "--symbolic-full-name", "HEAD"]);
    print += &world.git(checkout, &["for-each-ref", "refs/heads", "refs/tags"]);
    print += &world.git(checkout, &["--no-optional-locks", "status", "--porcelain=v2"]);
    let index = world.git(
        checkout,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    );
    write!(print, "{:?}", std::fs::read(index.trim()).unwrap()).unwrap();
    print
}

#[test]
fn reading_tasks_changes_no_repository() {
    let world = World::facts();
    let checkouts: Vec<_> = ["notebook", "worktrees/notebook/draft", "broken", "stray"]
        .iter()
        .map(|c| world.src(c))
        .collect();
    let index_time = |c: &Path| {
        let index = world.git(c, &["rev-parse", "--path-format=absolute", "--git-path", "index"]);
        std::fs::metadata(index.trim()).unwrap().modified().unwrap()
    };
    let before: Vec<_> = checkouts
        .iter()
        .map(|c| (fingerprint(&world, c), index_time(c)))
        .collect();
    let id = format!("{NOTEBOOK}publish-guide.md");
    for args in [
        &["inbox"][..],
        &["inbox", "notebook", "--json"],
        &["show", &id],
        &["do", &id, "--execute"],
    ] {
        let out = run(world.grove(args));
        assert!([0, 3].contains(&out.code), "grove {args:?}: {}", out.stderr);
    }
    let after: Vec<_> = checkouts
        .iter()
        .map(|c| (fingerprint(&world, c), index_time(c)))
        .collect();
    assert_eq!(before, after);
}

/// Two documents naming the same task path (a copied notebook) give one item, so its handle stays unique.
#[test]
fn one_item_per_task_path() {
    let world = World::facts();
    let notebook = world.src("notebook");
    let doc = world.git(&notebook, &["show", "HEAD:notebook/tasks/tasks.facts.json"]);
    std::fs::create_dir_all(notebook.join("copy")).unwrap();
    std::fs::write(notebook.join("copy/tasks.facts.json"), doc).unwrap();
    world.git(&notebook, &["add", "copy"]);
    world.git(&notebook, &["commit", "-q", "-m", "a copy of the tasks"]);
    let items = tasks(&world, common::TODAY);
    let ids = ids(&items);
    let mut unique = ids.clone();
    unique.dedup();
    assert_eq!(ids, unique);
    assert_eq!(
        ids.iter().filter(|id| id.contains("/daniel/notebook:")).count(),
        3
    );
}

/// A production repository is observed only, and its facts are read too (§1: reading a blob changes nothing): its
/// tasks are items, with their read step.
#[test]
fn a_production_repositorys_facts_are_read() {
    let world = World::facts();
    let ws = world.home.join(".workstation");
    let config = ws.join("grove/grove.toml");
    let text = world.git(&ws, &["show", "HEAD:grove/grove.toml"]);
    let text = text.replace(
        r#"production = ["gamma"]"#,
        r#"production = ["gamma", "notebook"]"#,
    );
    assert!(text.contains(r#""notebook"]"#));
    std::fs::write(&config, text).unwrap();
    world.git(&ws, &["commit", "-q", "-am", "notebook is production"]);

    let status = run(world.grove(&["status", "notebook"]));
    assert!(
        status.stdout.contains("production on testhost"),
        "{}",
        status.stdout
    );
    assert!(
        status.stdout.contains("4 active, 3 to review"),
        "{}",
        status.stdout
    );
    let items = tasks(&world, common::TODAY);
    let notebook: Vec<&Value> = items
        .iter()
        .filter(|i| i["repo"] == "git.example.org/daniel/notebook")
        .collect();
    assert_eq!(notebook.len(), 3);
    for item in notebook {
        assert_eq!(item["class"], "read", "{item}");
    }
}

/// No byte that drives a terminal (a control character but the newline) and no bidi or invisible character.
fn plain_for_a_terminal(text: &str) -> bool {
    !text.chars().any(|c| {
        (c.is_control() && c != '\n')
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    })
}

/// A hostile document can mislead a title, never drive the terminal (§4): a task path and title holding ESC and a
/// right-to-left override reach `grove inbox`, `grove show` and `grove facts` escaped, in the id too; a path holding
/// one is never a file to run, even when the tree has it; and `grove facts` still prints valid JSON.
#[test]
fn hostile_text_is_escaped_everywhere() {
    let world = World::facts();
    let stray = world.src("stray");
    std::fs::write(stray.join("a\u{202e}dm.md"), "a task\n").unwrap();
    let doc = world.git(&stray, &["show", "HEAD:stray.facts.json"]);
    let doc = doc
        .replace("../../.ssh/id_ed25519", r"t/\u001b[2J\u001b[31mx.md")
        .replace("notebook/tasks/gone.md", r"a\u202edm.md")
        .replace("Read a key", r#"Say \"hi\" \u202e"#);
    std::fs::write(stray.join("stray.facts.json"), doc).unwrap();
    world.git(&stray, &["add", "-A"]);
    world.git(&stray, &["commit", "-q", "-m", "hostile text"]);

    let items: Vec<Value> = tasks(&world, common::TODAY)
        .into_iter()
        .filter(|i| i["repo"] == "git.example.org/daniel/stray")
        .collect();
    assert_eq!(items.len(), 2);
    for item in &items {
        assert!(plain_for_a_terminal(item["id"].as_str().unwrap()), "{item}");
        assert_eq!(item["next"], Value::Array(Vec::new()), "{item}");
        let short = item["short"].as_str().unwrap();
        let show = run(world.grove(&["show", short]));
        assert_eq!(show.code, 0, "{}", show.stderr);
        assert!(plain_for_a_terminal(&show.stdout), "{}", show.stdout);
    }
    let inbox = run(world.grove(&["inbox", "stray"]));
    assert!(plain_for_a_terminal(&inbox.stdout), "{}", inbox.stdout);

    let facts = run(world.grove(&["facts", "stray"]));
    assert!(plain_for_a_terminal(&facts.stdout), "{}", facts.stdout);
    // The document under its header line is still JSON, with the committed values.
    let body = facts
        .stdout
        .lines()
        .skip(1)
        .take_while(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let value: Value = serde_json::from_str(&body).unwrap_or_else(|e| panic!("{e}: {body}"));
    assert_eq!(value["tasks"][0]["title"], "Say \"hi\" \u{202e}");
}

/// Two checkouts of one forge repository share its identity: each task is one item, so its id and handle name one
/// item. Both are at the same commit (the same time), so the first in path order decides.
#[test]
fn two_clones_of_one_repository_give_one_item_per_task() {
    let world = World::facts();
    let remote = world.root.join("remotes/notebook.git");
    world.git(
        &world.home.join("src"),
        &["clone", "-q", &remote.display().to_string(), "notebook2"],
    );
    world.git(
        &world.src("notebook2"),
        &[
            "remote",
            "set-url",
            "origin",
            "https://git.example.org/daniel/notebook.git",
        ],
    );
    let items = tasks(&world, common::TODAY);
    let ids = ids(&items);
    let mut unique = ids.clone();
    unique.dedup();
    assert_eq!(ids, unique);
    let notebook: Vec<&Value> = items
        .iter()
        .filter(|i| i["repo"] == "git.example.org/daniel/notebook")
        .collect();
    assert_eq!(notebook.len(), 3);
    let checkout = world.src("notebook").display().to_string();
    for item in notebook {
        assert_eq!(item["next"][0]["argv"][2], checkout.as_str(), "{item}");
        let show = run(world.grove(&["show", item["short"].as_str().unwrap()]));
        assert_eq!(show.code, 0, "{}", show.stderr);
    }
}

/// Within the tasks group the most overdue task comes first (`surface_on` ascending; Daniel, 2026-12-23), not the
/// inbox's newest first.
#[test]
fn the_most_overdue_task_comes_first() {
    let world = World::facts();
    let out = run(world.grove(&["inbox", "notebook", "--json"]));
    let surface_on: Vec<String> = out.json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "task.review")
        .map(|i| i["facts"]["surface_on"]["value"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(surface_on, ["2027-01-02", "2027-01-05", "2027-01-05"]);
}

/// Commit, in `checkout`, publish-guide re-dated to review on 2027-01-10 (no longer due) (it no longer surfaces today).
fn re_date_publish_guide(world: &World, checkout: &Path) {
    re_date_publish_guide_at(world, checkout, None);
}

/// As [`re_date_publish_guide`], committed at `date` when one is given (else now).
fn re_date_publish_guide_at(world: &World, checkout: &Path, date: Option<&str>) {
    let doc = "notebook/tasks/tasks.facts.json";
    let committed = world.git(checkout, &["show", &format!("HEAD:{doc}")]);
    let re_dated = committed.replace(
        r#""due": "2027-01-02", "id": "notebook/tasks/2026-12/publish-guide.md""#,
        r#""due": null, "id": "notebook/tasks/2026-12/publish-guide.md""#,
    );
    let re_dated = re_dated.replacen(
        r#""surface_on": "2027-01-02""#,
        r#""surface_on": "2027-01-10""#,
        1,
    );
    assert_ne!(committed, re_dated);
    std::fs::write(checkout.join(doc), re_dated).unwrap();
    let args = ["commit", "-q", "-m", "re-date publish-guide", "--", doc];
    match date {
        Some(date) => world.git_at(checkout, date, &args),
        None => world.git(checkout, &args),
    };
}

fn notebook_tasks(world: &World) -> Vec<(String, String)> {
    tasks(world, common::TODAY)
        .iter()
        .filter(|i| i["repo"] == "git.example.org/daniel/notebook")
        .map(|i| {
            (
                i["facts"]["tree_path"]["value"]
                    .as_str()
                    .unwrap()
                    .rsplit('/')
                    .next()
                    .unwrap()
                    .to_string(),
                i["next"][0]["argv"][2].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// Two clones of one repository: the one ahead decides for all its tasks, so a stale clone never brings back a task
/// the other re-dated. (With the same commit, and so the same time, the first in path order
/// decides: `two_clones_of_one_repository_give_one_item_per_task`.)
#[test]
fn the_newest_clone_decides() {
    for stale_is_second in [true, false] {
        let world = World::facts();
        let remote = world.root.join("remotes/notebook.git");
        world.git(
            &world.home.join("src"),
            &["clone", "-q", &remote.display().to_string(), "notebook2"],
        );
        let second = world.src("notebook2");
        world.git(
            &second,
            &[
                "remote",
                "set-url",
                "origin",
                "https://git.example.org/daniel/notebook.git",
            ],
        );
        let (fresh, fresh_name) = if stale_is_second {
            (world.src("notebook"), "notebook")
        } else {
            (second.clone(), "notebook2")
        };
        re_date_publish_guide(&world, &fresh);
        let items = notebook_tasks(&world);
        let names: Vec<&str> = items.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            ["orchestrator-sampling.md", "write-notes.md"],
            "{fresh_name} is newer"
        );
        for (_, checkout) in &items {
            assert_eq!(checkout, &world.src(fresh_name).display().to_string());
        }
    }
}

/// The inbox's facts source, as its reason reads.
fn facts_reason(world: &World) -> String {
    let out = run(world.grove(&["inbox", "--json"]));
    out.json()["sources"]["facts"]["detail"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// A clone of notebook at `~/src/notebook2`, with the forge identity of the first.
fn second_clone(world: &World) -> std::path::PathBuf {
    clone_named(world, "notebook2")
}

/// A clone of notebook at `~/src/NAME`, with the forge identity of the first.
fn clone_named(world: &World, name: &str) -> std::path::PathBuf {
    let remote = world.root.join("remotes/notebook.git");
    world.git(
        &world.home.join("src"),
        &["clone", "-q", &remote.display().to_string(), name],
    );
    let second = world.src(name);
    world.git(
        &second,
        &[
            "remote",
            "set-url",
            "origin",
            "https://git.example.org/daniel/notebook.git",
        ],
    );
    second
}

/// What decides between clones is the last commit that changed their facts documents, not `HEAD`'s: a stale clone
/// with a newer commit of anything else (here an empty one) does not bring back a task the other re-dated.
#[test]
fn a_newer_commit_that_changes_no_facts_does_not_decide() {
    let world = World::facts();
    let second = second_clone(&world);
    // The re-date in the second clone, at a fixed date; the first (which path order alone would pick) gets a newer
    // commit of nothing: neither path order nor `HEAD`'s time explains the result.
    re_date_publish_guide_at(&world, &second, Some("2026-12-01T00:00:00Z"));
    world.git_at(
        &world.src("notebook"),
        "2026-12-20T00:00:00Z",
        &["commit", "-q", "--allow-empty", "-m", "nothing about tasks"],
    );
    let items = notebook_tasks(&world);
    let names: Vec<&str> = items.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["orchestrator-sampling.md", "write-notes.md"]);
    for (_, checkout) in &items {
        assert_eq!(checkout, &second.display().to_string());
    }
}

/// A clone whose `HEAD` cannot be read (not unborn) does not quietly lose to the other: the facts source says so,
/// and the inbox is partial.
#[test]
fn an_unreadable_clone_head_is_partial() {
    let world = World::facts();
    let second = second_clone(&world);
    std::fs::write(
        second.join(".git/refs/heads/broken"),
        "0000000000000000000000000000000000000001\n",
    )
    .unwrap();
    world.git(&second, &["symbolic-ref", "HEAD", "refs/heads/broken"]);
    let reason = facts_reason(&world);
    assert!(reason.contains("notebook2: HEAD unreadable"), "{reason}");
    assert_eq!(run(world.grove(&["inbox", "notebook", "--json"])).code, 3);
}

/// Many documents a repository cannot read for one reason are one entry in the source's reason.
#[test]
fn unread_documents_are_counted_per_reason() {
    let world = World::facts();
    let plain = world.src("plain");
    for n in 0..3 {
        std::fs::write(plain.join(format!("bad-{n}.facts.json")), "{").unwrap();
    }
    world.git(&plain, &["add", "-A"]);
    world.git(&plain, &["commit", "-q", "-m", "three bad documents"]);
    let reason = facts_reason(&world);
    assert!(
        reason.contains("plain: 3 documents not read (not JSON: "),
        "{reason}"
    );
    assert!(!reason.contains("bad-0.facts.json"), "{reason}");
    // A single one still names its path.
    assert!(reason.contains("broken: bad.facts.json: not JSON: "), "{reason}");
}

/// What does not count as a change of facts: a file named only `.facts.json` (no document), and anything grove's
/// pathspec would miss under `GIT_LITERAL_PATHSPECS` from the person's environment.
#[test]
fn only_document_changes_decide_between_clones() {
    for case in ["dotfile", "literal pathspecs"] {
        let world = World::facts();
        // First in path order, so that only a time can make the other decide.
        let second = clone_named(&world, "a-notebook");
        re_date_publish_guide_at(&world, &world.src("notebook"), Some("2026-12-01T00:00:00Z"));
        if case == "dotfile" {
            std::fs::write(second.join(".facts.json"), "{}\n").unwrap();
            world.git(&second, &["add", ".facts.json"]);
            world.git_at(
                &second,
                "2030-01-01T00:00:00Z",
                &["commit", "-q", "-m", "not a document"],
            );
        }
        let mut cmd = world.grove(&["inbox", "--json"]);
        cmd.env("GROVE_TEST_TODAY", common::TODAY);
        if case == "literal pathspecs" {
            // Nothing would match: every clone would be "no change", and the first in path order would decide.
            cmd.env("GIT_LITERAL_PATHSPECS", "1");
        }
        let items = run(cmd).json()["items"].clone();
        let paths: Vec<String> = items
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["kind"] == "task.review" && i["repo"] == "git.example.org/daniel/notebook")
            .map(|i| i["next"][0]["argv"][2].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(paths.len(), 2, "{case}: {paths:?}");
        for path in &paths {
            assert_eq!(path, &world.src("notebook").display().to_string(), "{case}");
        }
    }
}

/// A shallow clone's boundary commit says nothing of when its facts changed (git treats it as adding every file):
/// diverged from a full clone that re-dated a task, it does not decide, and the source says it could not tell.
#[test]
fn a_shallow_boundary_does_not_decide() {
    let world = World::facts();
    let remote = world.root.join("remotes/notebook.git");
    let url = format!("file://{}", remote.display());
    world.git(&world.root, &["clone", "-q", &url, "elsewhere"]);
    let elsewhere = world.root.join("elsewhere");
    std::fs::write(elsewhere.join("OTHER"), "other\n").unwrap();
    world.git(&elsewhere, &["add", "OTHER"]);
    world.git_at(
        &elsewhere,
        "2030-01-01T00:00:00Z",
        &["commit", "-q", "-m", "not about tasks"],
    );
    world.git(&elsewhere, &["push", "-q", "origin", "HEAD:main"]);
    world.git(
        &world.home.join("src"),
        &["clone", "-q", "--depth", "1", &url, "notebook2"],
    );
    let second = world.src("notebook2");
    world.git(
        &second,
        &[
            "remote",
            "set-url",
            "origin",
            "https://git.example.org/daniel/notebook.git",
        ],
    );
    re_date_publish_guide_at(&world, &world.src("notebook"), Some("2026-12-01T00:00:00Z"));
    let items = notebook_tasks(&world);
    let names: Vec<&str> = items.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["orchestrator-sampling.md", "write-notes.md"]);
    let reason = facts_reason(&world);
    assert!(
        reason.contains("notebook2: shallow, cannot tell whether it is newer than notebook"),
        "{reason}"
    );
}

/// A clone strictly ahead of the other decides, whatever `git log -1 -- PATHSPEC` says of its time: here it merged
/// (keeping its own side, `-s ours`) the other's newer change of facts, and git's history simplification follows the
/// side parent to the older re-date.
#[test]
fn a_clone_ahead_decides() {
    let world = World::facts();
    let first = world.src("notebook");
    let second = second_clone(&world);
    re_date_publish_guide_at(&world, &second, Some("2026-12-01T00:00:00Z"));
    // A newer change of facts in the first clone that keeps every task.
    let doc = "notebook/tasks/tasks.facts.json";
    let text = world.git(&first, &["show", &format!("HEAD:{doc}")]);
    std::fs::write(first.join(doc), format!("{text}\n")).unwrap();
    world.git_at(
        &first,
        "2026-12-10T00:00:00Z",
        &["commit", "-q", "-m", "reformat", "--", doc],
    );
    world.git(&second, &["fetch", "-q", &first.display().to_string(), "HEAD"]);
    world.git_at(
        &second,
        "2026-12-20T00:00:00Z",
        &["merge", "-q", "-s", "ours", "-m", "merge", "FETCH_HEAD"],
    );
    let items = notebook_tasks(&world);
    let names: Vec<&str> = items.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["orchestrator-sampling.md", "write-notes.md"]);
    for (_, checkout) in &items {
        assert_eq!(checkout, &second.display().to_string());
    }
    assert!(!facts_reason(&world).contains("notebook2"));
}

/// Three clones, whatever their path order: one (C) is ahead of the first (A), having merged (`-s ours`) A's newer
/// change of facts, and one (B) has diverged with a change of facts between the two. C decides: A is behind it, and
/// C holds A's change, so its facts changed no earlier than A's, whatever `git log -1 -- PATHSPEC` says of C alone.
#[test]
fn three_clones_decide_whatever_their_order() {
    for (c, b) in [("notebook2", "notebook3"), ("notebook3", "notebook2")] {
        let world = World::facts();
        let first = world.src("notebook");
        let doc = "notebook/tasks/tasks.facts.json";
        let reformat = |checkout: &Path, date: &str, newlines: usize| {
            let text = world.git(checkout, &["show", &format!("HEAD:{doc}")]);
            std::fs::write(checkout.join(doc), format!("{text}{}", "\n".repeat(newlines))).unwrap();
            world.git_at(checkout, date, &["commit", "-q", "-m", "reformat", "--", doc]);
        };
        let ahead = clone_named(&world, c);
        let diverged = clone_named(&world, b);
        reformat(&first, "2026-12-10T00:00:00Z", 1);
        re_date_publish_guide_at(&world, &ahead, Some("2026-12-01T00:00:00Z"));
        world.git(&ahead, &["fetch", "-q", &first.display().to_string(), "HEAD"]);
        world.git_at(
            &ahead,
            "2026-12-20T00:00:00Z",
            &["merge", "-q", "-s", "ours", "-m", "merge", "FETCH_HEAD"],
        );
        reformat(&diverged, "2026-12-05T00:00:00Z", 2);
        let items = notebook_tasks(&world);
        let names: Vec<&str> = items.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["orchestrator-sampling.md", "write-notes.md"], "{c}");
        for (_, checkout) in &items {
            assert_eq!(checkout, &ahead.display().to_string(), "{c}");
        }
    }
}

/// A clone with no commit yet (its `HEAD` unborn) never decides over one with a commit, even one whose time cannot be
/// read (a shallow clone), and that is no comparison to report.
#[test]
fn an_unborn_clone_never_decides_over_one_with_a_commit() {
    for extra in [&["--depth=1"][..], &["--filter=tree:0"][..]] {
        let world = World::facts();
        push_re_date(&world);
        let second = second_clone_with(&world, extra);
        world.git(&world.src("notebook"), &["checkout", "-q", "--orphan", "newroot"]);
        let items = notebook_tasks(&world);
        let names: Vec<&str> = items.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["orchestrator-sampling.md", "write-notes.md"], "{extra:?}");
        for (_, checkout) in &items {
            assert_eq!(checkout, &second.display().to_string());
        }
        let reason = facts_reason(&world);
        assert!(!reason.contains("cannot tell"), "{extra:?}: {reason}");
    }
}

/// Push to notebook's remote a commit (at a fixed date) that re-dates publish-guide, made in a scratch clone.
fn push_re_date(world: &World) {
    let remote = world.root.join("remotes/notebook.git");
    let url = format!("file://{}", remote.display());
    world.git(&world.root, &["clone", "-q", &url, "elsewhere"]);
    let elsewhere = world.root.join("elsewhere");
    re_date_publish_guide_at(world, &elsewhere, Some("2026-12-15T00:00:00Z"));
    world.git(&elsewhere, &["push", "-q", "origin", "HEAD:main"]);
}

/// A clone of notebook's remote at `~/src/notebook2` made with `extra` (`--depth 1`, `--filter=tree:0`), with the
/// forge identity of the first.
fn second_clone_with(world: &World, extra: &[&str]) -> std::path::PathBuf {
    let remote = world.root.join("remotes/notebook.git");
    world.git(&remote, &["config", "uploadpack.allowFilter", "true"]);
    let url = format!("file://{}", remote.display());
    let mut args = vec!["clone", "-q"];
    args.extend_from_slice(extra);
    args.extend_from_slice(&[&url, "notebook2"]);
    world.git(&world.home.join("src"), &args);
    let second = world.src("notebook2");
    world.git(
        &second,
        &[
            "remote",
            "set-url",
            "origin",
            "https://git.example.org/daniel/notebook.git",
        ],
    );
    second
}

/// An up-to-date shallow clone and a stale full clone: where the full clone has the shallow one's `HEAD` (fetched,
/// not merged), it is known to be behind and the shallow clone decides; where neither has the other's `HEAD`, which
/// is newer cannot be told, and the source says so instead of quietly letting the full clone decide.
#[test]
fn an_up_to_date_shallow_clone() {
    for fetched in [true, false] {
        let world = World::facts();
        push_re_date(&world);
        let second = second_clone_with(&world, &["--depth", "1"]);
        let first = world.src("notebook");
        if fetched {
            let remote = world.root.join("remotes/notebook.git");
            world.git(&first, &["fetch", "-q", &remote.display().to_string(), "main"]);
        }
        let items = notebook_tasks(&world);
        let reason = facts_reason(&world);
        let shallow = "notebook2: shallow, cannot tell whether it is newer than notebook";
        if fetched {
            let names: Vec<&str> = items.iter().map(|(n, _)| n.as_str()).collect();
            assert_eq!(names, ["orchestrator-sampling.md", "write-notes.md"]);
            for (_, checkout) in &items {
                assert_eq!(checkout, &second.display().to_string());
            }
            assert!(!reason.contains("notebook2"), "{reason}");
        } else {
            assert_eq!(items.len(), 3, "{items:?}");
            for (_, checkout) in &items {
                assert_eq!(checkout, &first.display().to_string());
            }
            assert!(reason.contains(shallow), "{reason}");
        }
    }
}

/// With a third clone, an up-to-date shallow clone ahead of a stale one still does not lose quietly to a diverged
/// clone: what it is known to hold (the stale clone's change) says only that its own change is no older, so when the
/// diverged clone's change is later, the source says which comparison it could not make. In either path order.
#[test]
fn a_shallow_clone_ahead_of_a_stale_one_does_not_lose_quietly() {
    for name in ["notebook1", "notebook3"] {
        let world = World::facts();
        push_re_date(&world);
        let shallow = second_clone_with(&world, &["--depth", "1"]);
        // The stale main checkout has the shallow clone's `HEAD` (fetched, not merged): it is known to be behind.
        let first = world.src("notebook");
        let remote = world.root.join("remotes/notebook.git");
        world.git(&first, &["fetch", "-q", &remote.display().to_string(), "main"]);
        // A clone diverged from the remote: its own re-date, older than the remote's (2026-12-15).
        let diverged = clone_named(&world, name);
        world.git(&diverged, &["reset", "-q", "--hard", "HEAD~1"]);
        re_date_publish_guide_at(&world, &diverged, Some("2026-12-10T00:00:00Z"));
        let items = notebook_tasks(&world);
        let names: Vec<&str> = items.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["orchestrator-sampling.md", "write-notes.md"], "{name}");
        for (_, checkout) in &items {
            assert_eq!(checkout, &diverged.display().to_string(), "{name}");
            assert_ne!(checkout, &shallow.display().to_string(), "{name}");
        }
        let reason = facts_reason(&world);
        let expected = format!("notebook2: shallow, cannot tell whether it is newer than {name}");
        assert!(reason.contains(&expected), "{name}: {reason}");
    }
}

/// A shallow clone more than one commit deep has a time it can read (its last change of facts is not the boundary),
/// but that time is of its own history only: what lies past the boundary, such as the other clone's `HEAD`, it cannot
/// see. Here it is ahead of the full clone, whose re-date is past its boundary, and the full clone lacks its `HEAD`;
/// its own change was committed with an earlier clock (2026-12-10, after the other's 2026-12-20). It loses on time, so
/// the source says the comparison could not be made, as for a shallow boundary. (Fuzz seed 1097 of grove #71's fourth
/// review.)
#[test]
fn a_shallow_clone_with_a_time_does_not_lose_quietly() {
    let world = World::facts();
    let remote = world.root.join("remotes/notebook.git");
    let first = world.src("notebook");
    re_date_publish_guide_at(&world, &first, Some("2026-12-20T00:00:00Z"));
    world.git(
        &first,
        &["push", "-q", &remote.display().to_string(), "HEAD:main"],
    );
    let url = format!("file://{}", remote.display());
    world.git(&world.root, &["clone", "-q", &url, "elsewhere"]);
    let elsewhere = world.root.join("elsewhere");
    world.git_at(
        &elsewhere,
        "2026-12-09T00:00:00Z",
        &["commit", "-q", "--allow-empty", "-m", "nothing about tasks"],
    );
    let doc = "notebook/tasks/tasks.facts.json";
    let text = world.git(&elsewhere, &["show", &format!("HEAD:{doc}")]);
    std::fs::write(elsewhere.join(doc), format!("{text}\n")).unwrap();
    world.git_at(
        &elsewhere,
        "2026-12-10T00:00:00Z",
        &["commit", "-q", "-m", "reformat", "--", doc],
    );
    world.git(&elsewhere, &["push", "-q", "origin", "HEAD:main"]);
    // Two commits deep: the reformat, and the empty commit as its boundary; the re-date is past it.
    let shallow = second_clone_with(&world, &["--depth", "2"]);
    let boundaries = world.git(&shallow, &["rev-parse", "HEAD~1"]);
    let shallow_file = std::fs::read_to_string(shallow.join(".git/shallow")).unwrap();
    assert_eq!(shallow_file.trim(), boundaries.trim());

    let items = notebook_tasks(&world);
    assert_eq!(items.len(), 2, "{items:?}");
    for (_, checkout) in &items {
        assert_eq!(checkout, &first.display().to_string());
    }
    let reason = facts_reason(&world);
    assert!(
        reason.contains("notebook2: shallow, cannot tell whether it is newer than notebook"),
        "{reason}"
    );
}

/// Behind is transitive, and what a clone holds counts all of it: here the stale main checkout (A, a newer change of
/// facts, 2026-12-10) is behind a clone that merged it keeping its own side (B, `-s ours`: its own re-date of
/// 2026-12-01 is what `git log` reports), and B is behind a shallow clone (C, B's merge at its boundary). No clone has
/// both A's `HEAD` and C's (B lacks C's, C lacks A's), so that A is behind C is known only through B. C holds A's
/// change, later than the change of a fourth, diverged clone (D, 2026-12-05): C decides, with no word about it.
#[test]
fn a_clone_holds_what_its_clones_behind_hold() {
    let world = World::facts();
    let remote = world.root.join("remotes/notebook.git");
    let doc = "notebook/tasks/tasks.facts.json";
    let reformat = |checkout: &Path, date: &str, newlines: usize| {
        let text = world.git(checkout, &["show", &format!("HEAD:{doc}")]);
        std::fs::write(checkout.join(doc), format!("{text}{}", "\n".repeat(newlines))).unwrap();
        world.git_at(checkout, date, &["commit", "-q", "-m", "reformat", "--", doc]);
    };
    let a = world.src("notebook");
    let b = clone_named(&world, "notebook-merged");
    let d = clone_named(&world, "notebook-diverged");
    reformat(&a, "2026-12-10T00:00:00Z", 1);
    re_date_publish_guide_at(&world, &b, Some("2026-12-01T00:00:00Z"));
    world.git(&b, &["fetch", "-q", &a.display().to_string(), "HEAD"]);
    world.git_at(
        &b,
        "2026-12-20T00:00:00Z",
        &["merge", "-q", "-s", "ours", "-m", "merge", "FETCH_HEAD"],
    );
    world.git(&b, &["push", "-q", &remote.display().to_string(), "HEAD:main"]);
    reformat(&d, "2026-12-05T00:00:00Z", 2);
    // One commit past B's merge, in a scratch clone, then a shallow clone two commits deep: the merge is its boundary.
    let url = format!("file://{}", remote.display());
    world.git(&world.root, &["clone", "-q", &url, "elsewhere"]);
    let elsewhere = world.root.join("elsewhere");
    world.git_at(
        &elsewhere,
        "2026-12-21T00:00:00Z",
        &["commit", "-q", "--allow-empty", "-m", "nothing about tasks"],
    );
    world.git(&elsewhere, &["push", "-q", "origin", "HEAD:main"]);
    let c = second_clone_with(&world, &["--depth", "2"]);

    let items = notebook_tasks(&world);
    let names: Vec<&str> = items.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["orchestrator-sampling.md", "write-notes.md"]);
    for (_, checkout) in &items {
        assert_eq!(checkout, &c.display().to_string());
    }
    let reason = facts_reason(&world);
    assert!(!reason.contains("notebook2"), "{reason}");
}

/// A treeless clone's `HEAD` reads fine, but its history of facts does not (`git log` needs trees it does not have,
/// and reads never fetch): when that history is needed, the source says so, and does not call `HEAD` unreadable.
/// When the other clone is known to be behind, it is not needed.
#[test]
fn a_treeless_clones_history_is_unreadable() {
    for ahead in [true, false] {
        let world = World::facts();
        push_re_date(&world);
        let second = second_clone_with(&world, &["--filter=tree:0"]);
        if !ahead {
            // Diverged: the first clone has a commit the treeless one lacks.
            world.git_at(
                &world.src("notebook"),
                "2026-12-20T00:00:00Z",
                &["commit", "-q", "--allow-empty", "-m", "local"],
            );
        }
        // Never a lazy fetch of the trees it lacks: its object store is the same after the reads.
        let objects = || object_files(&second.join(".git/objects"));
        let before = objects();
        let items = notebook_tasks(&world);
        let reason = facts_reason(&world);
        assert_eq!(objects(), before, "the treeless clone's object store changed");
        assert!(!reason.contains("HEAD unreadable"), "{reason}");
        if ahead {
            assert_eq!(items.len(), 2, "{items:?}");
            for (_, checkout) in &items {
                assert_eq!(checkout, &second.display().to_string());
            }
            assert!(!reason.contains("notebook2"), "{reason}");
        } else {
            // The first clone's time is known and the treeless one's is not: the first decides, and that is said.
            assert_eq!(items.len(), 3, "{items:?}");
            for (_, checkout) in &items {
                assert_eq!(checkout, &world.src("notebook").display().to_string());
            }
            assert!(
                reason
                    .contains("notebook2: history unreadable, cannot tell whether it is newer than notebook"),
                "{reason}"
            );
        }
    }
}

/// Every file under `dir` (an object store), with its size, in order.
fn object_files(dir: &Path) -> Vec<(std::path::PathBuf, u64)> {
    let mut files = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(d) = dirs.pop() {
        for entry in std::fs::read_dir(&d).unwrap() {
            let entry = entry.unwrap();
            let meta = entry.metadata().unwrap();
            if meta.is_dir() {
                dirs.push(entry.path());
            } else {
                files.push((entry.path(), meta.len()));
            }
        }
    }
    files.sort();
    files
}

/// Documents not JSON for one kind of error, at different lines and columns, are one entry.
#[test]
fn unread_documents_group_by_the_errors_kind() {
    let world = World::facts();
    let plain = world.src("plain");
    for (n, text) in ["{", " {", "\n\n{"].iter().enumerate() {
        std::fs::write(plain.join(format!("bad-{n}.facts.json")), text).unwrap();
    }
    world.git(&plain, &["add", "-A"]);
    world.git(&plain, &["commit", "-q", "-m", "three bad documents"]);
    let reason = facts_reason(&world);
    assert!(
        reason.contains("plain: 3 documents not read (not JSON: EOF while parsing an object)"),
        "{reason}"
    );
    // A single one still says where.
    assert!(
        reason.contains("broken: bad.facts.json: not JSON: ") && reason.contains(" at line "),
        "{reason}"
    );
}
