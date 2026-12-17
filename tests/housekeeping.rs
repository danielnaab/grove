//! Housekeeping (`docs/concepts/tiers.md` §6): an old worktree with submodules is offered `git worktree remove
//! --force` only when every submodule is clean and its HEAD is on a remote or a tag, and otherwise says why not;
//! a worktree under a temporary directory, outside home, is hidden as scratch and not folded.

mod common;

use common::submodules::{self, Worktrees};
use common::{World, run};
use serde_json::Value;

fn items(json: &Value) -> &Vec<Value> {
    json["items"].as_array().expect("items")
}

fn by_id<'a>(json: &'a Value, id: &str) -> Option<&'a Value> {
    items(json).iter().find(|i| i["id"] == id)
}

/// `grove ARGS` with the world's own temporary directory as `$TMPDIR`.
fn grove(world: &World, args: &[&str]) -> std::process::Command {
    let mut cmd = world.grove(args);
    cmd.env("TMPDIR", world.root.join("tmp"));
    cmd
}

fn cleanup<'a>(json: &'a Value, trees: &Worktrees) -> &'a Value {
    let id = format!("git.worktrees:testhost:{}", trees.alpha.display());
    by_id(json, &id).unwrap_or_else(|| panic!("no cleanup item: {json:#}"))
}

/// Each old worktree's step and its `worktrees` entry (`submodules`, `force`), by worktree name.
fn entries(cleanup: &Value, trees: &Worktrees) -> std::collections::BTreeMap<String, (String, Value, Value)> {
    let steps = cleanup["next"].as_array().unwrap();
    let worktrees = cleanup["facts"]["worktrees"]["value"].as_array().unwrap();
    assert_eq!(steps.len(), worktrees.len());
    steps
        .iter()
        .zip(worktrees)
        .map(|(step, w)| {
            let path = std::path::PathBuf::from(w["path"].as_str().unwrap());
            let name = path.strip_prefix(&trees.dir).unwrap().display().to_string();
            let step = step["manual"].as_str().unwrap().to_string();
            (name, (step, w["submodules"].clone(), w["force"].clone()))
        })
        .collect()
}

