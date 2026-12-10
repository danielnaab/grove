//! The inbox's two tiers (`docs/concepts/inbox.md` §12): what needs you, listed in full, and housekeeping, one line
//! per repository; old worktrees folded into one cleanup item per repository; runs in scratch workspaces under a
//! temporary directory hidden by default.

mod common;

use common::{World, run};
use serde_json::Value;

fn items(json: &Value) -> &Vec<Value> {
    json["items"].as_array().expect("items")
}

fn by_id<'a>(json: &'a Value, id: &str) -> Option<&'a Value> {
    items(json).iter().find(|i| i["id"] == id)
}

#[test]
fn every_item_has_a_tier_and_housekeeping_is_one_entry_per_repository() {
    let world = World::estate();
    let json = run(world.grove(&["inbox", "--json"])).json();
    for item in items(&json) {
        let kind = item["kind"].as_str().unwrap();
        let expected = if kind.starts_with("git.") || kind == "pin.behind" {
            "housekeeping"
        } else {
            "needs_you"
        };
        assert_eq!(item["tier"], expected, "{item:#}");
    }
    let housekeeping = json["housekeeping"].as_array().expect("housekeeping");
    let names: Vec<&str> = housekeeping.iter().map(|h| h["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["app", "beta", "epsilon", "gamma"], "{housekeeping:#?}");
    let beta = &housekeeping[1];
    assert_eq!(beta["repo"], "git.example.org/daniel/beta");
    assert_eq!(beta["summary"], "1 unpushed · 1 dirty");
    assert_eq!(beta["items"].as_array().unwrap().len(), 2);
    assert_eq!(json["summary"]["needs_you"], 11);
    assert_eq!(json["summary"]["housekeeping"], 6);
}

#[test]
fn the_human_inbox_lists_what_needs_you_and_one_line_per_repository() {
    let world = World::estate();
    let out = run(world.grove(&["inbox"]));
    assert_eq!(out.code, 10);
    assert!(!out.stdout.contains(" Push "), "{}", out.stdout);
    assert!(out.stdout.contains("\nhousekeeping"), "{}", out.stdout);
    assert!(
        out.stdout.contains("  beta     1 unpushed · 1 dirty\n"),
        "{}",
        out.stdout
    );

    // --housekeeping lists that tier in full, and nothing else.
    let out = run(world.grove(&["inbox", "--housekeeping"]));
    assert_eq!(out.code, 10);
    assert!(out.stdout.contains(" Push "), "{}", out.stdout);
    assert!(
        out.stdout.contains("next: git -C ~/src/beta push"),
        "{}",
        out.stdout
    );
    assert!(!out.stdout.contains("Sign plan"), "{}", out.stdout);
    let json = run(world.grove(&["inbox", "--housekeeping", "--json"])).json();
    assert!(items(&json).iter().all(|i| i["tier"] == "housekeeping"));
    assert_eq!(items(&json).len(), 6);
}

/// Add worktrees of alpha: `done` (no commits of its own, so merged) and `wip` (merged too, and dirty), and
/// `fresh`, with a commit of its own (not merged); then fetch alpha, whose remote has moved on, so all are behind.
fn alpha_worktrees(world: &World) -> std::path::PathBuf {
    let alpha = world.src("alpha");
    let trees = world.home.join("src/worktrees/alpha");
    for name in ["done", "wip", "fresh"] {
        let path = trees.join(name);
        world.git(
            &alpha,
            &[
                "worktree",
                "add",
                "-q",
                "--no-track",
                "-b",
                name,
                path.to_str().unwrap(),
                "main",
            ],
        );
    }
    std::fs::write(trees.join("wip/notes.txt"), "work in progress\n").unwrap();
    std::fs::write(trees.join("fresh/new.txt"), "new\n").unwrap();
    world.git(&trees.join("fresh"), &["add", "new.txt"]);
    world.git(&trees.join("fresh"), &["commit", "-q", "-m", "alpha: fresh work"]);
    world.git(&alpha, &["fetch", "-q", "origin"]);
    trees
}

#[test]
fn merged_worktrees_fold_into_one_cleanup_item_per_repository() {
    let world = World::estate();
    let trees = alpha_worktrees(&world);
    let before: Vec<u8> = std::fs::read(world.src("alpha").join(".git/HEAD")).unwrap();
    let json = run(world.grove(&["inbox", "--json"])).json();
    let alpha = world.src("alpha");
    let cleanup_id = format!("git.worktrees:testhost:{}", alpha.display());
    let cleanup = by_id(&json, &cleanup_id).unwrap_or_else(|| panic!("no cleanup item: {json:#}"));
    assert_eq!(cleanup["kind"], "git.worktrees");
    assert_eq!(cleanup["tier"], "housekeeping");
    assert_eq!(cleanup["title"], "alpha: 2 old worktrees");
    // Deleting is the person's call: manual, never run by grove.
    assert_eq!(cleanup["class"], "manual");
    assert_eq!(cleanup["runs_here"], false);
    let steps: Vec<&str> = cleanup["next"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["manual"].as_str().unwrap())
        .collect();
    let done = trees.join("done");
    let wip = trees.join("wip");
    assert_eq!(
        steps,
        [
            format!("git -C {} worktree remove {}", alpha.display(), done.display()),
            format!(
                "git -C {} worktree remove {} (dirty: look first; git refuses to remove it)",
                alpha.display(),
                wip.display()
            ),
        ]
    );
    let worktrees = cleanup["facts"]["worktrees"]["value"].as_array().unwrap();
    assert_eq!(worktrees.len(), 2);
    assert_eq!(worktrees[0]["merged"], true);
    assert_eq!(worktrees[0]["behind"], 1);

    // The folded items keep their ids (grove show and grove do still find them), and say where they went.
    let done_item = by_id(&json, &format!("git.unpushed:testhost:{}:done", done.display())).unwrap();
    assert_eq!(done_item["folded_into"], cleanup_id.as_str());
    let shown = run(world.grove(&["show", done_item["short"].as_str().unwrap(), "--json"]));
    assert_eq!(shown.code, 0, "{}", shown.stderr);
    // A worktree with work of its own is not old: its items stay as they are.
    let fresh = by_id(
        &json,
        &format!("git.unpushed:testhost:{}:fresh", trees.join("fresh").display()),
    )
    .unwrap();
    assert!(fresh.get("folded_into").is_none(), "{fresh:#}");

    let alpha_line = json["housekeeping"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["name"] == "alpha")
        .unwrap();
    assert_eq!(alpha_line["summary"], "2 old worktrees · 1 unpushed · 1 behind");

    // Nothing was removed.
    assert!(done.exists() && wip.exists());
    assert_eq!(std::fs::read(alpha.join(".git/HEAD")).unwrap(), before);
}

#[test]
fn unmerged_work_never_folds_however_far_behind() {
    let world = World::estate();
    let trees = alpha_worktrees(&world);
    // Someone pushes 100 more commits to alpha's remote.
    let seed = world.root.join("seed-alpha");
    world.git(&world.root, &["clone", "-q", "remotes/alpha.git", "seed-alpha"]);
    for n in 0..100 {
        world.git(
            &seed,
            &["commit", "-q", "--allow-empty", "-m", &format!("alpha: {n}")],
        );
    }
    world.git(&seed, &["push", "-q", "origin", "main"]);
    world.git(&world.src("alpha"), &["fetch", "-q", "origin"]);

    let json = run(world.grove(&["inbox", "--json"])).json();
    let cleanup_id = format!("git.worktrees:testhost:{}", world.src("alpha").display());
    let cleanup = by_id(&json, &cleanup_id).unwrap();
    assert_eq!(cleanup["title"], "alpha: 2 old worktrees");
    let fresh = by_id(
        &json,
        &format!("git.unpushed:testhost:{}:fresh", trees.join("fresh").display()),
    )
    .unwrap();
    assert!(fresh.get("folded_into").is_none_or(Value::is_null), "{fresh}");
}

/// Exit 10 means an item that needs you is visible; housekeeping alone is 0.
#[test]
fn housekeeping_alone_exits_0() {
    // The plain world has no pot (no runs) and no forge: its items are all housekeeping.
    let world = World::build();
    let out = run(world.grove(&["inbox"]));
    assert!(
        out.stdout.contains("nothing needs you · housekeeping"),
        "{}",
        out.stdout
    );
    assert_eq!(out.code, 0, "{}", out.stdout);
    let out = run(world.grove(&["inbox", "--housekeeping"]));
    assert_eq!(out.code, 0, "{}", out.stdout);

    // An item that needs you makes it 10.
    let estate = World::estate();
    assert_eq!(run(estate.grove(&["inbox"])).code, 10);
}

/// Add runs/1 runs to the pot stub's output.
fn add_runs(world: &World, runs: &[Value]) {
    let path = world.root.join("stubs/runs.json");
    let mut doc: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    doc["runs"].as_array_mut().unwrap().extend(runs.iter().cloned());
    std::fs::write(&path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
}

fn scratch_run(id: &str, state: &str, path: &str, stop: &Value) -> Value {
    serde_json::json!({
        "version": 1, "id": id, "state": state, "context": "work", "mode": "in-place",
        "command": {"name": "agent", "kit": "root:agent@fixture", "instance": null, "typed": ["agent"]},
        "argv": ["agent"],
        "workspace": [{"id": format!("repo:{path}"), "path": path, "name": "nc"}],
        "invoker": "person", "detached": false, "pane": null, "via": null, "parent": null,
        "started": "2026-11-22T09:00:00", "ended": "2026-11-22T09:00:01", "exit": null, "lost": false,
        "stop": stop, "clone": null, "attention": [], "children": []
    })
}

#[test]
fn runs_in_a_scratch_workspace_under_a_temporary_directory_are_hidden_by_default() {
    let world = World::estate();
    let stop =
        serde_json::json!({"reason": "grant", "kits": [], "fix": "pot grant agent", "grantedSince": false});
    // A stop counts only while its checkout is there: this one is in the world's own temporary directory ($TMPDIR).
    let scratch = world.root.join("tmp/grove-fixture-scratch/nc");
    std::fs::create_dir_all(&scratch).unwrap();
    let grove = |args: &[&str]| {
        let mut cmd = world.grove(args);
        cmd.env("TMPDIR", world.root.join("tmp"));
        cmd
    };
    add_runs(
        &world,
        &[
            scratch_run("5970", "stopped", &scratch.display().to_string(), &stop),
            scratch_run(
                "6a6b",
                "review",
                "/var/tmp/grove-fixture-scratch/nc",
                &Value::Null,
            ),
        ],
    );
    let json = run(grove(&["inbox", "--json"])).json();
    assert!(
        !items(&json)
            .iter()
            .any(|i| i["title"].as_str().unwrap().starts_with("nc:")),
        "{json:#}"
    );
    assert_eq!(json["hidden"]["scratch"], 2);

    let all = run(grove(&["inbox", "--all", "--json"])).json();
    let scratch: Vec<&Value> = items(&all)
        .iter()
        .filter(|i| i["title"].as_str().unwrap().starts_with("nc:"))
        .collect();
    assert_eq!(scratch.len(), 2, "{all:#}");
    for item in scratch {
        assert_eq!(item["hidden"]["how"], "scratch");
        assert_eq!(item["tier"], "needs_you");
    }
    let out = run(grove(&["inbox", "--all"]));
    assert!(
        out.stdout
            .contains("hidden: a scratch workspace under a temporary directory, hidden by default"),
        "{}",
        out.stdout
    );

    // The estate's own runs (in ~/src, under no temporary directory) still show.
    assert!(items(&json).iter().any(|i| i["kind"] == "run.review"));
}
