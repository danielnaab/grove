//! `check.failed` and `check.unrun` items from commit facts (`docs/concepts/commit-facts.md` §5), beyond what
//! `docs/reference/cli/checks.md` shows: only lines on the main checkout's `HEAD^{tree}` count (a merge whose tree is
//! the gated commit's carries them; one whose tree differs does not), the newest line of an export decides (a pass
//! after a fail; lines from two hosts, local and fetched), a step comes only from grove's fixed templates and only
//! when the export's name or the run id fits its pattern, a new line or a new tree is a new item, two clones give one
//! item, and reading changes no repository.
#![cfg(feature = "test-hooks")]

mod common;

use std::fmt::Write;
use std::path::Path;

use common::{World, run};
use serde_json::Value;

/// `grove inbox --json` in the checks world: its code and document. oddnotes' invalid line, `Odd` and `big-1` make
/// every inbox of this world partial; with a failed check it would need you anyway, but partial wins (exit 3).
fn inbox(world: &World) -> Value {
    let out = run(world.grove(&["inbox", "--json"]));
    assert_eq!(out.code, 3, "{}", out.stderr);
    out.json()
}

/// The items of `kind`, sorted by id.
fn of(json: &Value, kind: &str) -> Vec<Value> {
    let mut items: Vec<Value> = json["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == kind)
        .cloned()
        .collect();
    items.sort_by_key(|i| i["id"].as_str().unwrap().to_string());
    items
}

fn ids(items: &[Value]) -> Vec<&str> {
    items.iter().map(|i| i["id"].as_str().unwrap()).collect()
}

/// The item whose id ends in `:EXPORT` in repository `repo`.
fn item<'a>(items: &'a [Value], repo: &str, export: &str) -> &'a Value {
    items
        .iter()
        .find(|i| {
            let id = i["id"].as_str().unwrap();
            id.contains(&format!("/{repo}:")) && id.ends_with(&format!(":{export}"))
        })
        .unwrap_or_else(|| panic!("no item for {repo} {export} in {items:?}"))
}

fn value<'a>(item: &'a Value, fact: &str) -> &'a Value {
    &item["facts"][fact]["value"]
}

fn tree(world: &World, repo: &str) -> String {
    world
        .git(&world.src(repo), &["rev-parse", "HEAD^{tree}"])
        .trim()
        .to_string()
}

#[test]
fn failed_checks_on_the_head_tree() {
    let world = World::checks();
    let json = inbox(&world);
    let failed = of(&json, "check.failed");
    // oddnotes has no remote: its identity is this host's path.
    let odd = world.src("oddnotes").display().to_string();
    assert_eq!(
        ids(&failed),
        [
            "check:git.example.org/daniel/failing:gate".to_string(),
            "check:git.example.org/daniel/failing:lint".to_string(),
            format!("check:testhost:{odd}:gate"),
        ],
        "{failed:?}"
    );
    let failing = world.src("failing");
    let checkout = failing.display().to_string();

    // mac's fail is newer than platform-vm's pass: another host's run is a manual step.
    let gate = item(&failed, "failing", "gate");
    assert_eq!(gate["tier"], "needs_you");
    assert_eq!(gate["verb"], "See failed run");
    assert_eq!(gate["class"], "manual", "{gate}");
    assert!(
        gate["next"][0]["manual"]
            .as_str()
            .unwrap()
            .contains("on mac: pot runs a03f"),
        "{gate}"
    );
    assert_eq!(value(gate, "host"), "mac");
    assert_eq!(value(gate, "run"), "a03f");
    assert_eq!(value(gate, "outcome"), "fail");
    assert_eq!(value(gate, "exit"), 1);
    assert_eq!(value(gate, "ended_at"), "2026-12-24T11:21:52Z");
    assert_eq!(value(gate, "tree"), tree(&world, "failing").as_str());
    assert_eq!(gate["facts"]["run"]["source"], "notes:refs/notes/facts/check-1");
    assert_eq!(value(gate, "held_by"), &serde_json::json!(["local"]));

    // This host's run: `pot runs RUN` in the checkout, read.
    let lint = item(&failed, "failing", "lint");
    assert_eq!(
        lint["next"][0]["argv"],
        serde_json::json!(["pot", "runs", "0b2d"])
    );
    assert_eq!(lint["next"][0]["cwd"], checkout.as_str());
    assert_eq!(lint["next"][0]["class"], "read");

    // A run id that fails its pattern: no step, the item still shows.
    let odd = item(&failed, "oddnotes", "gate");
    assert_eq!(odd["next"], Value::Array(Vec::new()), "{odd}");
    assert_eq!(value(odd, "run"), "ZZZZ");
}

