//! Snooze and dismiss beyond the transcripts: a changed rev brings an item back, an expired snooze ends, an ended
//! item's entry is pruned (but not when its source could not be read), and concurrent writers keep every entry.

mod common;

use common::{World, run};
use serde_json::Value;

fn inbox(world: &World, args: &[&str]) -> Value {
    let mut all = vec!["inbox", "--json"];
    all.extend_from_slice(args);
    run(world.grove(&all)).json()
}

fn item<'a>(json: &'a Value, kind: &str, title: &str) -> Option<&'a Value> {
    json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == kind && i["title"].as_str().unwrap().starts_with(title))
}

fn hidden_file(world: &World) -> Value {
    let text = std::fs::read_to_string(world.home.join(".local/state/grove/hidden.json"))
        .unwrap_or_else(|_| "{}".into());
    serde_json::from_str(&text).unwrap()
}

#[test]
fn a_dismissed_item_comes_back_when_its_rev_changes() {
    let world = World::estate();
    let unpushed = item(&inbox(&world, &[]), "git.unpushed", "beta:")
        .unwrap()
        .clone();
    let id = unpushed["id"].as_str().unwrap();
    let out = run(world.grove(&["dismiss", id]));
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(item(&inbox(&world, &[]), "git.unpushed", "beta:").is_none());
    let all = inbox(&world, &["--all"]);
    let hidden = item(&all, "git.unpushed", "beta:").unwrap();
    assert_eq!(hidden["hidden"]["how"], "dismiss");
    assert_eq!(hidden["hidden"]["until"], Value::Null);
    assert_eq!(all["hidden"]["dismissed"], 1);

    // A new commit on beta changes the branch's tip, so the item is new again.
    world.git(
        &world.src("beta"),
        &["commit", "-q", "--allow-empty", "-m", "beta: local 3"],
    );
    let after = inbox(&world, &[]);
    let back = item(&after, "git.unpushed", "beta:").expect("back in the inbox");
    assert_eq!(back["id"], unpushed["id"]);
    assert_ne!(back["rev"], unpushed["rev"]);
    assert_eq!(back["hidden"], Value::Null);
    assert!(hidden_file(&world)["items"].get(id).is_none());
}

#[test]
fn a_snooze_ends_at_its_time() {
    let world = World::estate();
    let review = item(&inbox(&world, &[]), "run.review", "beta:").unwrap().clone();
    let state = world.home.join(".local/state/grove");
    std::fs::create_dir_all(&state).unwrap();
    let entry = serde_json::json!({
        "hidden": 1,
        "items": { review["id"].as_str().unwrap(): {
            "how": "snooze", "rev": review["rev"], "until": "2026-01-01T00:00:00Z", "at": "2025-12-31T00:00:00Z"
        } }
    });
    std::fs::write(state.join("hidden.json"), entry.to_string()).unwrap();
    let json = inbox(&world, &[]);
    assert!(
        item(&json, "run.review", "beta:").is_some(),
        "expired snooze still hides it"
    );
    assert!(hidden_file(&world)["items"].as_object().unwrap().is_empty());
}

#[test]
fn an_ended_item_is_pruned_but_an_unreadable_source_keeps_its_entries() {
    let world = World::estate();
    let json = inbox(&world, &[]);
    let dirty = item(&json, "git.dirty", "beta:").unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(run(world.grove(&["dismiss", &dirty])).code, 0);
    assert_eq!(run(world.grove(&["dismiss", "40c7"])).code, 0);

    // pot fails: its items are unknown, not ended, so the review's entry stays.
    std::fs::remove_file(world.bin.join("pot")).unwrap();
    world.stub("pot", "#!/bin/sh\necho 'pot: broken' >&2\nexit 1\n");
    // beta's tree is committed: the dirty item ended (git read fine), so its entry goes.
    world.git(&world.src("beta"), &["add", "-A"]);
    world.git(&world.src("beta"), &["commit", "-q", "-m", "beta: everything"]);
    let out = run(world.grove(&["inbox", "--json"]));
    assert_eq!(out.code, 3);
    let items = hidden_file(&world)["items"].clone();
    assert!(items.get(&dirty).is_none(), "{items:#}");
    assert!(
        items.get("run:testhost:a1b2:2026-11-20T09:00:00").is_some(),
        "{items:#}"
    );
}

#[test]
fn concurrent_snoozes_keep_every_entry() {
    let world = World::estate();
    let json = inbox(&world, &[]);
    let ids: Vec<String> = json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_string())
        .collect();
    assert!(ids.len() >= 8);
    let children: Vec<_> = ids
        .iter()
        .map(|id| {
            let mut cmd = world.grove(&["snooze", id, "2d"]);
            cmd.stdout(std::process::Stdio::null());
            cmd.spawn().unwrap()
        })
        .collect();
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }
    let items = hidden_file(&world)["items"].clone();
    for id in &ids {
        assert_eq!(items[id]["how"], "snooze", "{id} lost: {items:#}");
    }
    assert!(!world.home.join(".local/state/grove/hidden.json.lock").exists());
}

#[test]
fn hiding_changes_no_repository() {
    let world = World::estate();
    let beta = world.src("beta");
    let before = world.git(&beta, &["status", "--porcelain=v2", "--branch"])
        + &world.git(&beta, &["rev-parse", "HEAD"]);
    let unpushed = item(&inbox(&world, &[]), "git.unpushed", "beta:").unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    for args in [
        ["snooze", &unpushed],
        ["dismiss", &unpushed],
        ["unhide", &unpushed],
    ] {
        assert_eq!(run(world.grove(&args)).code, 0, "{args:?}");
    }
    let after = world.git(&beta, &["status", "--porcelain=v2", "--branch"])
        + &world.git(&beta, &["rev-parse", "HEAD"]);
    assert_eq!(before, after);
}
