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
    assert_eq!(cleanup["title"], "alpha: 11 old worktrees", "{cleanup:#}");
    assert_eq!(cleanup["class"], "manual");
    let entries = entries(cleanup, &trees);
    let alpha = trees.alpha.display();
    let short = |name: &str| trees.local[name][..7].to_string();
    let (kit, inner) = (trees.sub, trees.inner);
    let step = |name: &str, why: &str| {
        let path = trees.path(name);
        if why.is_empty() {
            format!("git -C {alpha} worktree remove {}", path.display())
        } else {
            format!("git -C {alpha} worktree remove {} ({why})", path.display())
        }
    };
    let facts = |count: usize, unclean: &[&str], unpublished: &[&str]| serde_json::json!({ "count": count, "unclean": unclean, "unpublished": unpublished });
    let changes = format!("submodule {kit} has local changes: look first");
    let expected = [
        (
            "pub",
            format!(
                "git -C {alpha} worktree remove --force {} (2 submodules: each clean, its HEAD on a remote or a tag)",
                trees.path("pub").display()
            ),
            facts(2, &[], &[]),
            true,
        ),
        // Only a submodule that was never initialized: plain `worktree remove` works, so no --force.
        ("uninit", step("uninit", ""), facts(1, &[], &[]), false),
        (
            "untracked",
            step("untracked", &changes),
            facts(2, &[kit], &[]),
            false,
        ),
        (
            "modified",
            step("modified", &changes),
            facts(2, &[kit], &[]),
            false,
        ),
        // A staged file in the submodule, and the worktree's own untracked file, named too.
        (
            "staged",
            step("staged", &format!("{changes}; the worktree is dirty too")),
            facts(2, &[kit], &[]),
            false,
        ),
        // A nested submodule's untracked file makes its parent unclean too.
        (
            "nested",
            step("nested", &changes),
            facts(2, &[kit, inner], &[]),
            false,
        ),
        (
            "unpushed",
            step(
                "unpushed",
                &format!(
                    "submodule {kit} HEAD {} is on no remote or tag: push it or look first",
                    short("unpushed")
                ),
            ),
            facts(2, &[], &[kit]),
            false,
        ),
        // HEAD is published, but a local branch is not: --force would delete it with the submodule's git dir.
        (
            "branch",
            step(
                "branch",
                &format!(
                    "submodule {kit} has commit {} on a local branch and on no remote or tag: push it or look first",
                    short("branch")
                ),
            ),
            facts(2, &[], &[kit]),
            false,
        ),
        // Deinitialized: no checkout, but the git dir with the local branch is still there.
        (
            "deinit",
            step(
                "deinit",
                &format!(
                    "submodule {kit} has commit {} on a local branch and on no remote or tag: push it or look first",
                    short("deinit")
                ),
            ),
            facts(1, &[], &[kit]),
            false,
        ),
        (
            "stash",
            step("stash", &format!("submodule {kit} has a stash: look first")),
            facts(2, &[], &[kit]),
            false,
        ),
        // Every submodule passes, but the worktree itself is dirty.
        (
            "dirty",
            step("dirty", "dirty: look first; git refuses to remove it"),
            facts(2, &[], &[]),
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
    // A worktree of alpha from before the submodule: merged, behind, with an item.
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
    // Not folded: the cleanup item names the four old worktrees under home, not this one.
    let cleanup = cleanup(&json, &trees);
    assert_eq!(cleanup["title"], "alpha: 11 old worktrees");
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
    let pub_ = trees.path("pub").display().to_string();
    let item = by_id(&all, &format!("git.unpushed:testhost:{pub_}:pub")).expect("pub");
    assert!(item.get("hidden").is_none_or(Value::is_null), "{item:#}");
    assert_eq!(
        item["facts"]["checkout"]["value"],
        serde_json::json!({ "path": pub_, "main": false })
    );
    // The main checkout's item says it is the main one.
    let alpha = trees.alpha.display().to_string();
    let behind = by_id(&all, &format!("git.behind:testhost:{alpha}:main")).expect("alpha behind");
    assert_eq!(
        behind["facts"]["checkout"]["value"],
        serde_json::json!({ "path": alpha, "main": true })
    );
}