#[test]
fn a_pass_after_a_fail_on_a_carried_tree_gives_no_item() {
    let world = World::checks();
    let json = inbox(&world);
    // gated's HEAD is a merge whose tree is the gated commit's: its lines count, local (testhost's fail) and origin's
    // (platform-vm's later pass) joined. The pass is newest: nothing.
    for kind in ["check.failed", "check.unrun"] {
        assert!(
            !of(&json, kind)
                .iter()
                .any(|i| i["id"].as_str().unwrap().contains("/gated:")),
            "{kind}"
        );
    }
}

#[test]
fn unrun_checks() {
    let world = World::checks();
    let json = inbox(&world);
    let unrun = of(&json, "check.unrun");
    // unrun's note is on a merged branch's tree, not HEAD's. deploy has a required param, review is review/1,
    // status produces nothing: no item. failing's and gated's exports all have a line on the tree.
    assert_eq!(
        ids(&unrun),
        [
            "check-unrun:git.example.org/daniel/unrun:bad name",
            "check-unrun:git.example.org/daniel/unrun:gate",
        ],
        "{unrun:?}"
    );
    let gate = item(&unrun, "unrun", "gate");
    assert_eq!(gate["tier"], "housekeeping");
    assert_eq!(gate["verb"], "Run check");
    assert_eq!(
        gate["next"][0]["argv"],
        serde_json::json!(["pot", "dispatch", "--recipe", "gate", "--params", "{}"])
    );
    assert_eq!(
        gate["next"][0]["cwd"],
        world.src("unrun").display().to_string().as_str()
    );
    assert_eq!(gate["next"][0]["class"], "local");
    assert_eq!(value(gate, "kit"), "self");
    assert_eq!(value(gate, "tree"), tree(&world, "unrun").as_str());
    assert_eq!(gate["facts"]["export"]["source"], "facts:exports.facts.json");

    // A name that fails the pattern never reaches argv.
    let bad = item(&unrun, "unrun", "bad name");
    assert_eq!(bad["next"], Value::Array(Vec::new()), "{bad}");
}

#[test]
fn what_cannot_be_read_is_partial() {
    let world = World::checks();
    let json = inbox(&world);
    let facts = &json["sources"]["facts"];
    assert_eq!(facts["state"], "failed");
    let detail = facts["detail"].as_str().unwrap();
    assert!(
        detail.contains(
            "oddnotes: refs/notes/facts/check-1 line 2: not check/1: outcome is pass but exit is not 0"
        ),
        "{detail}"
    );
    assert!(detail.contains("oddnotes: refs/notes/facts/Odd"), "{detail}");
    assert!(detail.contains("over 1 MiB"), "{detail}");
    // review-1 is a contract grove does not know: listed elsewhere, no failure, no item.
    assert!(!detail.contains("review-1"), "{detail}");
    // The valid lines beside the invalid one still count: lint passed, so only gate's ZZZZ fails.
    // oddnotes is local only: its ids are `check:testhost:PATH:EXPORT`.
    let failed = of(&json, "check.failed");
    let oddnotes: Vec<&str> = ids(&failed)
        .into_iter()
        .filter(|id| id.contains("/oddnotes:"))
        .collect();
    assert_eq!(oddnotes.len(), 1, "{oddnotes:?}");
    assert!(oddnotes[0].ends_with(":gate"), "{oddnotes:?}");
}

