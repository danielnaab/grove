//! `grove do` beyond the transcripts: confirm classes never run without a terminal, production and pot refusals,
//! failing steps (pot's 125 included), several items, and the action log's lines.

mod common;

use common::{World, run};
use serde_json::Value;

fn inbox(world: &World) -> Value {
    run(world.grove(&["inbox", "--json"])).json()
}

/// The id of the first item of `kind` whose title starts with `title`.
fn id(json: &Value, kind: &str, title: &str) -> String {
    json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == kind && i["title"].as_str().unwrap().starts_with(title))
        .unwrap_or_else(|| panic!("no {kind} {title}: {json:#}"))["id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// The action log's lines, parsed.
fn log(world: &World) -> Vec<Value> {
    let file = world.home.join(".local/state/grove/actions.jsonl");
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
        .collect()
}

fn head_and_status(world: &World, dir: &std::path::Path) -> String {
    world.git(dir, &["rev-parse", "HEAD"])
        + &world.git(dir, &["for-each-ref"])
        + &world.git(dir, &["status", "--porcelain=v2", "--branch"])
}

#[test]
fn a_push_never_runs_without_a_terminal() {
    let world = World::estate();
    let beta = world.src("beta");
    let before = head_and_status(&world, &beta);
    let unpushed = id(&inbox(&world), "git.unpushed", "beta:");
    let out = run(world.grove(&["do", &unpushed, "--execute"]));
    assert_eq!(out.code, 10, "{}{}", out.stdout, out.stderr);
    assert!(
        out.stdout
            .contains("not run: push steps need a fresh y at a terminal"),
        "{}",
        out.stdout
    );
    assert_eq!(head_and_status(&world, &beta), before);
    assert_eq!(log(&world).len(), 0);
}

#[test]
fn pot_grant_is_offered_and_never_runs_without_a_terminal() {
    let world = World::estate();
    let out = run(world.grove(&["do", "541a", "--execute", "--json"]));
    assert_eq!(out.code, 10, "{}", out.stderr);
    let result = &out.json()["results"][0];
    assert_eq!(result["class"], "sign");
    assert_eq!(result["ran"], false);
    assert!(!world.root.join("stubs/granted").exists());
    assert_eq!(log(&world).len(), 0);
}

#[test]
fn a_production_repository_is_never_acted_on() {
    let world = World::estate();
    let gamma = world.src("gamma");
    let before = head_and_status(&world, &gamma);
    let behind = id(&inbox(&world), "git.behind", "gamma:");
    let out = run(world.grove(&["do", &behind, "--execute"]));
    assert_eq!(out.code, 10, "{}{}", out.stdout, out.stderr);
    assert!(
        out.stdout
            .contains("not run: gamma is production on testhost: observed only"),
        "{}",
        out.stdout
    );
    assert_eq!(head_and_status(&world, &gamma), before);
    assert_eq!(log(&world).len(), 0);
}

#[test]
fn inside_a_pot_run_grove_do_refuses() {
    let world = World::estate();
    let mut cmd = world.grove(&["do", "40c7", "--execute"]);
    cmd.env("POT_POLICY", "/nonexistent/policy.json");
    let out = run(cmd);
    assert_eq!(out.code, 1);
    assert!(out.stderr.contains("inside a pot run"), "{}", out.stderr);
    assert_eq!(log(&world).len(), 0);
}

#[test]
fn a_failing_step_exits_1_and_names_it() {
    let world = World::estate();
    // The tuteur stub knows `status` and `release verify` only: `tuteur upgrade` exits 2.
    let pin = id(&inbox(&world), "pin.behind", "app:");
    let out = run(world.grove(&["do", &pin, "--execute"]));
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert!(out.stdout.contains("step 1 of 1: exit 2"), "{}", out.stdout);
    assert!(
        out.stderr
            .contains("grove: step 1 of 1 failed (exit 2): tuteur upgrade -C ~/src/app kit@v1.1.0"),
        "{}",
        out.stderr
    );
    let lines = log(&world);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1]["exit"], 2);
}

