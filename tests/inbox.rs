//! `grove inbox` and `grove show` beyond the transcripts: stable handles, items that end, sources that fail or
//! are absent, inside a pot run, and the read-only guarantee over the estate.

mod common;

use common::{World, run};
use serde_json::Value;

fn items(json: &Value) -> &Vec<Value> {
    json["items"].as_array().expect("items")
}

fn find<'a>(json: &'a Value, kind: &str, title_start: &str) -> &'a Value {
    items(json)
        .iter()
        .find(|i| i["kind"] == kind && i["title"].as_str().unwrap().starts_with(title_start))
        .unwrap_or_else(|| panic!("no {kind} item {title_start}: {json:#}"))
}

#[test]
fn ids_and_handles_are_stable_and_unique() {
    let world = World::estate();
    let first = run(world.grove(&["inbox", "--json"])).json();
    let second = run(world.grove(&["inbox", "--json"])).json();
    let keys = |j: &Value| {
        items(j)
            .iter()
            .map(|i| (i["id"].clone(), i["short"].clone(), i["rev"].clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(&first), keys(&second));
    let mut shorts: Vec<_> = items(&first)
        .iter()
        .map(|i| i["short"].as_str().unwrap())
        .collect();
    shorts.sort_unstable();
    shorts.dedup();
    assert_eq!(shorts.len(), items(&first).len());

    // Every handle finds its own item.
    for item in items(&first) {
        let short = item["short"].as_str().unwrap();
        let shown = run(world.grove(&["show", short, "--json"]));
        assert_eq!(shown.code, 0, "{}", shown.stderr);
        assert_eq!(shown.json()["item"]["id"], item["id"]);
    }
}

#[test]
fn an_item_ends_when_its_facts_change_and_its_rev_follows_them() {
    let world = World::estate();
    let before = run(world.grove(&["inbox", "--json"])).json();
    let unpushed = find(&before, "git.unpushed", "beta:").clone();
    let dirty = find(&before, "git.dirty", "beta:").clone();

    // A new commit keeps the unpushed item (same id) with a new rev; committing everything ends the dirty item.
    world.git(&world.src("beta"), &["add", "-A"]);
    world.git(&world.src("beta"), &["commit", "-q", "-m", "beta: local 3"]);
    let after = run(world.grove(&["inbox", "--json"])).json();
    let again = find(&after, "git.unpushed", "beta:");
    assert_eq!(again["id"], unpushed["id"]);
    assert_eq!(again["short"], unpushed["short"]);
    assert_ne!(again["rev"], unpushed["rev"]);
    assert!(items(&after).iter().all(|i| i["id"] != dirty["id"]));

    let gone = run(world.grove(&["show", dirty["id"].as_str().unwrap()]));
    assert_eq!(gone.code, 1);
    assert!(gone.stderr.contains("it may have ended"), "{}", gone.stderr);
}

#[test]
fn a_failing_pot_is_partial_and_an_absent_one_is_not() {
    let world = World::estate();
    world.stub(
        "pot",
        "#!/bin/sh\necho 'pot: state directory unreadable' >&2\nexit 1\n",
    );
    let out = run(world.grove(&["inbox"]));
    assert_eq!(out.code, 3, "{}", out.stdout);
    assert!(out.stdout.contains("? runs: pot runs failed"), "{}", out.stdout);
    assert!(!out.stdout.contains("run.review"));
    let json = run(world.grove(&["inbox", "--json"])).json();
    assert_eq!(json["sources"]["pot"]["state"], "failed");

    // The plain world has no pot and no tuteur: their items are missing, said once, and that is not partial.
    let plain = World::build();
    let out = run(plain.grove(&["inbox"]));
    assert_eq!(out.code, 10, "{}", out.stdout);
    assert!(
        out.stdout.contains("? runs: pot not found on PATH"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("? pins: tuteur not found on PATH"),
        "{}",
        out.stdout
    );
}

#[test]
fn nothing_needs_you_exits_0() {
    let world = World::build();
    // Only alpha (clean and even) and delta (local only) are left to scan.
    let toml = "version = 1\n\n[discover]\nscan = [\"~/src/alpha\", \"~/src/delta\"]\n";
    let ws = world.home.join(".workstation");
    std::fs::write(ws.join("grove/grove.toml"), toml).unwrap();
    world.git(&ws, &["commit", "-q", "-am", "grove: only alpha and delta"]);
    let out = run(world.grove(&["inbox"]));
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(out.stdout.starts_with("nothing needs you\n"), "{}", out.stdout);
}

#[test]
fn inside_a_pot_run_nothing_may_run() {
    let world = World::estate();
    let mut cmd = world.grove(&["inbox", "--json"]);
    cmd.env("POT_POLICY", "/nonexistent/policy.json");
    let json = run(cmd).json();
    for item in items(&json) {
        if item["next"].as_array().unwrap().is_empty() {
            continue;
        }
        assert_eq!(item["runs_here"], false, "{item:#}");
        assert!(item["why_not"].as_str().unwrap().contains("inside a pot run"));
    }
    assert_eq!(json["summary"]["runs_here"], 0);
}

#[test]
fn the_estate_does_not_change() {
    let world = World::estate();
    let repos: Vec<_> = ["alpha", "beta", "gamma", "kit", "app", "worktrees/gamma/feature"]
        .iter()
        .map(|r| world.src(r))
        .collect();
    let state = |dir: &std::path::Path| {
        [
            world.git(dir, &["rev-parse", "HEAD"]),
            world.git(dir, &["for-each-ref"]),
            world.git(
                dir,
                &["status", "--porcelain=v2", "--branch", "--untracked-files=all"],
            ),
            std::fs::read(world.git(dir, &["rev-parse", "--git-dir"]).trim().to_string() + "/index")
                .map(|b| b.len().to_string())
                .unwrap_or_default(),
        ]
        .join("\n")
    };
    let before: Vec<_> = repos.iter().map(|r| state(r)).collect();
    for args in [
        &["inbox"][..],
        &["inbox", "--json"],
        &["show", "40c7"],
        &["show", "541a", "--json"],
    ] {
        let out = run(world.grove(args));
        assert!(
            [0, 10].contains(&out.code),
            "grove {args:?}: {}{}",
            out.stdout,
            out.stderr
        );
    }
    let after: Vec<_> = repos.iter().map(|r| state(r)).collect();
    assert_eq!(before, after);
}

#[test]
fn host_items_name_their_host_and_keep_their_ids_on_any_host() {
    let world = World::estate();
    let json = run(world.grove(&["inbox", "--json"])).json();
    let switch = find(&json, "host.step", "mac:");
    assert_eq!(switch["id"], "host:mac:switch:.workstation");
    assert_eq!(switch["where"], "mac");
    assert_eq!(switch["runs_here"], false);
    assert_eq!(switch["class"], "host");
    let here = find(&json, "host.step", "testhost:");
    assert_eq!(here["runs_here"], true);
    let report = find(&json, "host.report", "old-mac:");
    assert_eq!(report["id"], "report:old-mac");

    // Another host sees the same ids and handles for mac's and old-mac's items.
    let mut cmd = world.grove(&["inbox", "--json"]);
    cmd.env("GROVE_HOST", "elsewhere");
    let there = run(cmd).json();
    for id in ["host:mac:switch:.workstation", "report:old-mac", "report:mac"] {
        let a = items(&json).iter().find(|i| i["id"] == id).unwrap();
        let b = items(&there).iter().find(|i| i["id"] == id).unwrap();
        assert_eq!(a["short"], b["short"], "{id}");
        assert_eq!(a["rev"], b["rev"], "{id}");
    }
}
