//! `facts.unpushed` (`docs/concepts/commit-facts.md` §5): a local `refs/notes/facts/X` with commits that its
//! remote-tracking `refs/notes/remotes/REMOTE/facts/X` lacks is one item per repository, remote and ref: a push, with
//! a `cat_sort_uniq` merge first when the remote ref has commits the local lacks. Nothing is offered when the remote
//! ref holds the local's commits, or the repository has no remote; a new local line is a new item; and `grove do`
//! never runs the push without a person's `y`, nor changes a ref.

mod common;

use std::path::Path;

use common::{World, run};
use serde_json::Value;

const REF: &str = "refs/notes/facts/check-1";

/// The `facts.unpushed` items of `grove inbox --json`.
fn unpushed(world: &World) -> Vec<Value> {
    let out = run(world.grove(&["inbox", "--json"]));
    assert!([0, 3, 10, 11].contains(&out.code), "{}", out.stderr);
    let json = out.json();
    json["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "facts.unpushed")
        .cloned()
        .collect()
}

/// The item of checkout `~/src/NAME` toward origin: `facts-push:REPO_ID:CHECKOUT:origin:REF`.
fn of<'a>(items: &'a [Value], name: &str) -> Option<&'a Value> {
    let start = format!("facts-push:git.example.org/daniel/{name}:");
    let end = format!("/src/{name}:origin:{REF}");
    items.iter().find(|i| {
        let id = i["id"].as_str().unwrap();
        id.starts_with(&start) && id.ends_with(&end)
    })
}

/// The push step's argv: it carries the notes refspec, so git moves the remote-tracking ref on the push.
fn push_argv(dir: &str) -> Vec<String> {
    [
        "git",
        "-c",
        "remote.origin.fetch=+refs/notes/facts/*:refs/notes/remotes/origin/facts/*",
        "-C",
        dir,
        "push",
        "origin",
        &format!("{REF}:{REF}"),
    ]
    .map(str::to_string)
    .to_vec()
}

fn argv(step: &Value) -> Vec<&str> {
    step["argv"]
        .as_array()
        .unwrap_or_else(|| panic!("no argv: {step:#}"))
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect()
}

fn refs(world: &World, dir: &Path) -> String {
    world.git(dir, &["for-each-ref"]) + &world.git(dir, &["status", "--porcelain=v2", "--branch"])
}

#[test]
fn a_ref_the_remote_lacks_is_one_push() {
    let world = World::checks();
    let items = unpushed(&world);
    let failing = world.src("failing");
    let dir = failing.display().to_string();
    let item = of(&items, "failing").unwrap_or_else(|| panic!("no failing item: {items:#?}"));
    assert_eq!(item["title"], format!("failing: push {REF} to origin"));
    assert_eq!(item["tier"], "housekeeping");
    assert_eq!(item["verb"], "Push notes");
    assert_eq!(item["class"], "push");
    let next = item["next"].as_array().unwrap();
    assert_eq!(next.len(), 1, "{item:#}");
    assert_eq!(argv(&next[0]), push_argv(&dir));
    assert_eq!(next[0]["cwd"], dir);
    assert_eq!(next[0]["class"], "push");
    let local = world.git(&failing, &["rev-parse", REF]);
    assert_eq!(item["facts"]["commit"]["value"], local.trim());
    assert_eq!(item["facts"]["remote_commit"]["value"], Value::Null);
    assert_eq!(item["facts"]["merge"]["value"], false);
    assert_eq!(item["facts"]["notes_ref"]["value"], REF);
    assert_eq!(item["facts"]["remote"]["value"], "origin");
}

#[test]
fn diverged_refs_merge_then_push() {
    let world = World::checks();
    let items = unpushed(&world);
    let gated = world.src("gated");
    let dir = gated.display().to_string();
    let item = of(&items, "gated").unwrap_or_else(|| panic!("no gated item: {items:#?}"));
    assert_eq!(
        item["title"],
        format!("gated: push {REF} to origin (merge first)")
    );
    assert_eq!(item["class"], "push");
    let next = item["next"].as_array().unwrap();
    assert_eq!(next.len(), 2, "{item:#}");
    let remote = "refs/notes/remotes/origin/facts/check-1";
    assert_eq!(
        argv(&next[0]),
        [
            "git",
            "-C",
            &dir,
            "notes",
            "--ref",
            REF,
            "merge",
            "-s",
            "cat_sort_uniq",
            remote
        ]
    );
    assert_eq!(next[0]["class"], "local");
    assert_eq!(argv(&next[1]), push_argv(&dir));
    assert_eq!(next[1]["class"], "push");
    assert_eq!(item["facts"]["merge"]["value"], true);
    let remote_commit = world.git(&gated, &["rev-parse", remote]);
    assert_eq!(item["facts"]["remote_commit"]["value"], remote_commit.trim());
}

