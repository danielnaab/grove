//! `grove inbox --cached`: a full read saves its inbox in grove's state; `--cached` prints that without reading,
//! with hidden items marked as they are now, and reads in full only when nothing is saved.

mod common;

use common::{World, run};
use serde_json::Value;

fn saved(world: &World) -> std::path::PathBuf {
    world.home.join(".local/state/grove/inbox.json")
}

fn find<'a>(json: &'a Value, kind: &str, title_start: &str) -> Option<&'a Value> {
    json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|i| i["kind"] == kind && i["title"].as_str().unwrap().starts_with(title_start))
}

/// The document without what only a cached print adds, and without the scratch marks' `at` (the time of marking).
fn comparable(mut json: Value) -> Value {
    json.as_object_mut().unwrap().remove("cached");
    for item in json["items"].as_array_mut().unwrap() {
        if item["hidden"]["how"] == "scratch" {
            item["hidden"]["at"] = Value::Null;
        }
    }
    json
}

#[test]
fn a_full_read_saves_and_cached_prints_it_without_reading() {
    let world = World::estate();
    assert!(!saved(&world).exists());
    let full = run(world.grove(&["inbox", "--all", "--json"]));
    assert_eq!(full.code, 10, "{}", full.stderr);
    assert!(saved(&world).exists(), "a full read saves the inbox");
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(saved(&world)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "the saved inbox is private");
    }

    let cached = run(world.grove(&["inbox", "--all", "--cached", "--json"]));
    assert_eq!(cached.code, full.code);
    let cached = cached.json();
    assert_eq!(cached["cached"], true);
    assert_eq!(full.json().get("cached"), None, "a full read has no `cached`");
    assert_eq!(comparable(cached.clone()), comparable(full.json()));

    // A new commit makes a new item; --cached does not see it (it reads nothing), a full read does.
    world.git(
        &world.src("alpha"),
        &["commit", "-q", "--allow-empty", "-m", "alpha: local only"],
    );
    let cached_again = run(world.grove(&["inbox", "--cached", "--json"])).json();
    assert!(find(&cached_again, "git.unpushed", "alpha").is_none());
    assert_eq!(cached_again["observed_at"], cached["observed_at"]);
    let fresh = run(world.grove(&["inbox", "--json"])).json();
    assert!(find(&fresh, "git.unpushed", "alpha").is_some(), "{fresh:#}");
    // ... and that read saved itself.
    let cached_now = run(world.grove(&["inbox", "--cached", "--json"])).json();
    assert!(find(&cached_now, "git.unpushed", "alpha").is_some());
}

#[test]
fn cached_reads_in_full_when_nothing_is_saved() {
    let world = World::estate();
    let out = run(world.grove(&["inbox", "--cached", "--json"]));
    assert_eq!(out.code, 10, "{}", out.stderr);
    let json = out.json();
    assert_eq!(json.get("cached"), None, "it read, so it is not cached");
    assert!(find(&json, "run.review", "beta:").is_some());
    assert!(saved(&world).exists());

    // A saved inbox from another host is not this host's.
    let mut elsewhere = world.grove(&["inbox", "--cached", "--json"]);
    elsewhere.env("GROVE_HOST", "elsewhere");
    let other = run(elsewhere).json();
    assert_eq!(other.get("cached"), None);
    assert_eq!(other["host"], "elsewhere");
}

#[test]
fn hiding_after_the_read_applies_to_the_cached_print_and_nothing_is_pruned() {
    let world = World::estate();
    let full = run(world.grove(&["inbox", "--json"])).json();
    let review = find(&full, "run.review", "beta:").unwrap().clone();
    let id = review["id"].as_str().unwrap();

    let out = run(world.grove(&["dismiss", id]));
    assert_eq!(out.code, 0, "{}", out.stderr);
    let state = world.home.join(".local/state/grove");
    let cached = run(world.grove(&["inbox", "--cached", "--json"])).json();
    assert_eq!(cached["cached"], true);
    assert!(find(&cached, "run.review", "beta:").is_none(), "dismissed");
    assert_eq!(cached["hidden"]["dismissed"], 1);
    let all = run(world.grove(&["inbox", "--cached", "--all", "--json"])).json();
    assert_eq!(
        find(&all, "run.review", "beta:").unwrap()["hidden"]["how"],
        "dismiss"
    );

    // An entry for an item the saved inbox does not have stays in hidden.json: the save may be older than it.
    let hidden_file = state.join("hidden.json");
    let mut hidden: Value = serde_json::from_str(&std::fs::read_to_string(&hidden_file).unwrap()).unwrap();
    hidden["items"]["git.dirty:testhost:/nowhere"] = serde_json::json!({
        "how": "dismiss", "rev": "000000000000", "until": null, "at": "2026-01-01T00:00:00Z"
    });
    std::fs::write(&hidden_file, hidden.to_string()).unwrap();
    run(world.grove(&["inbox", "--cached", "--json"]));
    let after: Value = serde_json::from_str(&std::fs::read_to_string(&hidden_file).unwrap()).unwrap();
    assert!(after["items"].get("git.dirty:testhost:/nowhere").is_some());

    // Unhiding applies too.
    let out = run(world.grove(&["unhide", id]));
    assert_eq!(out.code, 0, "{}", out.stderr);
    let cached = run(world.grove(&["inbox", "--cached", "--json"])).json();
    assert!(find(&cached, "run.review", "beta:").is_some());
}

#[test]
fn cached_keeps_the_exit_codes_the_address_and_the_human_view() {
    let world = World::estate();
    let full = run(world.grove(&["inbox"]));
    let cached = run(world.grove(&["inbox", "--cached"]));
    assert_eq!(cached.code, full.code);
    assert_eq!(cached.code, 10);
    let (full_lines, cached_lines): (Vec<&str>, Vec<&str>) =
        (full.stdout.lines().collect(), cached.stdout.lines().collect());
    assert_eq!(
        &cached_lines[..full_lines.len()],
        &full_lines[..],
        "{}",
        cached.stdout
    );
    assert!(
        cached_lines.last().unwrap().starts_with("saved ")
            && cached_lines
                .last()
                .unwrap()
                .ends_with(" ago (grove inbox reads it again)"),
        "{}",
        cached.stdout
    );

    let house_full = run(world.grove(&["inbox", "--housekeeping"]));
    let house_cached = run(world.grove(&["inbox", "--housekeeping", "--cached"]));
    assert!(
        house_cached.stdout.starts_with(&house_full.stdout),
        "{}",
        house_cached.stdout
    );

    let beta = run(world.grove(&["inbox", "beta", "--cached", "--json"])).json();
    assert_eq!(beta["cached"], true);
    let repos: Vec<&str> = beta["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["repo"].as_str())
        .collect();
    assert!(
        !repos.is_empty() && repos.iter().all(|r| r.ends_with("beta")),
        "{repos:?}"
    );
}
