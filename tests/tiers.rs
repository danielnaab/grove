//! The inbox's tiers (`docs/concepts/tiers.md`, `docs/concepts/inbox.md` §12): what needs you, listed in full; what
//! is for agents and the housekeeping, one line per repository; what is for another host, one line per host; old
//! worktrees folded into one cleanup item per repository; runs in scratch workspaces under a temporary directory
//! hidden by default.

mod common;
#[path = "support/fake_forge.rs"]
mod fake_forge;

use common::{World, run};
use fake_forge::{FakeForge, Override};
use serde_json::{Value, json};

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
        let expected = if item["where"] != "testhost" {
            "elsewhere"
        } else if kind.starts_with("git.") || kind == "pin.behind" {
            "housekeeping"
        } else if kind == "release.unreleased" {
            "agents"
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
    assert_eq!(json["summary"]["needs_you"], 6);
    assert_eq!(json["summary"]["agents"], 1);
    assert_eq!(json["summary"]["elsewhere"], 4);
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

/// Add a worktree of alpha at `~/src/worktrees/alpha/NAME` on a new branch NAME from `from`, with no upstream (as
/// `wt new` makes them).
fn worktree(world: &World, name: &str, from: &str) -> std::path::PathBuf {
    let path = world.home.join("src/worktrees/alpha").join(name);
    world.git(
        &world.src("alpha"),
        &[
            "worktree",
            "add",
            "-q",
            "--no-track",
            "-b",
            name,
            path.to_str().unwrap(),
            from,
        ],
    );
    path
}

/// A commit of the worktree's own.
fn commit_own(world: &World, path: &std::path::Path, name: &str) {
    let file = format!("{name}.txt");
    std::fs::write(path.join(&file), format!("{name}\n")).unwrap();
    world.git(path, &["add", &file]);
    world.git(path, &["commit", "-q", "-m", &format!("alpha: {name} work")]);
}

/// Push each branch to alpha's remote (setting no upstream), and merge it into the remote's `main` with a merge
/// commit, as a forge's merge button does, on top of the commit alpha has not fetched yet.
fn merge_on_remote(world: &World, branches: &[&str]) {
    let alpha = world.src("alpha");
    let seed = world.root.join("merge-alpha");
    for branch in branches {
        world.git(&alpha, &["push", "-q", "origin", branch]);
    }
    world.git(&world.root, &["clone", "-q", "remotes/alpha.git", "merge-alpha"]);
    for branch in branches {
        world.git(
            &seed,
            &[
                "merge",
                "-q",
                "--no-ff",
                "-m",
                &format!("Merge {branch}"),
                &format!("origin/{branch}"),
            ],
        );
    }
    world.git(&seed, &["push", "-q", "origin", "main"]);
}

/// Add worktrees of alpha: `done` (a commit of its own, merged by a merge commit; clean, so no item) and `wip`
/// (merged too, and dirty), and `fresh`, with a commit of its own (not merged); then fetch alpha, whose remote has
/// moved on, so all are behind.
fn alpha_worktrees(world: &World) -> std::path::PathBuf {
    for name in ["done", "wip", "fresh"] {
        let path = worktree(world, name, "main");
        commit_own(world, &path, name);
    }
    merge_on_remote(world, &["done", "wip"]);
    let trees = world.home.join("src/worktrees/alpha");
    std::fs::write(trees.join("wip/notes.txt"), "work in progress\n").unwrap();
    world.git(&world.src("alpha"), &["fetch", "-q", "origin"]);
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
    let behind = world.git(&done, &["rev-list", "--count", "HEAD..origin/main"]);
    assert_eq!(worktrees[0]["behind"], behind.trim().parse::<u64>().unwrap());

    // A landed branch with no upstream is not also unpushed: its commits are on the default branch.
    assert!(by_id(&json, &format!("git.unpushed:testhost:{}:done", done.display())).is_none());
    // The folded items keep their ids (grove show and grove do still find them), and say where they went.
    let wip_item = by_id(&json, &format!("git.dirty:testhost:{}", wip.display())).unwrap();
    assert_eq!(wip_item["folded_into"], cleanup_id.as_str());
    let shown = run(world.grove(&["show", wip_item["short"].as_str().unwrap(), "--json"]));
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

/// A landed worktree is old even when it has no item of its own: clean, with a commit of its own merged into the
/// default branch by a merge commit, and behind it, with an upstream (`pushed`) or without one (`landed`, as
/// homelab's nix-min-free was on 2026-12-16). Without an upstream it is not also unpushed: its commits are on the
/// remote's default branch, so there is nothing to push. Not old: a clean worktree with work of its own (`open`);
/// one with no commits of its own, made before the default branch moved on (`idle`: an agent may still be reading),
/// or level with it (`new`, just made).
#[test]
#[allow(clippy::too_many_lines)] // one world: each case, then what the inbox says of it
fn a_clean_landed_worktree_is_old_without_items_and_not_unpushed() {
    let world = World::build();
    let alpha = world.src("alpha");
    let landed = worktree(&world, "landed", "main");
    commit_own(&world, &landed, "landed");
    let pushed = worktree(&world, "pushed", "main");
    commit_own(&world, &pushed, "pushed");
    world.git(&pushed, &["push", "-q", "-u", "origin", "pushed"]);
    let open = worktree(&world, "open", "main");
    commit_own(&world, &open, "open");
    world.git(&open, &["push", "-q", "-u", "origin", "open"]);
    let idle = worktree(&world, "idle", "main");
    merge_on_remote(&world, &["landed", "pushed"]);
    world.git(&alpha, &["fetch", "-q", "origin"]);
    let new = worktree(&world, "new", "origin/main");
    let heads = || -> Vec<String> {
        [&landed, &pushed, &open, &idle, &new]
            .iter()
            .map(|p| world.git(p, &["rev-parse", "--symbolic-full-name", "HEAD", "HEAD"]))
            .collect()
    };
    let before = heads();

    let json = run(world.grove(&["inbox", "--json"])).json();
    let cleanup_id = format!("git.worktrees:testhost:{}", alpha.display());
    let cleanup = by_id(&json, &cleanup_id).unwrap_or_else(|| panic!("no cleanup item: {json:#}"));
    assert_eq!(cleanup["title"], "alpha: 2 old worktrees", "{cleanup:#}");
    assert_eq!(cleanup["tier"], "housekeeping");
    let steps: Vec<&str> = cleanup["next"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["manual"].as_str().unwrap())
        .collect();
    assert_eq!(
        steps,
        [
            format!("git -C {} worktree remove {}", alpha.display(), landed.display()),
            format!("git -C {} worktree remove {}", alpha.display(), pushed.display()),
        ]
    );
    let worktrees = cleanup["facts"]["worktrees"]["value"].as_array().unwrap();
    assert_eq!(worktrees[0]["branch"], "landed");
    assert_eq!(worktrees[0]["merged"], true);
    let behind = world.git(&landed, &["rev-list", "--count", "HEAD..origin/main"]);
    assert_eq!(worktrees[0]["behind"], behind.trim().parse::<u64>().unwrap());
    assert_eq!(worktrees[1]["branch"], "pushed");

    // No item about a landed worktree but the cleanup item: no "has no upstream", nothing folded.
    for path in [&landed, &pushed] {
        let path = path.display().to_string();
        let about: Vec<&Value> = items(&json)
            .iter()
            .filter(|i| i["id"].as_str().unwrap().contains(&path))
            .collect();
        assert!(about.is_empty(), "{about:#?}");
    }
    // Work of its own, no commits of its own, or just made: not old. `idle` and `new` have no upstream, so they
    // are still unpushed, each its own item.
    for path in [&open, &idle, &new] {
        assert!(!cleanup.to_string().contains(path.to_str().unwrap()), "{path:?}");
    }
    for (path, name) in [(&idle, "idle"), (&new, "new")] {
        let id = format!("git.unpushed:testhost:{}:{name}", path.display());
        let item = by_id(&json, &id).unwrap_or_else(|| panic!("no {id}"));
        assert!(item.get("folded_into").is_none_or(Value::is_null), "{item:#}");
    }

    let alpha_line = json["housekeeping"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["name"] == "alpha")
        .unwrap();
    assert_eq!(alpha_line["summary"], "2 old worktrees · 2 unpushed · 1 behind");

    // Read only: every worktree is still there, on the same HEAD.
    assert_eq!(before, heads());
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

// The agents tier (tiers note §2): who acts first on a pull request, from facts grove already reads, against the
// fake forges. alpha #4 is an agent's pull request with a real head in alpha's remote; each case changes what the
// forge says about it, refreshes, and reads its tier.

const CREDENTIAL: &str = "fixture-credential-0123456789";

struct TierWorld {
    world: World,
    forgejo: FakeForge,
    _github: FakeForge,
}

/// The plain world, plus wiki (whose #41 requests your review) and lib (GitHub, red CI on trunk), and forges in
/// grove.toml pointing at the fake forges.
fn tier_world() -> TierWorld {
    let world = World::build();
    let forgejo = FakeForge::start("forgejo", "token", CREDENTIAL, false);
    let github = FakeForge::start("github", "Bearer", CREDENTIAL, true);
    for (name, url, base) in [
        ("wiki", "ssh://git@platform-vm:2222/daniel/wiki.git", "main"),
        ("lib", "git@github.com:danielnaab/lib.git", "trunk"),
    ] {
        let dir = world.src(name);
        std::fs::create_dir_all(&dir).unwrap();
        world.git(&dir, &["init", "-q", "-b", "main"]);
        std::fs::write(dir.join("README"), format!("{name}\n")).unwrap();
        world.git(&dir, &["add", "README"]);
        world.git(&dir, &["commit", "-q", "-m", name]);
        world.git(&dir, &["remote", "add", "origin", url]);
        world.git(
            &dir,
            &["update-ref", &format!("refs/remotes/origin/{base}"), "HEAD"],
        );
        world.git(
            &dir,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                &format!("refs/remotes/origin/{base}"),
            ],
        );
    }
    world.stub("cred", &format!("#!/bin/sh\necho {CREDENTIAL}\n"));
    let ws = world.home.join(".workstation");
    let toml = ws.join("grove/grove.toml");
    world.git(&ws, &["checkout", "-q", "--", "grove/grove.toml"]);
    let mut text = std::fs::read_to_string(&toml).unwrap();
    let _ = std::fmt::Write::write_fmt(
        &mut text,
        format_args!(
            "\n[forges.forgejo]\nkind = \"forgejo\"\nurl = \"{}\"\nhosts = [\"git.example.org\", \"platform-vm\"]\n\
         owners = [\"daniel\"]\nskip = [\"@infra\"]\ncredential = [\"cred\"]\n\n\
         [forges.github]\nkind = \"github\"\nurl = \"{}\"\nhosts = [\"github.com\"]\nowners = [\"danielnaab\"]\n\
         credential = [\"cred\"]\n",
            forgejo.url(),
            github.url()
        ),
    );
    std::fs::write(&toml, text).unwrap();
    world.git(&ws, &["commit", "-q", "-am", "grove: forges"]);
    TierWorld {
        world,
        forgejo,
        _github: github,
    }
}

impl TierWorld {
    fn inbox(&self, args: &[&str]) -> common::Run {
        let out = run(self.world.grove(args));
        assert!(!out.stdout.contains(CREDENTIAL) && !out.stderr.contains(CREDENTIAL));
        out
    }

    /// Read the forges again past the cache, then the item.
    fn item(&self, id: &str) -> Value {
        self.inbox(&["forge", "--refresh"]);
        let json = self.inbox(&["inbox", "--json"]).json();
        by_id(&json, id)
            .unwrap_or_else(|| panic!("no {id} in {json:#}"))
            .clone()
    }

    fn tier(&self, id: &str) -> String {
        self.item(id)["tier"].as_str().unwrap().to_string()
    }

    /// The item's tier, and its `merge` fact's `merger` and `blocked_by` (null without one).
    fn merge(&self, id: &str) -> (String, Value, Value) {
        let item = self.item(id);
        let merge = &item["facts"]["merge"]["value"];
        (
            item["tier"].as_str().unwrap().to_string(),
            merge["merger"].clone(),
            merge["blocked_by"].clone(),
        )
    }

    fn id(&self, repo: &str) -> String {
        format!("pr:{}/daniel/{repo}", self.forgejo.host())
    }

    /// Make alpha #4's head a real commit on `branch` (changing `notes.md`, or `AGENTS.md` on a branch whose name
    /// says `authority`), pushed to alpha's remote and fetched;
    /// the forge's list of alpha's pull requests says `edit` of it.
    fn alpha4(&self, branch: &str, ci: &str, edit: impl Fn(&mut Value)) {
        let world = &self.world;
        let alpha = world.src("alpha");
        world.git(&alpha, &["fetch", "-q", "origin"]);
        if world.git(&alpha, &["branch", "--list", branch]).trim().is_empty() {
            world.git(&alpha, &["switch", "-q", "-c", branch, "origin/main"]);
            let file = if branch.contains("authority") {
                "AGENTS.md"
            } else {
                "notes.md"
            };
            std::fs::write(alpha.join(file), "an agent's change\n").unwrap();
            world.git(&alpha, &["add", file]);
            world.git(&alpha, &["commit", "-q", "-m", "an agent's change"]);
            world.git(&alpha, &["push", "-q", "origin", branch]);
            world.git(&alpha, &["switch", "-q", "main"]);
            world.git(&alpha, &["fetch", "-q", "origin"]);
        }
        let sha = world.git(&alpha, &["rev-parse", branch]).trim().to_string();
        let fixture: Value =
            serde_json::from_slice(&std::fs::read("tests/fixtures/forge/forgejo.json").unwrap()).unwrap();
        let mut pulls = fixture["/api/v1/repos/daniel/alpha/pulls?state=open&limit=50"]["body"].clone();
        let four = pulls
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|p| p["number"] == 4)
            .unwrap();
        four["head"]["sha"] = json!(sha);
        four["head"]["ref"] = json!(branch);
        four["head"]["label"] = json!(branch);
        edit(four);
        self.forgejo
            .put("/api/v1/repos/daniel/alpha/pulls?state=open&limit=50", &pulls);
        let status = if ci == "none" {
            json!({"sha": sha, "state": "", "statuses": null, "total_count": 0})
        } else {
            json!({"sha": sha, "state": ci, "statuses": [{"context": "check / test (pull_request)", "description": "",
                   "id": 0, "status": ci, "target_url": "https://git.example.org/daniel/alpha/actions/runs/22"}],
                   "total_count": 1})
        };
        self.forgejo.put(
            &format!("/api/v1/repos/daniel/alpha/commits/{sha}/status"),
            &status,
        );
    }

    /// alpha's remote `main` moves on, so a head made before is no longer a fast-forward of it.
    fn main_moves_on(&self) {
        let world = &self.world;
        let seed = world.root.join("seed-alpha");
        world.git(&world.root, &["clone", "-q", "remotes/alpha.git", "seed-alpha"]);
        std::fs::write(seed.join("other"), "moved on\n").unwrap();
        world.git(&seed, &["add", "other"]);
        world.git(&seed, &["commit", "-q", "-m", "main moves on"]);
        world.git(&seed, &["push", "-q", "origin", "main"]);
        world.git(&world.src("alpha"), &["fetch", "-q", "origin"]);
    }
}

/// Every row of §2.3's table, and `forge.ci` (§2.2).
#[test]
fn whose_next_step_a_pull_request_is_decides_its_tier() {
    let tw = tier_world();
    let four = tw.id("alpha#4");
    let no_edit = |_: &mut Value| {};

    // 1. review requested; 2. Daniel's own (head `readme`).
    assert_eq!(tw.tier(&tw.id("wiki#41")), "needs_you");
    assert_eq!(tw.tier(&tw.id("alpha#3")), "needs_you");
    // 3. an agent's draft; 4. CI pending or failing.
    tw.alpha4("agent/alpha-build", "success", |p| p["draft"] = json!(true));
    assert_eq!(tw.tier(&four), "agents", "draft");
    tw.alpha4("agent/alpha-build", "pending", no_edit);
    assert_eq!(tw.tier(&four), "agents", "CI pending");
    tw.alpha4("agent/alpha-build", "failure", no_edit);
    assert_eq!(tw.tier(&four), "agents", "CI failure");
    // 8. green, mergeable, and an agent may merge it (alpha's rule requires no approval and its merge whitelist
    // names the author).
    tw.alpha4("agent/alpha-build", "success", no_edit);
    assert_eq!(
        tw.merge(&four),
        ("agents".into(), json!("agent"), json!([])),
        "merger agent"
    );
    // 5. not mergeable: a rebase is the agent's.
    tw.alpha4("agent/alpha-build", "success", |p| p["mergeable"] = json!(false));
    assert_eq!(
        tw.merge(&four),
        ("agents".into(), json!("agent"), json!(["not mergeable"])),
        "not mergeable"
    );
    // 9. it touches an authority path: the merge is Daniel's.
    tw.alpha4("agent/alpha-authority", "success", no_edit);
    assert_eq!(
        tw.merge(&four),
        ("needs_you".into(), json!("you"), json!([])),
        "merger you"
    );
    // 10. no CI: grove cannot say an agent may merge it.
    tw.alpha4("agent/alpha-build", "none", no_edit);
    assert_eq!(
        tw.merge(&four),
        ("needs_you".into(), Value::Null, Value::Null),
        "CI none"
    );
    // 7. a release branch lands through its plan, even where an agent may merge; 6. unless it needs a rebase.
    tw.alpha4("agent/release-0.4.2", "success", no_edit);
    let item = tw.item(&four);
    assert_eq!(item["facts"]["merge"]["value"]["merger"], "agent");
    assert_eq!(item["facts"]["land"]["value"]["fast_forward"], true);
    assert_eq!(item["tier"], "needs_you", "release branch, fast-forward");
    tw.main_moves_on();
    let item = tw.item(&four);
    assert_eq!(item["facts"]["land"]["value"]["fast_forward"], false);
    assert_eq!(item["tier"], "agents", "release branch, not a fast-forward");

    // A red default branch is an agent's, on every repository.
    let json = tw.inbox(&["inbox", "--json"]).json();
    let reds: Vec<&Value> = items(&json).iter().filter(|i| i["kind"] == "forge.ci").collect();
    assert_eq!(reds.len(), 2, "{json:#}");
    assert!(reds.iter().all(|i| i["tier"] == "agents"), "{reds:#?}");
}

/// A repository that allows no merge commits: grove offers no merge, so an agent's green pull request is Daniel's to
/// merge in the browser, even where an agent may merge (tiers note §2.3).
#[test]
fn no_merge_commits_keeps_an_agents_pull_request_with_you() {
    let tw = tier_world();
    tw.forgejo.put(
        "/api/v1/repos/daniel/alpha",
        &json!({"allow_merge_commits": false, "allow_rebase": true, "allow_squash_merge": true,
                "default_branch": "main", "full_name": "daniel/alpha", "id": 7, "name": "alpha"}),
    );
    tw.alpha4("agent/alpha-build", "success", |_| {});
    assert_eq!(
        tw.merge(&tw.id("alpha#4")),
        (
            "needs_you".into(),
            json!("agent"),
            json!(["merge commits not allowed"])
        )
    );
}

/// Exit 11 when only items for agents are visible, 10 with a needs-you item, 3 over both; the lines, the summary
/// line and `--tier agents`.
#[test]
fn for_agents_exits_11_and_folds_one_line_per_repository() {
    let tw = tier_world();
    // beta: its red CI (for agents) and its own housekeeping, nothing that needs you.
    let out = tw.inbox(&["inbox", "beta"]);
    assert_eq!(out.code, 11, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stdout.starts_with(
            "for agents (grove inbox --tier agents lists them)\n  beta  1 red CI\n\n\
             housekeeping (grove inbox --tier housekeeping lists it)\n  beta  1 unpushed · 1 dirty\n\n\
             nothing needs you · for agents: 1 in 1 repository · housekeeping: 2 in 1 repository\n"
        ),
        "{}",
        out.stdout
    );
    let json = tw.inbox(&["inbox", "beta", "--json"]).json();
    assert_eq!(json["summary"]["agents"], 1);
    let line = &json["agents"][0];
    assert_eq!(line["name"], "beta");
    assert_eq!(line["repo"], format!("{}/daniel/beta", tw.forgejo.host()));
    assert_eq!(line["summary"], "1 red CI");
    assert_eq!(line["counts"], json!({"forge.ci": 1}));

    // --tier agents lists that tier in full; the exit stays the inbox's.
    let out = tw.inbox(&["inbox", "beta", "--tier", "agents"]);
    assert_eq!(out.code, 11);
    assert!(out.stdout.starts_with("beta  1 red CI\n"), "{}", out.stdout);
    assert!(
        out.stdout.contains("Open CI  ✗ beta main: CI failure"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("next: cd ~/src/beta && grove open . --ci"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("\n1 item for agents in 1 repository\n"),
        "{}",
        out.stdout
    );
    let json = tw.inbox(&["inbox", "--tier", "agents", "--json"]).json();
    assert_ne!(items(&json).len(), 0);
    assert!(items(&json).iter().all(|i| i["tier"] == "agents"), "{json:#}");

    // The whole inbox has items that need you: 10, and the agents' lines after them.
    let out = tw.inbox(&["inbox"]);
    assert_eq!(out.code, 10);
    assert!(
        out.stdout
            .contains("\nfor agents (grove inbox --tier agents lists them)\n"),
        "{}",
        out.stdout
    );
    let summary = out.stdout.lines().find(|l| l.contains(" need")).unwrap();
    assert!(summary.contains(" · for agents: "), "{summary}");

    // A source that could not be read wins over both.
    tw.forgejo.set("*", Override::Status(503));
    assert_eq!(tw.inbox(&["forge", "--refresh"]).code, 3);
    assert_eq!(tw.inbox(&["inbox", "beta"]).code, 3);
    assert_eq!(tw.inbox(&["inbox"]).code, 3);
}

/// Items for another host fold into one line per host and count toward no exit (tiers note §3); on that host the
/// same items are listed in full.
#[test]
fn another_hosts_items_fold_here_and_are_listed_in_full_there() {
    let world = World::estate();
    let json = run(world.grove(&["inbox", "--json"])).json();
    let mac: Vec<&Value> = items(&json).iter().filter(|i| i["where"] == "mac").collect();
    assert_eq!(mac.len(), 3, "{json:#}");
    assert!(mac.iter().all(|i| i["tier"] == "elsewhere"), "{mac:#?}");
    let lines = json["elsewhere"].as_array().unwrap();
    assert_eq!(lines[0]["host"], "mac");
    assert_eq!(lines[0]["summary"], "1 switch · 1 report · 1 doctor");
    assert!(lines[0].get("repo").is_none(), "{lines:#?}");
    assert_eq!(json["summary"]["elsewhere"], 4);

    let out = run(world.grove(&["inbox"]));
    assert!(
        out.stdout.contains(
            "elsewhere (grove inbox --tier elsewhere lists them)\n  mac      1 switch · 1 report · 1 doctor\n  \
             old-mac  1 report\n"
        ),
        "{}",
        out.stdout
    );
    assert!(!out.stdout.contains("not here: it runs on mac"), "{}", out.stdout);

    // Only another host's items, and housekeeping: nothing needs you here, exit 0.
    for item in items(&json) {
        if item["tier"] == "needs_you" || item["tier"] == "agents" {
            let out = run(world.grove(&["snooze", item["id"].as_str().unwrap(), "1d"]));
            assert_eq!(out.code, 0, "{}", out.stderr);
        }
    }
    let out = run(world.grove(&["inbox"]));
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(
        out.stdout.contains("nothing needs you · elsewhere: 4 on 2 hosts"),
        "{}",
        out.stdout
    );

    // --tier elsewhere lists them, by host; `grove show` says where.
    let out = run(world.grove(&["inbox", "--tier", "elsewhere"]));
    assert!(out.stdout.contains("not here: it runs on mac"), "{}", out.stdout);
    assert!(out.stdout.contains("\n4 items on 2 hosts"), "{}", out.stdout);
    let switch = mac.iter().find(|i| i["kind"] == "host.step").unwrap();
    let shown = run(world.grove(&["show", switch["short"].as_str().unwrap()]));
    assert!(shown.stdout.contains(" · on mac\n"), "{}", shown.stdout);

    // On mac, the same switch is its own: listed in full, as needs you. (Its report and doctor rows are mac's own
    // reads there, which this world's stubs do not make the same.)
    let ids = ["host:mac:switch:.workstation"];
    let mut cmd = world.grove(&["inbox", "--all", "--json"]);
    cmd.env("GROVE_HOST", "mac");
    let on_mac = run(cmd).json();
    for id in ids {
        let item = by_id(&on_mac, id).unwrap_or_else(|| panic!("no {id} on mac: {on_mac:#}"));
        assert_eq!(item["tier"], "needs_you", "{item:#}");
    }
}
