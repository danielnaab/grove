//! pot runners' published status (`pot-runner-status/1`) beyond the transcript (`runner.md`): the item's JSON, a
//! stale, missing or foreign status, a repository with no checkout here, the item's end, and that reading it changes
//! no repository.

mod common;

use std::fmt::Write;

use common::{World, run};
use serde_json::Value;

fn inbox(world: &World) -> (i32, Value) {
    let out = run(world.grove(&["inbox", "--json", "--all"]));
    (out.code, serde_json::from_str(&out.stdout).expect("inbox JSON"))
}

fn runner_items(json: &Value) -> Vec<&Value> {
    json["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "runner.stopped")
        .collect()
}

fn by_id<'a>(json: &'a Value, id: &str) -> Option<&'a Value> {
    runner_items(json).into_iter().find(|i| i["id"] == id)
}

const ID: &str = "runner:testhost:pot-runner:git.example.org/daniel/meetings";

fn status_file(world: &World, name: &str) -> std::path::PathBuf {
    world.root.join("runner").join(format!("{name}.json"))
}

/// Rewrite a runner's status file with `edit` applied to its JSON.
fn edit_status(world: &World, name: &str, edit: impl FnOnce(&mut Value)) {
    let path = status_file(world, name);
    let mut json: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    edit(&mut json);
    std::fs::write(&path, serde_json::to_string_pretty(&json).unwrap()).unwrap();
}

#[test]
fn a_grant_stop_is_a_sign_item_built_from_grove_s_own_reads() {
    let world = World::runner();
    let (code, json) = inbox(&world);
    assert_eq!(code, 10);
    assert_eq!(json["sources"]["runner"]["state"], "ok");
    let item = by_id(&json, ID).expect("the pot-runner item");
    assert_eq!(item["verb"], "Grant");
    assert_eq!(item["group"], "runs");
    assert_eq!(item["tier"], "needs_you");
    assert_eq!(item["class"], "sign");
    assert_eq!(item["where"], "testhost");
    assert_eq!(item["runs_here"], true);
    assert_eq!(item["repo"], "git.example.org/daniel/meetings");
    let head = world.git(&world.src("meetings"), &["rev-parse", "HEAD"]);
    let checkout = world.src("meetings").display().to_string();
    assert_eq!(
        item["next"],
        serde_json::json!([{
            "argv": ["pot-runner-grant", "grant", "meetings", "--from", checkout, "--commit", head.trim()],
            "cwd": world.home.display().to_string(),
            "class": "sign",
        }])
    );
    assert_eq!(item["alternatives"][0]["key"], "status");
    assert_eq!(
        item["alternatives"][0]["next"][0]["argv"],
        serde_json::json!(["pot-runner-grant", "status"])
    );
    assert_eq!(item["alternatives"][0]["class"], "read");
    assert_eq!(item["facts"]["commit"]["value"], head.trim());
    assert_eq!(item["facts"]["granted_since"]["value"], false);
    assert_eq!(item["facts"]["runner"]["value"]["name"], "pot-runner");
    // granted since: no item from that runner
    assert!(
        runner_items(&json)
            .iter()
            .all(|i| !i["id"].as_str().unwrap().contains(":granted:"))
    );
    // another host's status: shown, never run here
    let remote = by_id(&json, "runner:platform-vm:remote:git.example.org/daniel/meetings").unwrap();
    assert_eq!(remote["runs_here"], false);
    assert_eq!(json["summary"]["elsewhere"], 1);
}

#[test]
fn a_new_commit_is_the_same_item() {
    let world = World::runner();
    let (_, before) = inbox(&world);
    world.git(
        &world.src("meetings"),
        &["commit", "-q", "--allow-empty", "-m", "meetings: synthesis"],
    );
    let (_, after) = inbox(&world);
    let (before, after) = (by_id(&before, ID).unwrap(), by_id(&after, ID).unwrap());
    assert_eq!(before["rev"], after["rev"]);
    assert_ne!(
        before["facts"]["commit"]["value"],
        after["facts"]["commit"]["value"]
    );
}

#[test]
fn the_item_ends_when_granted_since_or_a_newer_run_is_not_stopped() {
    let world = World::runner();
    edit_status(&world, "pot-runner", |s| {
        s["repos"][0]["stop"]["granted_since"] = true.into();
    });
    assert!(by_id(&inbox(&world).1, ID).is_none());
    edit_status(&world, "pot-runner", |s| {
        s["repos"][0]["newest"] =
            serde_json::json!({ "run": "9e01", "state": "running", "started": "2026-12-09T15:00:03" });
        s["repos"][0]["stop"] = Value::Null;
    });
    assert!(by_id(&inbox(&world).1, ID).is_none());
}

#[test]
fn a_stale_missing_or_foreign_status_is_unknown() {
    let world = World::runner();
    edit_status(&world, "pot-runner", |s| {
        s["observed_at"] = "2026-12-09T15:05:00Z".into();
    });
    let (code, json) = inbox(&world);
    assert_eq!(code, 3);
    assert_eq!(json["sources"]["runner"]["state"], "failed");
    let detail = json["sources"]["runner"]["detail"].as_str().unwrap();
    assert!(detail.starts_with("pot-runner ("), "{detail}");
    assert!(detail.contains("stale: observed "), "{detail}");
    assert!(by_id(&json, ID).is_none(), "no items from a stale status");
    // the other runners still give theirs
    assert_ne!(runner_items(&json).len(), 0);
    let text = run(world.grove(&["inbox"]));
    assert_eq!(text.code, 3);
    assert!(text.stdout.contains("? runner: pot-runner ("), "{}", text.stdout);

    std::fs::remove_file(status_file(&world, "pot-runner")).unwrap();
    let detail = inbox(&world).1["sources"]["runner"]["detail"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(detail.contains("no status file"), "{detail}");

    std::fs::write(status_file(&world, "pot-runner"), r#"{"schema": "runs/2"}"#).unwrap();
    let detail = inbox(&world).1["sources"]["runner"]["detail"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(detail.contains("not pot-runner-status/1"), "{detail}");
}

#[test]
fn without_a_checkout_here_the_step_says_so() {
    let world = World::runner();
    edit_status(&world, "pot-runner", |s| {
        s["repos"][0]["url"] = "http://10.0.0.5:9001/daniel/elsewhere".into();
    });
    let (_, json) = inbox(&world);
    let item = by_id(
        &json,
        "runner:testhost:pot-runner:git.example.org/daniel/elsewhere",
    )
    .unwrap();
    assert_eq!(item["class"], "manual");
    assert_eq!(
        item["next"][0]["manual"],
        "clone or pull git.example.org/daniel/elsewhere here first"
    );
}

#[test]
fn reading_runners_changes_no_repository() {
    let world = World::runner();
    let checkout = world.src("meetings");
    let print = |world: &World| {
        let mut print = world.git(&checkout, &["rev-parse", "HEAD"]);
        print += &world.git(&checkout, &["for-each-ref"]);
        print += &world.git(&checkout, &["status", "--porcelain=v1", "--ignored"]);
        let index = world.git(
            &checkout,
            &["rev-parse", "--path-format=absolute", "--git-path", "index"],
        );
        write!(print, "{:?}", std::fs::read(index.trim()).unwrap()).unwrap();
        print
    };
    let before = print(&world);
    for args in [&["inbox"][..], &["inbox", "--json"], &["show", ID], &["do", ID]] {
        let out = run(world.grove(args));
        assert!([0, 3, 10].contains(&out.code), "grove {args:?}: {}", out.stderr);
    }
    assert_eq!(print(&world), before);
}