#[test]
#[allow(clippy::too_many_lines)] // one table: each case, its step and its facts
fn old_worktrees_with_submodules_are_offered_force_only_when_nothing_would_be_lost() {
    let world = World::build();
    let trees = submodules::build(&world);
    let out = run(grove(&world, &["inbox", "--json"]));
    assert!([0, 3].contains(&out.code), "{}", out.stderr);
    let json = out.json();
    let cleanup = cleanup(&json, &trees);
    assert_eq!(cleanup["title"], "alpha: 22 old worktrees", "{cleanup:#}");
    assert_eq!(cleanup["class"], "manual");
    let entries = entries(cleanup, &trees);
    let alpha = trees.alpha.display();
    let (kit, inner) = (trees.sub, trees.inner);
    let step = |name: &str, why: &str| {
        let path = trees.path(name);
        if why.is_empty() {
            format!("git -C {alpha} worktree remove {}", path.display())
        } else {
            format!("git -C {alpha} worktree remove {} ({why})", path.display())
        }
    };
    // A commit some ref or reflog keeps, on no remote.
    let kept = |name: &str, git_dir: &str| {
        step(
            name,
            &format!(
                "submodule {git_dir} has commit {} on no remote (a branch, tag, other ref or reflog): push it or \
                 look first",
                &trees.local[name][..7]
            ),
        )
    };
    // `count` gitlinks, `git_dirs` git dirs that --force would delete.
    let facts = |count: usize, git_dirs: usize, unclean: &[&str], unpublished: &[&str]| {
        serde_json::json!({
            "count": count, "git_dirs": git_dirs, "unclean": unclean, "unpublished": unpublished
        })
    };
    let changes = format!("submodule {kit} has local changes: look first");
    let expected = [
        (
            "pub",
            format!(
                "git -C {alpha} worktree remove --force {} (2 submodules: each clean, every commit on a remote)",
                trees.path("pub").display()
            ),
            facts(2, 2, &[], &[]),
            true,
        ),
        // Only a submodule that was never initialized: no git dir, plain `worktree remove` works, so no --force.
        ("uninit", step("uninit", ""), facts(1, 0, &[], &[]), false),
        (
            "untracked",
            step("untracked", &changes),
            facts(2, 2, &[kit], &[]),
            false,
        ),
        (
            "modified",
            step("modified", &changes),
            facts(2, 2, &[kit], &[]),
            false,
        ),
        // A staged file in the submodule, and the worktree's own untracked file, named too.
        (
            "staged",
            step("staged", &format!("{changes}; the worktree is dirty too")),
            facts(2, 2, &[kit], &[]),
            false,
        ),
        // A nested submodule's untracked file makes its parent unclean too.
        (
            "nested",
            step("nested", &changes),
            facts(2, 2, &[kit, inner], &[]),
            false,
        ),
        (
            "unpushed",
            step(
                "unpushed",
                &format!(
                    "submodule {kit} HEAD {} is on no remote: push it or look first",
                    &trees.local["unpushed"][..7]
                ),
            ),
            facts(2, 2, &[], &[kit]),
            false,
        ),
        // HEAD is published, but a local branch is not: --force would delete it with the submodule's git dir.
        ("branch", kept("branch", kit), facts(2, 2, &[], &[kit]), false),
        // Deinitialized: no checkout, but the git dir (and its nested one) with the local branch is still there.
        ("deinit", kept("deinit", kit), facts(1, 2, &[], &[kit]), false),
        ("relative", kept("relative", kit), facts(1, 2, &[], &[kit]), false),
        // Under modules/ but no git dir grove can read (a failed clone): --force would delete it unchecked.
        (
            "partial",
            step(
                "partial",
                "modules/partial is not a git dir grove can read: look first",
            ),
            facts(2, 2, &[], &["modules/partial"]),
            false,
        ),
        // Deinitialized with nothing to lose: its git dirs (kit's and inner's) are read past the checkout git
        // records for them, which is gone.
        (
            "deinit-published",
            format!(
                "git -C {alpha} worktree remove --force {} (2 submodules: each clean, every commit on a remote)",
                trees.path("deinit-published").display()
            ),
            facts(1, 2, &[], &[]),
            true,
        ),
        (
            "stash",
            step("stash", &format!("submodule {kit} has a stash: look first")),
            facts(2, 2, &[], &[kit]),
            false,
        ),
        // Every submodule passes, but the worktree itself is dirty.
        (
            "dirty",
            step("dirty", "dirty: look first; git refuses to remove it"),
            facts(2, 2, &[], &[]),
            false,
        ),
        // A git dir no gitlink names: found by walking the admin dir's modules/, and kit's.
        (
            "orphan",
            kept("orphan", "ghost"),
            facts(2, 3, &[], &["ghost"]),
            false,
        ),
        (
            "nested-orphan",
            kept("nested-orphan", "patterns/kit/ghost"),
            facts(2, 3, &[], &["patterns/kit/ghost"]),
            false,
        ),
        // A tag in the submodule's git dir is deleted with it: only remote-tracking branches count.
        ("tag", kept("tag", kit), facts(2, 2, &[], &[kit]), false),
        // Reachable only from the HEAD reflog, from refs/notes, from refs/keep.
        ("reflog", kept("reflog", kit), facts(2, 2, &[], &[kit]), false),
        ("notes", kept("notes", kit), facts(2, 2, &[], &[kit]), false),
        ("keep", kept("keep", kit), facts(2, 2, &[], &[kit]), false),
        (
            "subworktree",
            step(
                "subworktree",
                &format!("submodule {kit} has worktrees of its own: look first"),
            ),
            facts(2, 2, &[], &[kit]),
            false,
        ),
        (
            "badhead",
            step(
                "badhead",
                &format!("submodule {kit} HEAD cannot be read: look first"),
            ),
            facts(1, 2, &[], &[kit]),
            false,
        ),
    ];
    assert_eq!(entries.len(), expected.len(), "{entries:#?}");
    let wrong: Vec<String> = expected
        .into_iter()
        .filter(|(name, step, submodules, force)| {
            entries[*name] != (step.clone(), submodules.clone(), Value::Bool(*force))
        })
        .map(|(name, step, submodules, force)| {
            format!(
                "{name}:\n  want {step}\n       {submodules} force {force}\n  got  {:?}",
                entries[name]
            )
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    // Nothing was removed.
    for name in entries.keys() {
        assert!(trees.path(name).exists());
    }
}

/// `rev` holds `force`: a worktree whose submodule check changes, with nothing else changed, is new.
#[test]
fn the_cleanup_item_is_new_when_force_changes() {
    let world = World::build();
    let trees = submodules::build(&world);
    let read = |world: &World| {
        let json = run(grove(world, &["inbox", "--json"])).json();
        let cleanup = cleanup(&json, &trees);
        (cleanup["rev"].clone(), entries(cleanup, &trees)["pub"].2.clone())
    };
    let (before, force) = read(&world);
    assert_eq!(force, true);
    // The submodule's commit is no longer on any remote-tracking branch: the tree is as it was.
    let sub = trees.path("pub").join(trees.sub);
    for r in world
        .git(&sub, &["for-each-ref", "--format=%(refname)", "refs/remotes"])
        .lines()
    {
        world.git(&sub, &["update-ref", "-d", r]);
    }
    let (after, force) = read(&world);
    assert_eq!(force, false);
    assert_ne!(after, before);
}

#[test]
fn a_worktree_without_submodules_keeps_its_plain_step() {
    let world = World::build();
    let trees = submodules::build(&world);
    // A worktree of alpha from before the submodule, with a commit of its own merged by a merge commit: landed.
    let plain = trees.dir.join("plain");
    world.git(
        &trees.alpha,
        &[
            "worktree",
            "add",
            "-q",
            "--no-track",
            "-b",
            "plain",
            plain.to_str().unwrap(),
            "main",
        ],
    );
    world.git(
        &plain,
        &["commit", "-q", "--allow-empty", "-m", "alpha: plain work"],
    );
    world.git(&trees.alpha, &["push", "-q", "origin", "plain"]);
    let seed = world.root.join("seed-alpha");
    world.git(&seed, &["fetch", "-q", "origin"]);
    world.git(
        &seed,
        &["merge", "-q", "--no-ff", "-m", "Merge plain", "origin/plain"],
    );
    world.git(&seed, &["push", "-q", "origin", "main"]);
    world.git(&trees.alpha, &["fetch", "-q", "origin"]);
    let json = run(grove(&world, &["inbox", "--json"])).json();
    let cleanup = cleanup(&json, &trees);
    let step = format!(
        "git -C {} worktree remove {}",
        trees.alpha.display(),
        plain.display()
    );
    assert!(
        cleanup["next"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["manual"] == step.as_str()),
        "{cleanup:#}"
    );
    let entry = cleanup["facts"]["worktrees"]["value"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["path"] == plain.display().to_string())
        .unwrap();
    assert_eq!(entry["submodules"]["count"], 0);
    assert_eq!(entry["force"], false);
}

#[test]
fn a_worktree_under_a_temporary_directory_is_hidden_as_scratch_and_not_folded() {
    let world = World::build();
    let trees = submodules::build(&world);
    let temporary = trees.temporary.display().to_string();
    let json = run(grove(&world, &["inbox", "--json"])).json();
    assert!(
        !items(&json)
            .iter()
            .any(|i| i["id"].as_str().unwrap().contains(&temporary)),
        "{json:#}"
    );
    assert_eq!(json["hidden"]["scratch"], 2, "{:#}", json["hidden"]);
    // Hidden, so no tier's line lists or counts them (tiers note §1, §6.2).
    for tier in ["housekeeping", "agents", "elsewhere"] {
        assert!(
            !json[tier].to_string().contains(&temporary),
            "{tier}: {:#}",
            json[tier]
        );
    }
    let counted: usize = json["housekeeping"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["items"].as_array().unwrap().len())
        .sum();
    assert_eq!(json["summary"]["housekeeping"], serde_json::json!(counted));
    // Not folded: the cleanup item names the old worktrees under home, not this one.
    let cleanup = cleanup(&json, &trees);
    assert_eq!(cleanup["title"], "alpha: 22 old worktrees");
    assert!(!cleanup.to_string().contains(&temporary));

    let all = run(grove(&world, &["inbox", "--all", "--json"])).json();
    let unpushed = by_id(&all, &format!("git.unpushed:testhost:{temporary}:vault-sync")).expect("unpushed");
    let dirty = by_id(&all, &format!("git.dirty:testhost:{temporary}")).expect("dirty");
    for item in [unpushed, dirty] {
        assert_eq!(item["hidden"]["how"], "scratch", "{item:#}");
        assert_eq!(item["tier"], "housekeeping");
        assert!(item.get("folded_into").is_none_or(Value::is_null), "{item:#}");
        assert_eq!(
            item["facts"]["checkout"]["value"],
            serde_json::json!({ "path": temporary, "main": false })
        );
    }

    // A worktree under home is no scratch, and its checkout fact says it is not the main checkout.
    // (Its branch has no upstream but landed, so it is not unpushed: its one item is the tree's.)
    let dirty = trees.path("dirty").display().to_string();
    assert!(by_id(&all, &format!("git.unpushed:testhost:{dirty}:dirty")).is_none());
    let item = by_id(&all, &format!("git.dirty:testhost:{dirty}")).expect("dirty");
    assert!(item.get("hidden").is_none_or(Value::is_null), "{item:#}");
    assert_eq!(
        item["facts"]["checkout"]["value"],
        serde_json::json!({ "path": dirty, "main": false })
    );
    // The main checkout's item says it is the main one.
    let alpha = trees.alpha.display().to_string();
    let behind = by_id(&all, &format!("git.behind:testhost:{alpha}:main")).expect("alpha behind");
    assert_eq!(
        behind["facts"]["checkout"]["value"],
        serde_json::json!({ "path": alpha, "main": true })
    );
}
