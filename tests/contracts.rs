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