#[test]
fn nothing_to_push_is_no_item() {
    let world = World::checks();
    let items = unpushed(&world);
    // unrun's notes were pushed and fetched; oddnotes has no remote; alpha has only origin's (fetched by none here).
    for name in ["unrun", "oddnotes", "alpha"] {
        assert!(
            !items
                .iter()
                .any(|i| i["title"].as_str().unwrap().starts_with(&format!("{name}:"))),
            "{name}: {items:#?}"
        );
    }
    assert_eq!(items.len(), 2, "{items:#?}");
}

#[test]
fn a_local_ref_the_remote_ref_holds_is_no_item() {
    let world = World::checks();
    let gated = world.src("gated");
    // origin's ref moves on to a merge of both: it holds the local commit.
    let local = world.git(&gated, &["rev-parse", REF]);
    let remote = "refs/notes/remotes/origin/facts/check-1";
    let theirs = world.git(&gated, &["rev-parse", remote]);
    let tree = world.git(&gated, &["rev-parse", &format!("{}^{{tree}}", local.trim())]);
    let merged = world.git(
        &gated,
        &[
            "commit-tree",
            tree.trim(),
            "-p",
            local.trim(),
            "-p",
            theirs.trim(),
            "-m",
            "merged",
        ],
    );
    world.git(&gated, &["update-ref", remote, merged.trim()]);
    assert!(of(&unpushed(&world), "gated").is_none());
}

#[test]
fn a_new_local_line_is_a_new_item() {
    let world = World::checks();
    let failing = world.src("failing");
    let before = of(&unpushed(&world), "failing").unwrap()["rev"].clone();
    let tree = world.git(&failing, &["rev-parse", "HEAD^{tree}"]);
    world.git(
        &failing,
        &["notes", "--ref", REF, "append", "-m", "{}", tree.trim()],
    );
    let after = of(&unpushed(&world), "failing").unwrap()["rev"].clone();
    assert_ne!(before, after);
}

#[test]
fn grove_do_never_pushes_without_a_terminal() {
    let world = World::checks();
    let gated = world.src("gated");
    let before = refs(&world, &gated);
    let items = unpushed(&world);
    let item = of(&items, "gated").unwrap();
    let id = item["id"].as_str().unwrap();
    let out = run(world.grove(&["do", id, "--execute"]));
    assert_eq!(out.code, 10, "{}{}", out.stdout, out.stderr);
    assert!(
        out.stdout
            .contains("not run: push steps need a fresh y at a terminal"),
        "{}",
        out.stdout
    );
    assert_eq!(refs(&world, &gated), before);
}

#[test]
fn a_production_repository_is_observed_only() {
    let world = World::checks();
    let config = world.home.join(".workstation");
    let toml = world.git(&config, &["show", "HEAD:grove/grove.toml"]);
    // gated is production on this host: shown, never run.
    let toml = toml.replace("production = [\"gamma\"]", "production = [\"gamma\", \"gated\"]");
    std::fs::write(config.join("grove/grove.toml"), toml).unwrap();
    world.git(&config, &["commit", "-q", "-am", "gated is production"]);
    let items = unpushed(&world);
    let item = of(&items, "gated").unwrap_or_else(|| panic!("{items:#?}"));
    assert_eq!(item["runs_here"], false);
    assert_eq!(item["why_not"], "gated is production on testhost: observed only");
}

#[test]
fn a_remote_ref_behind_the_local_is_a_push_only() {
    let world = World::checks();
    let failing = world.src("failing");
    let remote = "refs/notes/remotes/origin/facts/check-1";
    // origin had the note as it was; a line added since is not there yet.
    let pushed = world.git(&failing, &["rev-parse", REF]);
    world.git(&failing, &["update-ref", remote, pushed.trim()]);
    assert!(of(&unpushed(&world), "failing").is_none());
    let tree = world.git(&failing, &["rev-parse", "HEAD^{tree}"]);
    world.git(
        &failing,
        &["notes", "--ref", REF, "append", "-m", "{}", tree.trim()],
    );
    let items = unpushed(&world);
    let item = of(&items, "failing").unwrap_or_else(|| panic!("{items:#?}"));
    assert_eq!(item["title"], format!("failing: push {REF} to origin"));
    assert_eq!(item["next"].as_array().unwrap().len(), 1);
    assert_eq!(item["facts"]["merge"]["value"], false);
    assert_eq!(item["facts"]["remote_commit"]["value"], pushed.trim());
}

/// A remote named `local` is not the local refs: its remote-tracking notes are never offered for a push (review,
/// 2026-12-24).
#[test]
fn a_remote_named_local_is_not_the_local_refs() {
    let world = World::checks();
    let gated = world.src("gated");
    world.git(
        &gated,
        &[
            "remote",
            "add",
            "local",
            "https://git.example.org/daniel/gated.git",
        ],
    );
    let theirs = world.git(&gated, &["rev-parse", "refs/notes/remotes/origin/facts/check-1"]);
    world.git(
        &gated,
        &[
            "update-ref",
            "refs/notes/remotes/local/facts/check-1",
            theirs.trim(),
        ],
    );
    let items = unpushed(&world);
    for item in &items {
        let id = item["id"].as_str().unwrap();
        assert!(!id.contains("refs/notes/remotes/"), "{id}");
    }
    // gated's own ref is still offered to origin; to the remote named local, never (its notes are not read, so it
    // would never end).
    assert!(of(&items, "gated").is_some());
    assert!(
        !items
            .iter()
            .any(|i| i["id"].as_str().unwrap().contains(":local:")),
        "{items:#?}"
    );
}