/// A `check/1` note grove could not read (here over 1 MiB) may hold the line: no export is called unrun for it.
#[test]
fn a_note_not_read_is_not_no_line() {
    let world = World::checks();
    let gated = world.src("gated");
    let tree = tree(&world, "gated");
    let big = world.root.join("big-note");
    let mut text = String::from(r#"{"pad":""#);
    text.push_str(&"x".repeat(1_100_000));
    text.push_str("\"}\n");
    std::fs::write(&big, text).unwrap();
    let file = big.display().to_string();
    world.git(
        &gated,
        &[
            "notes",
            "--ref",
            "refs/notes/facts/check-1",
            "add",
            "-f",
            "-F",
            &file,
            &tree,
        ],
    );
    world.git(
        &gated,
        &["update-ref", "-d", "refs/notes/remotes/origin/facts/check-1"],
    );
    let json = inbox(&world);
    let detail = json["sources"]["facts"]["detail"].as_str().unwrap();
    assert!(
        detail.contains("gated: refs/notes/facts/check-1: note over 1 MiB"),
        "{detail}"
    );
    let unrun = of(&json, "check.unrun");
    assert!(
        !ids(&unrun).iter().any(|id| id.contains("/gated:")),
        "{:?}",
        ids(&unrun)
    );
}

#[test]
fn a_newer_pass_ends_the_failure() {
    let world = World::checks();
    let failing = world.src("failing");
    let tree = tree(&world, "failing");
    let line = r#"{"contract":"check/1","producer":{"tool":"pot","version":"0.15.0"},"export":"gate","kit":"self","params_digest":"sha256-x","host":"mac","run":"a040","outcome":"pass","exit":0,"started_at":"2026-12-24T13:00:00Z","ended_at":"2026-12-24T13:05:00Z"}"#;
    world.git(
        &failing,
        &[
            "notes",
            "--ref",
            "refs/notes/facts/check-1",
            "append",
            "-m",
            line,
            &tree,
        ],
    );
    let json = inbox(&world);
    let failed = of(&json, "check.failed");
    assert!(
        !ids(&failed).contains(&"check:git.example.org/daniel/failing:gate"),
        "{failed:?}"
    );
    // lint is still red.
    item(&failed, "failing", "lint");
}

#[test]
fn a_new_tree_is_a_new_question() {
    let world = World::checks();
    let failing = world.src("failing");
    std::fs::write(failing.join("CHANGE"), "new\n").unwrap();
    world.git(&failing, &["add", "CHANGE"]);
    world.git(&failing, &["commit", "-q", "-m", "a change"]);
    let json = inbox(&world);
    assert!(
        !of(&json, "check.failed")
            .iter()
            .any(|i| i["id"].as_str().unwrap().contains("/failing:"))
    );
    let unrun = of(&json, "check.unrun");
    let mut failing_unrun: Vec<&str> = ids(&unrun)
        .into_iter()
        .filter(|id| id.contains("/failing:"))
        .collect();
    failing_unrun.sort_unstable();
    assert_eq!(
        failing_unrun,
        [
            "check-unrun:git.example.org/daniel/failing:gate",
            "check-unrun:git.example.org/daniel/failing:lint",
        ]
    );
}

#[test]
fn two_clones_give_one_item() {
    let world = World::checks();
    let remote = world.root.join("remotes/failing.git");
    world.git(
        &world.home.join("src"),
        &["clone", "-q", &remote.display().to_string(), "failing2"],
    );
    let url = world.git(&world.src("failing"), &["remote", "get-url", "origin"]);
    world.git(
        &world.src("failing2"),
        &["remote", "set-url", "origin", url.trim()],
    );
    let json = inbox(&world);
    let failed = of(&json, "check.failed");
    let gate: Vec<&Value> = failed
        .iter()
        .filter(|i| i["id"] == "check:git.example.org/daniel/failing:gate")
        .collect();
    assert_eq!(gate.len(), 1, "{failed:?}");
}

/// HEAD, its ref, local branches and tags, notes refs, the index's bytes and the working tree's status.
fn fingerprint(world: &World, checkout: &Path) -> String {
    let mut print = world.git(checkout, &["rev-parse", "HEAD"]);
    print += &world.git(checkout, &["rev-parse", "--symbolic-full-name", "HEAD"]);
    print += &world.git(checkout, &["for-each-ref"]);
    print += &world.git(checkout, &["--no-optional-locks", "status", "--porcelain=v2"]);
    let index = world.git(
        checkout,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    );
    write!(print, "{:?}", std::fs::read(index.trim()).unwrap()).unwrap();
    print
}

#[test]
fn reading_checks_changes_no_repository() {
    let world = World::checks();
    let checkouts: Vec<_> = ["gated", "failing", "unrun", "oddnotes"]
        .iter()
        .map(|c| world.src(c))
        .collect();
    let before: Vec<_> = checkouts.iter().map(|c| fingerprint(&world, c)).collect();
    let json = inbox(&world);
    let lint = item(&of(&json, "check.failed"), "failing", "lint")["id"]
        .as_str()
        .unwrap()
        .to_string();
    for args in [
        &["inbox"][..],
        &["inbox", "failing", "--json"],
        &["show", &lint],
        &["status", "gated"],
        &["status", "oddnotes", "--json"],
        &["facts"],
        &["facts", "--json"],
        &["facts", "gated", "--contract", "check/1"],
    ] {
        let out = run(world.grove(args));
        assert!([0, 3, 10].contains(&out.code), "grove {args:?}: {}", out.stderr);
    }
    let after: Vec<_> = checkouts.iter().map(|c| fingerprint(&world, c)).collect();
    assert_eq!(before, after);
}

/// A newer failed run on the same tree is a new item (its rev names the run); reading again is not.
#[test]
fn a_newer_fail_is_new_again() {
    let world = World::checks();
    let failing = world.src("failing");
    let tree = tree(&world, "failing");
    let rev = |world: &World| item(&of(&inbox(world), "check.failed"), "failing", "gate")["rev"].clone();
    let before = rev(&world);
    assert_eq!(rev(&world), before);
    let line = r#"{"contract":"check/1","producer":{"tool":"pot","version":"0.15.0"},"export":"gate","kit":"self","params_digest":"sha256-x","host":"testhost","run":"b0b0","outcome":"fail","exit":1,"started_at":"2026-12-24T13:00:00Z","ended_at":"2026-12-24T13:05:00Z"}"#;
    world.git(
        &failing,
        &[
            "notes",
            "--ref",
            "refs/notes/facts/check-1",
            "append",
            "-m",
            line,
            &tree,
        ],
    );
    let json = inbox(&world);
    let gate = item(&of(&json, "check.failed"), "failing", "gate").clone();
    assert_ne!(gate["rev"], before);
    assert_eq!(
        gate["next"][0]["argv"],
        serde_json::json!(["pot", "runs", "b0b0"])
    );
}

/// Notes refs past the 64th are one unknown document, `refs/notes/facts/*`, not one each.
#[test]
fn refs_past_the_cap_are_one_document() {
    let world = World::checks();
    let od = world.src("oddnotes");
    let commit = world.git(&od, &["rev-parse", "refs/notes/facts/review-1"]);
    for i in 0..80 {
        world.git(
            &od,
            &["update-ref", &format!("refs/notes/facts/u{i:02}"), commit.trim()],
        );
    }
    let out = run(world.grove(&["facts", "oddnotes", "--json"]));
    assert_eq!(out.code, 3, "{}", out.stderr);
    let json = out.json();
    let docs = json["repos"][0]["documents"].as_array().unwrap();
    let paths: Vec<&str> = docs.iter().map(|d| d["path"].as_str().unwrap()).collect();
    // check-1, review-1 and big-1 (NAME-MAJOR) first, then Odd and 60 of the u refs: 64 refs; the 20 past them are one
    // document.
    assert_eq!(docs.len(), 64 + 1, "{paths:?}");
    let last = docs.last().unwrap();
    assert_eq!(last["path"], "refs/notes/facts/*", "{paths:?}");
    assert!(
        last["unknown"]
            .as_str()
            .unwrap()
            .contains("notes refs past the first 64"),
        "{last:#}"
    );
}

/// Many refs whose names sort before `check-1` do not push it past the cap: `check-1` is read first, so its
/// failures stay (review round 3).
#[test]
fn check_1_is_read_before_other_refs() {
    let world = World::checks();
    let failing = world.src("failing");
    let commit = world.git(&failing, &["rev-parse", "refs/notes/facts/check-1"]);
    for i in 0..70 {
        world.git(
            &failing,
            &[
                "update-ref",
                &format!("refs/notes/facts/aa{i:02}-1"),
                commit.trim(),
            ],
        );
    }
    let json = inbox(&world);
    let failed = of(&json, "check.failed");
    item(&failed, "failing", "gate");
    item(&failed, "failing", "lint");
}

/// A failed line names its host and export in a step only when they fit their patterns: a host that is not a short
/// hostname gives no step, and an export name that is not fit for a step (or too long) gives no item (lead's review,
/// 2026-12-24).
#[test]
fn odd_hosts_and_exports_give_no_step() {
    let world = World::checks();
    let failing = world.src("failing");
    let tree = tree(&world, "failing");
    let line = |export: &str, host: &str| {
        format!(
            r#"{{"contract":"check/1","producer":{{"tool":"pot","version":"0.15.0"}},"export":"{export}","kit":"self","params_digest":"sha256-x","host":"{host}","run":"c0c0","outcome":"fail","exit":1,"started_at":"2026-12-24T14:00:00Z","ended_at":"2026-12-24T14:05:00Z"}}"#
        )
    };
    let long = "x".repeat(65);
    for text in [
        line("odd", "a host; rm"),
        line("bad name", "testhost"),
        line(&long, "testhost"),
    ] {
        world.git(
            &failing,
            &[
                "notes",
                "--ref",
                "refs/notes/facts/check-1",
                "append",
                "-m",
                &text,
                &tree,
            ],
        );
    }
    let failed = of(&inbox(&world), "check.failed");
    let odd = item(&failed, "failing", "odd");
    assert_eq!(odd["next"], serde_json::json!([]), "{odd:#}");
    let names = ids(&failed);
    assert!(!names.iter().any(|id| id.ends_with(":bad name")), "{names:?}");
    assert!(
        !names.iter().any(|id| id.ends_with(&format!(":{long}"))),
        "{names:?}"
    );
}