#[test]
fn pot_s_125_inside_a_step_is_logged_and_grove_returns_1() {
    let world = World::estate();
    // bin/pot is a symlink to the fixture's stub: replace the link, not what it points to.
    let pot = world.root.join("stubs/pot");
    std::fs::remove_file(world.bin.join("pot")).unwrap();
    world.stub(
        "pot",
        &format!(
            "#!/bin/sh\ncase \"$1\" in review) exit 125 ;; esac\nexec {} \"$@\"\n",
            pot.display()
        ),
    );
    let out = run(world.grove(&["do", "40c7", "--execute", "--json"]));
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert_eq!(out.json()["results"][0]["steps"][0]["exit"], 125);
    let lines = log(&world);
    assert_eq!(lines[1]["event"], "end");
    assert_eq!(lines[1]["exit"], 125);
}

#[test]
fn several_items_run_together_only_when_all_are_read_or_local() {
    let world = World::estate();
    let json = inbox(&world);
    let pin = id(&json, "pin.behind", "app:");
    let unpushed = id(&json, "git.unpushed", "beta:");

    let out = run(world.grove(&["do", "40c7", &unpushed, "--execute"]));
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert!(out.stderr.contains("runs alone"), "{}", out.stderr);
    assert_eq!(log(&world).len(), 0);

    // The review runs, the pin's upgrade fails: some ran, some failed.
    let out = run(world.grove(&["do", "40c7", &pin, "--execute", "--json"]));
    assert_eq!(out.code, 3, "{}{}", out.stdout, out.stderr);
    let results = out.json()["results"].as_array().unwrap().clone();
    assert_eq!(results[0]["steps"][0]["exit"], 0);
    assert_eq!(results[1]["steps"][0]["exit"], 2);
    assert_eq!(log(&world).len(), 4);
}

#[test]
fn the_log_has_a_start_and_an_end_per_step_and_no_output() {
    let world = World::estate();
    let out = run(world.grove(&["do", "40c7", "--execute"]));
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    let lines = log(&world);
    assert_eq!(lines.len(), 2, "{lines:#?}");
    let (start, end) = (&lines[0], &lines[1]);
    assert_eq!(start["log"], 1);
    assert_eq!(start["event"], "start");
    assert_eq!(start["via"], "cli");
    assert_eq!(start["host"], "testhost");
    assert_eq!(start["item"], "run:testhost:a1b2:2026-11-20T09:00:00");
    assert_eq!(start["rev"], "89815fcb827e");
    assert_eq!(start["class"], "read");
    assert_eq!(start["confirmed"], "--execute");
    assert_eq!((start["step"].clone(), start["of"].clone()), (1.into(), 1.into()));
    assert_eq!(
        start["argv"],
        serde_json::json!(["pot", "review", "a1b2", "--fetch"])
    );
    assert_eq!(start["cwd"], world.src("beta").display().to_string().as_str());
    assert_eq!(start["grove"], env!("CARGO_PKG_VERSION"));
    assert_eq!(end["event"], "end");
    assert_eq!(end["action"], start["action"]);
    assert_eq!(end["exit"], 0);
    assert!(end["ms"].is_u64());
    let text = std::fs::read_to_string(world.home.join(".local/state/grove/actions.jsonl")).unwrap();
    assert!(!text.contains("fetched run"), "the log keeps no output: {text}");
}

/// The estate's `pot`, with a discard that succeeds and, when `ends`, ends run a1b2 (its state is no longer
/// `review`), as pot's would.
fn pot_that_discards(world: &World, ends: bool) {
    let bin = world.bin.join("pot");
    std::fs::remove_file(&bin).unwrap(); // a symlink to the fixture's stub: write a new file, not through it
    let runs = world.root.join("stubs/runs.json");
    let discard = if ends {
        format!(
            "exec {sed} -i 's/\"id\": \"a1b2\", \"state\": \"review\"/\"id\": \"a1b2\", \"state\": \"discarded\"/' {runs}",
            sed = common::which("sed").display(),
            runs = runs.display(),
        )
    } else {
        "exit 0".to_string()
    };
    world.stub(
        "pot",
        &format!(
            "#!/bin/sh\ncase \" $* \" in *\" --discard \"*) {discard} ;; esac\nexec {pot} \"$@\"\n",
            pot = world.root.join("stubs/pot").display(),
        ),
    );
}