/// At most 64 local notes refs are looked at; the rest are said once, as the facts source's reason.
#[test]
fn local_refs_past_the_cap_are_said_once() {
    let world = World::checks();
    let failing = world.src("failing");
    let local = world.git(&failing, &["rev-parse", REF]);
    for i in 0..70 {
        world.git(
            &failing,
            &[
                "update-ref",
                &format!("refs/notes/facts/aa{i:02}-1"),
                local.trim(),
            ],
        );
    }
    let out = run(world.grove(&["inbox", "--json"]));
    let json = out.json();
    let mine = json["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "facts.unpushed" && i["id"].as_str().unwrap().contains("/failing:"))
        .count();
    assert_eq!(mine, 64);
    // check-1 sorts after the aa refs, and is still kept: the reader's order, check-1 first.
    let items = unpushed(&world);
    assert!(of(&items, "failing").is_some(), "check-1 was dropped");
    let detail = json["sources"]["facts"]["detail"].as_str().unwrap();
    assert!(
        detail.contains("failing: not read: 7 local notes refs past the first 64"),
        "{detail}"
    );
}

/// The printed push carries the notes refspec, so running it (here by hand, in the test world, as `grove do` would
/// after a `y`) moves the remote-tracking notes ref and the item ends at once, with no `grove sync` (the lead's
/// answer, 2026-12-24).
#[test]
fn the_push_ends_the_item_at_once() {
    let world = World::checks();
    let failing = world.src("failing");
    let items = unpushed(&world);
    let item = of(&items, "failing").expect("an item");
    let next = item["next"].as_array().unwrap();
    let argv = argv(&next[0]);
    let out = std::process::Command::new("git")
        .args(&argv[1..])
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let local = world.git(&failing, &["rev-parse", REF]);
    let tracking = world.git(
        &failing,
        &["rev-parse", "refs/notes/remotes/origin/facts/check-1"],
    );
    assert_eq!(local, tracking);
    assert!(of(&unpushed(&world), "failing").is_none());
}

/// Only the remote the main checkout's upstream names is offered: a second remote, which may never take notes, is
/// not; a checkout with no upstream has nothing offered.
#[test]
fn only_the_upstream_remote() {
    let world = World::checks();
    let failing = world.src("failing");
    world.git(
        &failing,
        &[
            "remote",
            "add",
            "upstream",
            "https://git.example.org/daniel/failing.git",
        ],
    );
    let items = unpushed(&world);
    assert!(of(&items, "failing").is_some());
    assert!(
        !items
            .iter()
            .any(|i| i["id"].as_str().unwrap().contains(":upstream:")),
        "{items:#?}"
    );
    world.git(&failing, &["branch", "--unset-upstream"]);
    assert!(of(&unpushed(&world), "failing").is_none());
}

/// Two clones of one repository each offer their own notes: the checkout is in the id.
#[test]
fn each_clone_offers_its_own() {
    let world = World::checks();
    let failing = world.src("failing");
    let other = world.home.join("src/failing-2");
    let remote = world.root.join("remotes/failing.git");
    world.git(
        &world.home.join("src"),
        &[
            "clone",
            "-q",
            &remote.display().to_string(),
            &other.display().to_string(),
        ],
    );
    world.git(
        &other,
        &[
            "remote",
            "set-url",
            "origin",
            "https://git.example.org/daniel/failing.git",
        ],
    );
    world.git(
        &other,
        &[
            "config",
            &format!("url.{}/.insteadOf", world.root.join("remotes").display()),
            "https://git.example.org/daniel/",
        ],
    );
    let tree = world.git(&other, &["rev-parse", "HEAD^{tree}"]);
    world.git(
        &other,
        &["notes", "--ref", REF, "add", "-m", "{\"x\":1}", tree.trim()],
    );
    let items = unpushed(&world);
    let ours: Vec<&str> = items
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .filter(|id| id.starts_with("facts-push:git.example.org/daniel/failing:"))
        .collect();
    assert_eq!(ours.len(), 2, "{ours:?}");
    assert!(
        ours.iter()
            .any(|id| id.contains(&format!("{}:", failing.display())))
    );
    assert!(
        ours.iter()
            .any(|id| id.contains(&format!("{}:", other.display())))
    );
}

/// The remote is `main`'s upstream's, whatever the checkout has checked out: a branch without an upstream changes
/// nothing (the lead's answer, 2026-12-24).
#[test]
fn the_default_branch_names_the_remote() {
    let world = World::checks();
    let failing = world.src("failing");
    world.git(&failing, &["checkout", "-q", "-b", "topic"]);
    assert!(of(&unpushed(&world), "failing").is_some());
    world.git(&failing, &["branch", "--unset-upstream", "main"]);
    assert!(of(&unpushed(&world), "failing").is_none());
}
