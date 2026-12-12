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

#[test]
fn old_worktrees_with_submodules_are_offered_force_only_when_every_submodule_is_safe() {
    let world = World::build();
    let trees = submodules::build(&world);
    let out = run(grove(&world, &["inbox", "--json"]));
    assert!([0, 3].contains(&out.code), "{}", out.stderr);
    let json = out.json();
    let cleanup = cleanup(&json, &trees);
    assert_eq!(cleanup["title"], "alpha: 4 old worktrees", "{cleanup:#}");
    assert_eq!(cleanup["class"], "manual");
    let steps: Vec<&str> = cleanup["next"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["manual"].as_str().unwrap())
        .collect();
    let alpha = trees.alpha.display();
    let unpushed_head = world.git(
        &trees.path("unpushed").join(trees.sub),
        &["rev-parse", "--short=7", "HEAD"],
    );
    assert_eq!(
        steps,
        [
            format!(
                "git -C {alpha} worktree remove --force {} (1 submodule: each clean, its HEAD on a remote or a tag)",
                trees.path("pub").display()
            ),
            // An uninitialized submodule holds nothing to lose.
            format!(
                "git -C {alpha} worktree remove --force {} (1 submodule: each clean, its HEAD on a remote or a tag)",
                trees.path("uninit").display()
            ),
            format!(
                "git -C {alpha} worktree remove {} (submodule patterns/kit HEAD {} is on no remote or tag: push it \
                 or look first)",
                trees.path("unpushed").display(),
                unpushed_head.trim()
            ),
            format!(
                "git -C {alpha} worktree remove {} (submodule patterns/kit has local changes: look first)",
                trees.path("untracked").display()
            ),
        ]
    );

    let worktrees = cleanup["facts"]["worktrees"]["value"].as_array().unwrap();
    let facts: Vec<(&str, &Value, &Value)> = worktrees
        .iter()
        .map(|w| (w["path"].as_str().unwrap(), &w["submodules"], &w["force"]))
        .collect();
    let sub = |unclean: &[&str], unpublished: &[&str]| serde_json::json!({ "count": 1, "unclean": unclean, "unpublished": unpublished });
    assert_eq!(facts[0].1, &sub(&[], &[]));
    assert_eq!(facts[0].2, true);
    assert_eq!(facts[1].1, &sub(&[], &[]));
    assert_eq!(facts[1].2, true);
    assert_eq!(facts[2].1, &sub(&[], &["patterns/kit"]));
    assert_eq!(facts[2].2, false);
    assert_eq!(facts[3].1, &sub(&["patterns/kit"], &[]));
    assert_eq!(facts[3].2, false);

    // Nothing was removed.
    for name in ["pub", "uninit", "unpushed", "untracked"] {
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
        (
            cleanup["rev"].clone(),
            cleanup["facts"]["worktrees"]["value"][0]["force"].clone(),
        )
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
    assert_eq!(cleanup["title"], "alpha: 4 old worktrees");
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