/// The saved inbox's items (`grove inbox --cached --all --json`).
fn saved(world: &World) -> Vec<Value> {
    let json = run(world.grove(&["inbox", "--cached", "--all", "--json"])).json();
    assert_eq!(json["cached"], true, "{json:#}");
    json["items"].as_array().unwrap().clone()
}

fn ids(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_string())
        .collect()
}

const RUN_A1B2: &str = "run:testhost:a1b2:2026-11-20T09:00:00";

#[test]
fn the_saved_inbox_drops_an_item_its_step_ended() {
    let world = World::estate();
    pot_that_discards(&world, true);
    assert_eq!(run(world.grove(&["inbox", "--json"])).code, 10); // a full read saves the inbox
    let before = ids(&saved(&world));
    assert!(before.iter().any(|i| i == RUN_A1B2), "{before:?}");

    let out = run(world.grove(&["do", "40c7", "--alt", "discard", "--execute"]));
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert!(out.stdout.contains("ended: run.review 40c7fd"), "{}", out.stdout);

    // Read your writes: the saved inbox (what Rex's picker opens on) no longer has it, and nothing else changed.
    let after = ids(&saved(&world));
    let mut expected = before.clone();
    expected.retain(|i| i != RUN_A1B2);
    assert_eq!(after, expected);
}

#[test]
fn an_item_its_step_did_not_end_is_saved_as_read_again_not_marked() {
    let world = World::estate();
    pot_that_discards(&world, false);
    assert_eq!(run(world.grove(&["inbox", "--json"])).code, 10);
    let out = run(world.grove(&["do", "40c7", "--alt", "discard", "--execute"]));
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert!(out.stdout.contains("still in the inbox"), "{}", out.stdout);
    let items = saved(&world);
    let item = items.iter().find(|i| i["id"] == RUN_A1B2).unwrap();
    // Read again after the step: shown as it is, not as acted on.
    assert!(item.get("acted").is_none(), "{item:#}");
}

/// An action newer than the save: the line pair `grove do` appends, written here at `at`.
fn logged(world: &World, item: &str, class: &str, at: &str, exit: i32) {
    use std::io::Write;
    let dir = world.home.join(".local/state/grove");
    std::fs::create_dir_all(&dir).unwrap();
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("actions.jsonl"))
        .unwrap();
    let action = format!("{}-999-1", at.replace(['-', ':'], ""));
    let start = serde_json::json!({"log": 1, "event": "start", "action": action, "at": at, "who": "t", "via": "cli",
        "host": "testhost", "item": item, "rev": "x", "class": class, "confirmed": "key", "step": 1, "of": 1,
        "argv": ["true"], "cwd": "/", "grove": "0"});
    let end = serde_json::json!({"log": 1, "event": "end", "action": action, "at": at, "exit": exit, "signal": null,
        "ms": 1});
    writeln!(file, "{start}\n{end}").unwrap();
}

#[test]
fn an_action_newer_than_the_save_marks_its_item_until_a_full_read() {
    let world = World::estate();
    assert_eq!(run(world.grove(&["inbox", "--json"])).code, 10);
    // An action after the save that grove did not read again (the picker's background read was running, say).
    let at = "2999-01-01T00:00:00Z";
    logged(&world, RUN_A1B2, "local", at, 0);
    // A read step changes nothing, and a failed step is not done: neither marks its item.
    logged(&world, "plan:2026-11-30-tool-0.3.0", "read", at, 0);
    logged(&world, "plan:2026-11-29-site-1.0.1", "merge", at, 1);
    let items = saved(&world);
    let acted: Vec<&str> = items
        .iter()
        .filter(|i| i.get("acted").is_some())
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert_eq!(acted, [RUN_A1B2]);
    let item = items.iter().find(|i| i["id"] == RUN_A1B2).unwrap();
    assert_eq!(item["acted"]["at"], at);
    let human = run(world.grove(&["inbox", "beta", "--cached"]));
    assert!(
        human.stdout.contains("    done ") && human.stdout.contains(" · confirming"),
        "{}",
        human.stdout
    );

    // A full read is newer than nothing here (the action is in the future), but it reads the facts afresh: the
    // mark is the saved inbox's alone.
    let fresh = run(world.grove(&["inbox", "--all", "--json"])).json();
    assert!(
        fresh["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i.get("acted").is_none()),
        "{fresh:#}"
    );
}
