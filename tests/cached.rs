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

/// grove's inbox lock, taken by the test as another full read would hold it.
fn hold_lock(world: &World) -> HeldLock {
    let dir = world.home.join(".local/state/grove");
    std::fs::create_dir_all(&dir).unwrap();
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("inbox.lock"))
        .unwrap();
    rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive).expect("the lock is free");
    HeldLock(file)
}

/// The test's hold on the inbox lock, released explicitly when dropped. Closing the file alone is not enough: the lock
/// belongs to the open file description, and a child another test's thread is forking at that moment shares it until
/// it execs. So the lock outlived the close by that much, and a `grove inbox --no-wait` started right after could find
/// it held.
struct HeldLock(std::fs::File);

impl Drop for HeldLock {
    fn drop(&mut self) {
        rustix::fs::flock(&self.0, rustix::fs::FlockOperation::Unlock).expect("unlock");
    }
}

fn spawn(world: &World, args: &[&str]) -> std::process::Child {
    world
        .grove(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap()
}

/// The child is still running after a moment: it waits for the lock.
fn still_waiting(child: &mut std::process::Child) -> bool {
    std::thread::sleep(std::time::Duration::from_millis(700));
    child.try_wait().unwrap().is_none()
}

fn finish(child: std::process::Child) -> (i32, Value) {
    let out = child.wait_with_output().unwrap();
    let json = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("not JSON ({e}): {}", String::from_utf8_lossy(&out.stderr)));
    (out.status.code().unwrap(), json)
}

#[test]
fn a_full_read_releases_the_lock_and_no_wait_prints_the_saved_inbox_while_one_runs() {
    let world = World::estate();
    run(world.grove(&["inbox", "--json"]));
    drop(hold_lock(&world)); // free again after grove exited

    let lock = hold_lock(&world);
    let out = run(world.grove(&["inbox", "--no-wait", "--json"]));
    assert_eq!(out.code, 10, "{}", out.stderr);
    assert_eq!(
        out.json()["cached"],
        true,
        "another read is running: the saved inbox"
    );
    drop(lock);

    let out = run(world.grove(&["inbox", "--no-wait", "--json"]));
    assert_eq!(out.code, 10, "{}", out.stderr);
    assert_eq!(out.json().get("cached"), None, "no read is running: a full read");
}

#[test]
fn a_full_read_waits_for_the_one_running() {
    let world = World::estate();
    let lock = hold_lock(&world);
    let mut child = spawn(&world, &["inbox", "--json"]);
    assert!(still_waiting(&mut child), "it did not wait for the lock");
    drop(lock);
    let (code, json) = finish(child);
    assert_eq!(code, 10);
    assert_eq!(json.get("cached"), None);
}

#[test]
fn cached_with_nothing_saved_waits_for_the_running_read_and_prints_what_it_saved() {
    let world = World::estate();
    run(world.grove(&["inbox", "--json"]));
    let saved = saved(&world);
    let aside = world.root.join("inbox.json.aside");
    std::fs::rename(&saved, &aside).unwrap();

    let lock = hold_lock(&world);
    let mut child = spawn(&world, &["inbox", "--cached", "--json"]);
    assert!(still_waiting(&mut child), "it did not wait for the lock");
    // The running read saves, then lets go.
    std::fs::rename(&aside, &saved).unwrap();
    drop(lock);
    let (code, json) = finish(child);
    assert_eq!(code, 10);
    assert_eq!(
        json["cached"], true,
        "it printed what the read it waited for saved"
    );
}

#[test]
fn inside_a_pot_run_the_saved_inbox_is_neither_printed_nor_written() {
    // The saved inbox holds forge facts, and inside a pot run grove reads no forge cache (AGENTS.md); a read there,
    // with every forge fact unknown, must not replace it either.
    let world = World::estate();
    run(world.grove(&["inbox", "--json"]));
    let before = std::fs::read(saved(&world)).unwrap();
    for args in [
        &["inbox", "--cached", "--json"][..],
        &["inbox", "--no-wait", "--json"],
        &["inbox", "--json"],
    ] {
        let mut cmd = world.grove(args);
        cmd.env("POT_POLICY", "/nonexistent/policy.json");
        let out = run(cmd);
        assert_eq!(out.json().get("cached"), None, "{args:?}: a full read");
        assert_eq!(
            std::fs::read(saved(&world)).unwrap(),
            before,
            "{args:?}: the saved inbox is untouched"
        );
    }
}

#[test]
fn no_wait_with_nothing_saved_waits_for_the_running_read_and_prints_what_it_saved() {
    // Nothing to print instead of waiting: it waits, then prints what that read saved rather than read again.
    let world = World::estate();
    run(world.grove(&["inbox", "--json"]));
    let saved = saved(&world);
    let aside = world.root.join("inbox.json.aside");
    std::fs::rename(&saved, &aside).unwrap();

    let lock = hold_lock(&world);
    let mut child = spawn(&world, &["inbox", "--no-wait", "--json"]);
    assert!(still_waiting(&mut child), "it did not wait for the lock");
    std::fs::rename(&aside, &saved).unwrap();
    drop(lock);
    let (code, json) = finish(child);
    assert_eq!(code, 10);
    assert_eq!(
        json["cached"], true,
        "it printed what the read it waited for saved"
    );
}
