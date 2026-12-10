//! `grove inbox` and `grove show` beyond the transcripts: stable handles, items that end, sources that fail or
//! are absent, inside a pot run, and the read-only guarantee over the estate.

mod common;

use common::{World, run};
use serde_json::Value;

fn items(json: &Value) -> &Vec<Value> {
    json["items"].as_array().expect("items")
}

fn find<'a>(json: &'a Value, kind: &str, title_start: &str) -> &'a Value {
    items(json)
        .iter()
        .find(|i| i["kind"] == kind && i["title"].as_str().unwrap().starts_with(title_start))
        .unwrap_or_else(|| panic!("no {kind} item {title_start}: {json:#}"))
}

#[test]
fn ids_and_handles_are_stable_and_unique() {
    let world = World::estate();
    let first = run(world.grove(&["inbox", "--json"])).json();
    let second = run(world.grove(&["inbox", "--json"])).json();
    let keys = |j: &Value| {
        items(j)
            .iter()
            .map(|i| (i["id"].clone(), i["short"].clone(), i["rev"].clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(&first), keys(&second));
    let mut shorts: Vec<_> = items(&first)
        .iter()
        .map(|i| i["short"].as_str().unwrap())
        .collect();
    shorts.sort_unstable();
    shorts.dedup();
    assert_eq!(shorts.len(), items(&first).len());

    // Every handle finds its own item.
    for item in items(&first) {
        let short = item["short"].as_str().unwrap();
        let shown = run(world.grove(&["show", short, "--json"]));
        assert_eq!(shown.code, 0, "{}", shown.stderr);
        assert_eq!(shown.json()["item"]["id"], item["id"]);
    }
}

#[test]
fn an_item_ends_when_its_facts_change_and_its_rev_follows_them() {
    let world = World::estate();
    let before = run(world.grove(&["inbox", "--json"])).json();
    let unpushed = find(&before, "git.unpushed", "beta:").clone();
    let dirty = find(&before, "git.dirty", "beta:").clone();

    // A new commit keeps the unpushed item (same id) with a new rev; committing everything ends the dirty item.
    world.git(&world.src("beta"), &["add", "-A"]);
    world.git(&world.src("beta"), &["commit", "-q", "-m", "beta: local 3"]);
    let after = run(world.grove(&["inbox", "--json"])).json();
    let again = find(&after, "git.unpushed", "beta:");
    assert_eq!(again["id"], unpushed["id"]);
    assert_eq!(again["short"], unpushed["short"]);
    assert_ne!(again["rev"], unpushed["rev"]);
    assert!(items(&after).iter().all(|i| i["id"] != dirty["id"]));

    let gone = run(world.grove(&["show", dirty["id"].as_str().unwrap()]));
    assert_eq!(gone.code, 1);
    assert!(gone.stderr.contains("it may have ended"), "{}", gone.stderr);
}

#[test]
fn a_failing_pot_is_partial_and_an_absent_one_is_not() {
    let world = World::estate();
    world.stub(
        "pot",
        "#!/bin/sh\necho 'pot: state directory unreadable' >&2\nexit 1\n",
    );
    let out = run(world.grove(&["inbox"]));
    assert_eq!(out.code, 3, "{}", out.stdout);
    assert!(out.stdout.contains("? runs: pot runs failed"), "{}", out.stdout);
    assert!(!out.stdout.contains("run.review"));
    let json = run(world.grove(&["inbox", "--json"])).json();
    assert_eq!(json["sources"]["pot"]["state"], "failed");

    // The plain world has no pot and no tuteur: their items are missing, said once, and that is not partial.
    let plain = World::build();
    let out = run(plain.grove(&["inbox"]));
    // Not partial (3); and its items are housekeeping only, so 0, not 10.
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(
        out.stdout.contains("? runs: pot not found on PATH"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("? pins: tuteur not found on PATH"),
        "{}",
        out.stdout
    );
}

#[test]
fn nothing_needs_you_exits_0() {
    let world = World::build();
    // Only alpha (clean and even) and delta (local only) are left to scan.
    let toml = "version = 1\n\n[discover]\nscan = [\"~/src/alpha\", \"~/src/delta\"]\n";
    let ws = world.home.join(".workstation");
    std::fs::write(ws.join("grove/grove.toml"), toml).unwrap();
    world.git(&ws, &["commit", "-q", "-am", "grove: only alpha and delta"]);
    let out = run(world.grove(&["inbox"]));
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert!(out.stdout.starts_with("nothing needs you\n"), "{}", out.stdout);
}

#[test]
fn inside_a_pot_run_nothing_may_run() {
    let world = World::estate();
    let mut cmd = world.grove(&["inbox", "--json"]);
    cmd.env("POT_POLICY", "/nonexistent/policy.json");
    let json = run(cmd).json();
    for item in items(&json) {
        if item["next"].as_array().unwrap().is_empty() {
            continue;
        }
        assert_eq!(item["runs_here"], false, "{item:#}");
        assert!(item["why_not"].as_str().unwrap().contains("inside a pot run"));
    }
    assert_eq!(json["summary"]["runs_here"], 0);
}

#[test]
fn the_estate_does_not_change() {
    let world = World::estate();
    let repos: Vec<_> = ["alpha", "beta", "gamma", "kit", "app", "worktrees/gamma/feature"]
        .iter()
        .map(|r| world.src(r))
        .collect();
    let state = |dir: &std::path::Path| {
        [
            world.git(dir, &["rev-parse", "HEAD"]),
            world.git(dir, &["for-each-ref"]),
            world.git(
                dir,
                &["status", "--porcelain=v2", "--branch", "--untracked-files=all"],
            ),
            std::fs::read(world.git(dir, &["rev-parse", "--git-dir"]).trim().to_string() + "/index")
                .map(|b| b.len().to_string())
                .unwrap_or_default(),
        ]
        .join("\n")
    };
    let before: Vec<_> = repos.iter().map(|r| state(r)).collect();
    for args in [
        &["inbox"][..],
        &["inbox", "--json"],
        &["show", "40c7"],
        &["show", "541a", "--json"],
    ] {
        let out = run(world.grove(args));
        assert!(
            [0, 10].contains(&out.code),
            "grove {args:?}: {}{}",
            out.stdout,
            out.stderr
        );
    }
    let after: Vec<_> = repos.iter().map(|r| state(r)).collect();
    assert_eq!(before, after);
}

#[test]
fn host_items_name_their_host_and_keep_their_ids_on_any_host() {
    let world = World::estate();
    let json = run(world.grove(&["inbox", "--json"])).json();
    let switch = find(&json, "host.step", "mac:");
    assert_eq!(switch["id"], "host:mac:switch:.workstation");
    assert_eq!(switch["where"], "mac");
    assert_eq!(switch["runs_here"], false);
    assert_eq!(switch["class"], "host");
    let here = find(&json, "host.step", "testhost:");
    assert_eq!(here["runs_here"], true);
    let report = find(&json, "host.report", "old-mac:");
    assert_eq!(report["id"], "report:old-mac");

    // Another host sees the same ids and handles for mac's and old-mac's items.
    let mut cmd = world.grove(&["inbox", "--json"]);
    cmd.env("GROVE_HOST", "elsewhere");
    let there = run(cmd).json();
    for id in ["host:mac:switch:.workstation", "report:old-mac", "report:mac"] {
        let a = items(&json).iter().find(|i| i["id"] == id).unwrap();
        let b = items(&there).iter().find(|i| i["id"] == id).unwrap();
        assert_eq!(a["short"], b["short"], "{id}");
        assert_eq!(a["rev"], b["rev"], "{id}");
    }
}

/// pot doctor's marked rows on this host are `pot.doctor` items, manual. A binding with no file (an ssh agent) is
/// a fact about the shell grove ran pot doctor from, so its item says so and asks for a check in the person's own
/// shell (pot review finding 16). When the row is no longer marked, the item ends.
#[test]
fn pot_doctor_marks_are_manual_items_and_a_shell_only_mark_says_so() {
    let world = World::estate();
    let doctor = world.root.join("stubs/doctor.json");
    let mut off: Value = serde_json::from_str(
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contracts/doctor-1/off.json"),
        )
        .unwrap(),
    )
    .unwrap();
    off["bindings"].as_array_mut().unwrap().push(serde_json::json!({
        "capability": "git.fetch", "selector": "forge", "via": "agent", "file": null, "present": null,
        "mode": null, "fix": null, "text": "git.fetch forge: ssh agent (SSH_AUTH_SOCK unset: fetches fail)",
        "marked": true
    }));
    std::fs::write(&doctor, off.to_string()).unwrap();
    std::fs::remove_file(world.bin.join("pot")).unwrap();
    world.stub(
        "pot",
        &format!(
            "#!/bin/sh\ncase \"$1\" in doctor) exec {cat} {doctor} ;; esac\nexec {pot} \"$@\"\n",
            cat = common::which("cat").display(),
            doctor = doctor.display(),
            pot = world.root.join("stubs/pot").display()
        ),
    );

    let json = run(world.grove(&["inbox", "--json"])).json();
    let missing = find(
        &json,
        "pot.doctor",
        "testhost: pot doctor marks credential api.missing.example",
    );
    assert_eq!(
        missing["id"],
        "doctor:testhost:bindings/credential/api.missing.example"
    );
    assert_eq!(missing["class"], "manual");
    assert_eq!(missing["where"], "testhost");
    assert_eq!(
        missing["next"],
        serde_json::json!([{ "manual": "make-token, saved with mode 600" }])
    );
    let agent = find(&json, "pot.doctor", "testhost: pot doctor marks git.fetch forge");
    assert!(
        agent["title"]
            .as_str()
            .unwrap()
            .ends_with("in the shell grove ran it from"),
        "{agent:#}"
    );
    assert_eq!(agent["class"], "manual");
    assert_eq!(agent["facts"]["check"]["value"]["shell"], true);
    assert!(
        agent["next"][0]["manual"]
            .as_str()
            .unwrap()
            .starts_with("run pot doctor in your own shell"),
        "{agent:#}"
    );

    // Nothing marked: the items end.
    std::fs::write(
        &doctor,
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/contracts/doctor-1/on.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let json = run(world.grove(&["inbox", "--json"])).json();
    assert!(
        !items(&json)
            .iter()
            .any(|i| i["kind"] == "pot.doctor" && i["where"] == "testhost"),
        "{json:#}"
    );
}

// Every fact's observed_at is the invocation's time, which may differ by a second between the two runs.
fn mask(json: Value) -> Value {
    match json {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| {
                    if k == "observed_at" {
                        (k, Value::Null)
                    } else {
                        (k, mask(v))
                    }
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(mask).collect()),
        other => other,
    }
}

/// `grove` with no command and no terminal is `grove inbox` (inbox note §7): the same output, exit code and JSON
/// (`"command": "inbox"`), in the estate, from either build.
#[test]
fn grove_alone_without_a_terminal_is_grove_inbox() {
    let world = World::estate();
    let inbox = run(world.grove(&["inbox"]));
    let alone = run(world.grove(&[]));
    assert_eq!(alone.code, inbox.code);
    assert_eq!(alone.code, 10);
    assert_eq!(alone.stdout, inbox.stdout);
    assert_eq!(alone.stderr, inbox.stderr);
    let inbox = run(world.grove(&["inbox", "--json"]));
    let alone = run(world.grove(&["--json"]));
    assert_eq!(alone.code, inbox.code);
    assert_eq!(alone.json()["command"], "inbox");
    assert_eq!(mask(alone.json()), mask(inbox.json()));
}

#[test]
fn a_stop_in_a_removed_checkout_ends() {
    let world = World::estate();
    let id = "stop:testhost:repo:git.example.org/daniel/alpha";
    let stop = |json: &Value| items(json).iter().find(|i| i["id"] == id).cloned();
    assert!(stop(&run(world.grove(&["inbox", "--json"])).json()).is_some());

    // A newer stop of alpha, in a worktree of it that was removed since (`wt rm`): pot still lists the run.
    let runs_file = world.root.join("stubs/runs.json");
    let mut runs: Value = serde_json::from_str(&std::fs::read_to_string(&runs_file).unwrap()).unwrap();
    let list = runs["runs"].as_array_mut().unwrap();
    let mut newer = list.iter().find(|r| r["id"] == "e5f6").unwrap().clone();
    let gone = world.home.join("src/worktrees/alpha/agent-x");
    newer["id"] = "9f9f".into();
    newer["started"] = "2026-11-22T08:00:00".into();
    newer["ended"] = "2026-11-22T08:00:01".into();
    newer["workspace"][0]["path"] = gone.display().to_string().into();
    list.push(newer);
    std::fs::write(&runs_file, runs.to_string()).unwrap();

    // Nothing is left to grant there: the item ends, and the older stop it superseded does not come back.
    let json = run(world.grove(&["inbox", "--json"])).json();
    assert_eq!(stop(&json), None, "{json:#}");

    // While the checkout is there, the newest stop is the item.
    std::fs::create_dir_all(&gone).unwrap();
    let item = stop(&run(world.grove(&["inbox", "--json"])).json()).expect("the stop");
    assert_eq!(item["facts"]["run"]["value"], "9f9f");
}
