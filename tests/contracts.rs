//! The contracts grove reads, driven by their golden fixtures (`tests/contracts/`) through stub `tuteur`, `graft`
//! and `pot` scripts on `PATH`.

mod common;

use std::path::Path;

use common::{World, run};

fn fixture(path: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/contracts")
        .join(path)
        .display()
        .to_string()
}

/// delta gets a `.gitmodules`, so grove asks the pins tool (`tuteur`, or `graft`) about it. pot prints
/// `runs/1`'s `list.json`, with the review run's workspace moved to alpha.
fn with_stubs(world: &World, pins: &[(&str, &str)], pot: &str) {
    let delta = world.src("delta");
    std::fs::write(delta.join(".gitmodules"), "").unwrap();
    world.git(&delta, &["add", ".gitmodules"]);
    world.git(&delta, &["commit", "-q", "-m", "patterns"]);
    for (name, script) in pins {
        world.stub(name, script);
    }
    world.stub("pot", pot);
}

/// A stub that prints `status/1`'s `clean.json`.
fn clean(world: &World, name: &str) -> String {
    printing(
        world,
        name,
        &std::fs::read_to_string(fixture("status-1/clean.json")).unwrap(),
    )
}

fn delta_pins(json: &serde_json::Value) -> serde_json::Value {
    json["repos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "delta")
        .unwrap()["checkouts"][0]["pins"]
        .clone()
}

/// A stub that prints `text` (written next to the world, so the stub needs only `cat`).
fn printing(world: &World, name: &str, text: &str) -> String {
    let file = world.root.join(format!("{name}.out"));
    std::fs::write(&file, text).unwrap();
    format!(
        "#!/bin/sh\nexec {} {}\n",
        common::which("cat").display(),
        file.display()
    )
}

/// `pot runs --json` as the golden `list.json`, with the review run's workspace moved to alpha.
fn pot_list(world: &World) -> String {
    let list = std::fs::read_to_string(fixture("runs-1/list.json")).unwrap();
    let list = list.replace(
        "/home/daniel/src/notes",
        &world.src("alpha").display().to_string(),
    );
    printing(world, "pot", &list)
}

#[test]
fn pins_and_runs_from_the_golden_fixtures() {
    let world = World::build();
    let tuteur = clean(&world, "tuteur");
    with_stubs(&world, &[("tuteur", &tuteur)], &pot_list(&world));

    let out = run(world.grove(&["ls", "--json"]));
    assert_eq!(out.code, 0, "{}", out.stderr);
    let json = out.json();
    let repo = |name: &str| {
        json["repos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(
        repo("delta")["checkouts"][0]["pins"]["value"],
        serde_json::json!({"scions": 2, "outdated": 1, "problems": 1})
    );
    assert_eq!(repo("delta")["checkouts"][0]["pins"]["source"], "tuteur");
    assert_eq!(repo("beta")["checkouts"][0]["pins"]["value"]["scions"], 0);
    assert_eq!(
        repo("alpha")["checkouts"][0]["runs"]["value"],
        serde_json::json!({"running": 0, "review": 1, "stopped": 0})
    );
    assert_eq!(json["sources"]["tuteur"], serde_json::json!({"state": "ok"}));
    assert_eq!(json["sources"]["pot"], serde_json::json!({"state": "ok"}));

    let out = run(world.grove(&["ls", "@tools"]));
    assert!(
        out.stdout.contains("alpha  main    clean  even  -     1 review"),
        "{}",
        out.stdout
    );
    assert!(!out.stdout.contains("? pins"), "{}", out.stdout);
    let out = run(world.grove(&["ls", "delta"]));
    assert!(out.stdout.contains("2, 1 outdated, 1 problem"), "{}", out.stdout);
}

#[test]
fn a_failing_tool_is_partial() {
    let world = World::build();
    let pot = printing(&world, "pot", r#"{"version": 3, "runs": []}"#);
    with_stubs(
        &world,
        &[("tuteur", "#!/bin/sh\necho 'tuteur: broken' >&2\nexit 1\n")],
        &pot,
    );

    let out = run(world.grove(&["ls"]));
    assert_eq!(out.code, 3);
    assert!(
        out.stdout
            .contains("? pins: tuteur status in ~/src/delta failed (exit status: 1): tuteur: broken"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout
            .contains("? runs: pot runs --json: runs/3 is not a version grove reads (runs/1, runs/2)"),
        "{}",
        out.stdout
    );
    let json = run(world.grove(&["ls", "--json"])).json();
    assert_eq!(json["sources"]["tuteur"]["state"], "failed");
    assert_eq!(json["sources"]["pot"]["state"], "failed");
}

/// tuteur reads graft's layout too (`.scions/`, graft's README marker, `graft.nix`), so when both are installed
/// grove asks tuteur about every checkout, whichever tool the checkout pins.
#[test]
fn tuteur_first_when_both_are_installed() {
    let world = World::build();
    let tuteur = clean(&world, "tuteur");
    let graft = "#!/bin/sh\necho 'graft: should not run' >&2\nexit 1\n";
    let pot = printing(&world, "pot", r#"{"version": 1, "runs": []}"#);
    with_stubs(&world, &[("tuteur", &tuteur), ("graft", graft)], &pot);

    let out = run(world.grove(&["ls", "--json"]));
    assert_eq!(out.code, 0, "{}", out.stderr);
    let pins = delta_pins(&out.json());
    assert_eq!(pins["source"], "tuteur");
    assert_eq!(pins["value"]["scions"], 2);
}

/// Without tuteur, grove falls back to graft, until the last checkouts move to tuteur.
#[test]
fn graft_when_tuteur_is_absent() {
    let world = World::build();
    let graft = clean(&world, "graft");
    let pot = printing(&world, "pot", r#"{"version": 1, "runs": []}"#);
    with_stubs(&world, &[("graft", &graft)], &pot);

    let out = run(world.grove(&["ls", "--json"]));
    assert_eq!(out.code, 0, "{}", out.stderr);
    let json = out.json();
    let pins = delta_pins(&json);
    assert_eq!(pins["source"], "graft");
    assert_eq!(pins["value"]["outdated"], 1);
    assert_eq!(json["sources"]["tuteur"], serde_json::json!({"state": "ok"}));
    let out = run(world.grove(&["status", "delta"]));
    assert!(out.stdout.contains("graft, now"), "{}", out.stdout);
}

/// runs/2 (the pot after 0.9): the same counts as runs/1, and the thread a run claims on its item.
#[test]
fn runs_2_from_the_golden_fixture() {
    let world = World::build();
    let list = std::fs::read_to_string(fixture("runs-2/list.json")).unwrap();
    // The fixture's workspaces, as checkouts of this world: a stop in a checkout that is gone ends.
    let list = list
        .replace(
            "/home/daniel/src/notes",
            &world.src("alpha").display().to_string(),
        )
        .replace("/home/daniel/src/graft", &world.src("beta").display().to_string());
    let tuteur = clean(&world, "tuteur");
    let pot = printing(&world, "pot", &list);
    with_stubs(&world, &[("tuteur", &tuteur)], &pot);

    let json = run(world.grove(&["ls", "--json"])).json();
    assert_eq!(json["sources"]["pot"], serde_json::json!({"state": "ok"}));
    let inbox = run(world.grove(&["inbox", "--json", "--all"])).json();
    let item = |kind: &str| {
        inbox["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["kind"] == kind)
            .unwrap_or_else(|| panic!("no {kind}: {inbox}"))
            .clone()
    };
    let review = item("run.review");
    assert_eq!(
        review["facts"]["thread"]["value"],
        "notebook/tasks/2026-11/schema-v3.md"
    );
    assert_eq!(
        review["facts"]["thread_axel"]["value"].as_str().unwrap().len(),
        64
    );
    assert!(review["facts"]["rex_block"].is_null());
    let stopped = item("run.stopped");
    assert_eq!(
        stopped["facts"]["rex_block"]["value"],
        "block:01a20000-0000-7000-8000-000000000001"
    );
}

/// Runs of one thread stand together where the newest of them is, and a run with a Rex pane offers to go there.
#[test]
fn runs_of_one_thread_stand_together() {
    let world = World::build();
    let list: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(fixture("runs-2/list.json")).unwrap()).unwrap();
    let golden = list["runs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["state"] == "review")
        .unwrap();
    let review = |id: &str, ended: &str, thread: Option<&str>| {
        let mut run = golden.clone();
        run["id"] = id.into();
        run["ended"] = ended.into();
        run["workspace"][0]["path"] = world.src("alpha").display().to_string().into();
        run["thread"] = thread.map_or(
            serde_json::Value::Null,
            |name| serde_json::json!({"by": "run", "name": name, "external": {}}),
        );
        run
    };
    let mut newest = review("000a", "2026-11-20T12:00:00", Some("tasks/one.md"));
    newest["rexBlock"] = "block:01a2".into();
    let runs = [
        review("000d", "2026-11-20T09:00:00", Some("tasks/one.md")),
        review("000c", "2026-11-20T10:00:00", Some("two")),
        review("000b", "2026-11-20T11:00:00", None),
        newest,
    ];
    let tuteur = clean(&world, "tuteur");
    let doc = serde_json::json!({"version": 2, "runs": runs}).to_string();
    let pot = printing(&world, "pot", &doc);
    with_stubs(&world, &[("tuteur", &tuteur)], &pot);

    let inbox = run(world.grove(&["inbox", "--json"])).json();
    let items: Vec<&serde_json::Value> = inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "run.review")
        .collect();
    let ids: Vec<&str> = items
        .iter()
        .map(|i| i["facts"]["run"]["value"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["000a", "000d", "000b", "000c"]);
    assert!(items[0]["title"].as_str().unwrap().ends_with(" · one"));
    assert!(!items[2]["title"].as_str().unwrap().contains('·'));

    let keys = |item: &serde_json::Value| -> Vec<String> {
        item["alternatives"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["key"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(keys(items[0]), ["show", "log", "discard", "pane"]);
    assert_eq!(keys(items[1]), ["show", "log", "discard"]);

    // Going there is Rex's command, with the pane's id.
    let said = world.root.join("rex.args");
    world.stub("rex", &format!("#!/bin/sh\necho \"$*\" >{}\n", said.display()));
    let id = items[0]["id"].as_str().unwrap();
    let out = run(world.grove(&["do", id, "--alt", "pane", "--execute"]));
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        std::fs::read_to_string(said).unwrap(),
        "focus -s block:01a2 block:01a2\n"
    );
}

/// `grove-ask/1`, grove's own contract (`contracts/`): the schema names the fields `grove ask add` reads, with the
/// limits it enforces, and every input in the transcripts uses only those fields.
#[test]
fn grove_ask_1_schema_matches_what_grove_ask_add_reads() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let schema: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("contracts/grove-ask-1.schema.json")).unwrap())
            .unwrap();
    assert_eq!(schema["title"], "grove-ask/1");
    let properties: Vec<&str> = schema["properties"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        properties,
        [
            "ask",
            "ends_when",
            "expires",
            "host",
            "requested_by",
            "slug",
            "steps",
            "title",
            "why"
        ]
    );
    let steps = &schema["properties"]["steps"];
    assert_eq!(steps["minItems"], 1);
    assert_eq!(steps["maxItems"], 5);
    assert_eq!(
        steps["items"]["properties"]["class"]["enum"],
        serde_json::json!(["read", "local", "push", "sign", "merge", "host"])
    );
    assert_eq!(schema["properties"]["title"]["maxLength"], 120);
    assert_eq!(schema["properties"]["why"]["maxLength"], 600);
    let required: Vec<&str> = schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let inputs = root.join("docs/reference/cli/ask.in");
    let mut checked = 0;
    for entry in std::fs::read_dir(&inputs).unwrap() {
        let path = entry.unwrap().path();
        let input: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let object = input.as_object().unwrap();
        for key in object.keys() {
            assert!(properties.contains(&key.as_str()), "{}: {key}", path.display());
        }
        for key in &required {
            assert!(object.contains_key(*key), "{}: {key}", path.display());
        }
        checked += 1;
    }
    assert!(checked >= 5);
}

/// Commit `files` (path in the tree, contents) in delta, replacing what an earlier call committed there.
fn commit_facts(world: &World, files: &[(&str, &[u8])]) {
    let delta = world.src("delta");
    for (path, bytes) in files {
        let file = delta.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, bytes).unwrap();
        world.git(&delta, &["add", path]);
    }
    world.git(&delta, &["commit", "-q", "--allow-empty", "-m", "facts"]);
}

fn tasks_fixture(name: &str) -> Vec<u8> {
    std::fs::read(fixture(&format!("tasks-1/{name}"))).unwrap()
}

/// `tasks/1` (notebook-kit's): each golden fixture, committed as a `*.facts.json` document, is read as valid (exit 0);
/// and the document is unknown (exit 3) when any field the schema requires is missing, at the top or in a task.
#[test]
fn tasks_1_from_the_golden_fixtures() {
    let world = World::build();
    for name in ["active.json", "empty.json", "skipped.json"] {
        commit_facts(
            &world,
            &[("notebook/tasks/tasks.facts.json", &tasks_fixture(name))],
        );
        let status = run(world.grove(&["status", "delta"]));
        assert_eq!(status.code, 0, "{name}: {}{}", status.stdout, status.stderr);
        assert!(status.stdout.contains("tasks/1"), "{name}: {}", status.stdout);
    }

    let schema: serde_json::Value =
        serde_json::from_slice(&std::fs::read(fixture("tasks-1.schema.json")).unwrap()).unwrap();
    let required = |v: &serde_json::Value| -> Vec<String> {
        v["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k.as_str().unwrap().to_string())
            .collect()
    };
    let active: serde_json::Value = serde_json::from_slice(&tasks_fixture("active.json")).unwrap();
    let mut variants = Vec::new();
    for key in required(&schema) {
        let mut doc = active.clone();
        doc.as_object_mut().unwrap().remove(&key);
        variants.push((format!("top-level {key}"), doc));
    }
    for key in required(&schema["$defs"]["task"]) {
        let mut doc = active.clone();
        doc["tasks"][0].as_object_mut().unwrap().remove(&key);
        variants.push((format!("task {key}"), doc));
    }
    for (what, value) in [
        ("a date that is no date", serde_json::json!("2026-02-30")),
        ("a date that is a number", serde_json::json!(20_260_101)),
    ] {
        let mut doc = active.clone();
        doc["tasks"][0]["due"] = value;
        variants.push((what.to_string(), doc));
    }
    assert!(variants.len() > 20);
    for (what, doc) in variants {
        commit_facts(
            &world,
            &[(
                "notebook/tasks/tasks.facts.json",
                &serde_json::to_vec(&doc).unwrap(),
            )],
        );
        let status = run(world.grove(&["status", "delta"]));
        assert_eq!(
            status.code, 3,
            "without {what}: {}{}",
            status.stdout, status.stderr
        );
    }
}

/// `tasks/1`'s `active.json` with today pinned (2027-01-05, after every date in it): each active task with a
/// `surface_on` is a `task.review` item; the completed task and the active ones without a date are not.
#[cfg(feature = "test-hooks")]
#[test]
fn tasks_1_items_from_the_golden_fixture() {
    let world = World::build();
    let active: serde_json::Value = serde_json::from_slice(&tasks_fixture("active.json")).unwrap();
    let expected: Vec<String> = active["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["active"] == true && t["surface_on"].is_string())
        .map(|t| t["path"].as_str().unwrap().to_string())
        .collect();
    assert_ne!(expected.len(), 0);
    commit_facts(
        &world,
        &[("notebook/tasks/tasks.facts.json", &tasks_fixture("active.json"))],
    );
    let inbox = run(world.grove(&["inbox", "delta", "--json"]));
    let items: Vec<String> = inbox.json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "task.review")
        .map(|i| i["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(items.len(), expected.len(), "{items:?}");
    for path in &expected {
        assert!(
            items.iter().any(|id| id.ends_with(&format!(":{path}"))),
            "{path}: {items:?}"
        );
    }
}

/// Write `lines` as delta's `check/1` note on its `HEAD^{tree}`, with plain `git notes add` (replacing what an earlier
/// call wrote there), as pot writes it (commit facts §1).
fn note_check_lines(world: &World, lines: &[u8]) {
    let delta = world.src("delta");
    let file = world.root.join("check-lines");
    std::fs::write(&file, lines).unwrap();
    let tree = world.git(&delta, &["rev-parse", "HEAD^{tree}"]);
    world.git(
        &delta,
        &[
            "notes",
            "--ref",
            "refs/notes/facts/check-1",
            "add",
            "-f",
            "-F",
            &file.display().to_string(),
            tree.trim(),
        ],
    );
}

fn check_fixture(name: &str) -> Vec<u8> {
    std::fs::read(fixture(&format!("check-1/{name}"))).unwrap()
}

/// delta's one `check/1` document, as `grove facts --json` reads it, and the exit code.
fn check_document(world: &World) -> (i32, serde_json::Value) {
    let facts = run(world.grove(&["facts", "delta", "--contract", "check/1", "--json"]));
    let docs = facts.json()["repos"][0]["documents"].clone();
    assert_eq!(docs.as_array().map(Vec::len), Some(1), "{}", facts.stdout);
    (facts.code, docs[0].clone())
}

/// `check/1` (pot's): each golden note, one line per run, written on a tree, is read as valid (exit 0), every line of
/// it; `grove status` summarises the newest line of each export.
///
/// `invalid/names-commit.json` is read as valid too, and that is a choice: pot's schema rejects a line that names a
/// commit (the note is on a tree), but grove reads contracts leniently and ignores fields it does not know (AGENTS.md,
/// "Contracts grove reads"). It never reads a `commit` from a line, so the extra field cannot mislead it.
#[test]
fn check_1_from_the_golden_fixtures() {
    let world = World::build();
    for (name, summary) in [
        ("pass.jsonl", "gate pass (platform-vm, run 7c1e, 2026-12-24)"),
        ("hosts.jsonl", "gate fail (mac, run a03f, 2026-12-24)"),
        (
            "params.jsonl",
            "meeting-check fail (platform-vm, run 0b2d, 2026-12-24)",
        ),
        (
            "invalid/names-commit.json",
            "gate pass (platform-vm, run 7c1e, 2026-12-24)",
        ),
    ] {
        let bytes = check_fixture(name);
        note_check_lines(&world, &bytes);
        let (code, doc) = check_document(&world);
        assert_eq!(code, 0, "{name}: {doc}");
        let written = bytes.split(|&b| b == b'\n').filter(|l| !l.is_empty()).count();
        let lines = doc["document"]["lines"].as_array().unwrap();
        assert_eq!(lines.len(), written, "{name}: {doc}");
        assert!(lines.iter().all(|l| l["line"].is_object()), "{name}: {doc}");
        assert_eq!(doc["problems"], serde_json::json!([]), "{name}");
        let status = run(world.grove(&["status", "delta"]));
        assert_eq!(status.code, 0, "{name}: {}{}", status.stdout, status.stderr);
        assert!(status.stdout.contains(summary), "{name}: {}", status.stdout);
    }
}

/// `check/1`'s invalid lines, `not-run.json` (an outcome that is neither pass nor fail) and `pass-nonzero.json` (pass
/// with exit 1), beside a valid one: the invalid line is a problem naming the ref and line (exit 3), and gives nothing;
/// the valid line still counts.
#[test]
fn check_1_invalid_lines_from_the_golden_fixtures() {
    let world = World::build();
    for (name, why) in [
        ("not-run.json", "outcome is not pass or fail"),
        ("pass-nonzero.json", "outcome is pass but exit is not 0"),
    ] {
        let mut bytes = check_fixture("hosts.jsonl");
        bytes.extend(check_fixture(&format!("invalid/{name}")));
        note_check_lines(&world, &bytes);
        let (code, doc) = check_document(&world);
        assert_eq!(code, 3, "{name}: {doc}");
        assert_eq!(
            doc["problems"],
            serde_json::json!([format!("refs/notes/facts/check-1 line 3: not check/1: {why}")]),
            "{name}"
        );
        let lines = doc["document"]["lines"].as_array().unwrap();
        assert_eq!(lines.len(), 3, "{name}: {doc}");
        assert_eq!(lines[2]["unknown"], format!("not check/1: {why}"), "{name}");
        assert!(lines[..2].iter().all(|l| l["line"].is_object()), "{name}: {doc}");
        let status = run(world.grove(&["status", "delta"]));
        assert_eq!(status.code, 3, "{name}: {}", status.stdout);
        // The two valid lines still decide the summary (mac's fail is the newest).
        assert!(
            status.stdout.contains("gate fail (mac, run a03f, 2026-12-24)"),
            "{name}: {}",
            status.stdout
        );
        assert!(
            status
                .stdout
                .contains(&format!("? refs/notes/facts/check-1 line 3: not check/1: {why}")),
            "{name}: {}",
            status.stdout
        );
    }
}

/// `exports/1` (pot's): `gate.json` and `none.json`, committed as `exports.facts.json`, are read as valid (exit 0),
/// with their summaries.
///
/// pot's `invalid/` fixtures are read leniently, as AGENTS.md says contracts are, and that is a choice: grove checks only
/// the shape it uses (each export's `name`, `params` with `required` and `default`, and `produces`), and pot checks a
/// recipe again against its kits when it runs one. So `command-line.json` (an unknown `run` field) and
/// `flag-and-position.json` (a param with both, which grove never reads) are valid with the same summary as
/// `gate.json`, and `unknown-produces.json` (`review/1`) is valid with no export that produces `check/1`: a contract
/// grove does not know is not acted on. Whether one of them makes a check item is the inbox's concern (tests/checks.rs).
#[test]
fn exports_1_from_the_golden_fixtures() {
    let world = World::build();
    for (name, summary) in [
        ("gate.json", "2 recipes, 1 produces check/1"),
        ("none.json", "1 recipe, 0 produce check/1"),
        ("invalid/command-line.json", "2 recipes, 1 produces check/1"),
        ("invalid/flag-and-position.json", "2 recipes, 1 produces check/1"),
        ("invalid/unknown-produces.json", "2 recipes, 0 produce check/1"),
    ] {
        let bytes = std::fs::read(fixture(&format!("exports-1/{name}"))).unwrap();
        commit_facts(&world, &[("exports.facts.json", &bytes)]);
        let status = run(world.grove(&["status", "delta", "--json"]));
        assert_eq!(status.code, 0, "{name}: {}{}", status.stdout, status.stderr);
        let docs = status.json()["facts"]["documents"].clone();
        let doc = docs
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["path"] == "exports.facts.json")
            .unwrap_or_else(|| panic!("{name}: {docs}"))
            .clone();
        assert_eq!(doc["contract"], "exports/1", "{name}");
        assert_eq!(doc["summary"], summary, "{name}: {doc}");
        assert!(doc.get("unknown").is_none(), "{name}: {doc}");
        let facts = run(world.grove(&["facts", "delta", "--contract", "exports/1"]));
        assert_eq!(facts.code, 0, "{name}: {}", facts.stdout);
    }
}
