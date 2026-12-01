//! Landing plans beyond the transcripts: grove signs only a committed plan, a signature or a full outcome moves
//! or ends the item, no signing key makes the step manual, a plan that does not read makes the source partial,
//! and reading plans changes nothing in their checkout.

mod common;

use common::{World, run};
use serde_json::Value;

const TOOL: &str = "plan:2026-11-30-tool-0.3.0";

fn item<'a>(json: &'a Value, id: &str) -> Option<&'a Value> {
    json["items"].as_array().unwrap().iter().find(|i| i["id"] == id)
}

fn landing(world: &World) -> std::path::PathBuf {
    world.home.join("records/landing/2026-11")
}

#[test]
fn a_plan_that_differs_from_head_is_shown_and_never_signed() {
    let world = World::estate();
    let file = landing(&world).join("2026-11-30-tool-0.3.0.md");
    let mut text = std::fs::read_to_string(&file).unwrap();
    text.push_str("\nan edit after review\n");
    std::fs::write(&file, text).unwrap();

    let json = run(world.grove(&["inbox", "--json"])).json();
    let plan = item(&json, TOOL).expect("the plan is still an item");
    assert_eq!(plan["signs"]["matches_head"], false);
    assert_eq!(plan["runs_here"], false);
    assert!(
        plan["why_not"]
            .as_str()
            .unwrap()
            .ends_with("differs from its HEAD blob: grove signs only a committed plan"),
        "{plan:#}"
    );
    let out = run(world.grove(&["do", TOOL, "--execute"]));
    assert_eq!(out.code, 10, "{}{}", out.stdout, out.stderr);
    assert!(!file.with_extension("md.sig").exists());
}

#[test]
fn a_signature_moves_the_plan_to_land_and_a_full_outcome_ends_it() {
    let world = World::estate();
    let dir = landing(&world);
    std::fs::write(dir.join("2026-11-30-tool-0.3.0.md.sig"), "a signature\n").unwrap();
    let json = run(world.grove(&["inbox", "--json"])).json();
    let plan = item(&json, TOOL).unwrap();
    assert_eq!(plan["kind"], "plan.land");
    assert_eq!(plan["class"], "merge");
    assert_eq!(plan["title"], "plan 2026-11-30-tool-0.3.0: signed, not landed");
    assert_eq!(
        plan["signs"]["tags"],
        serde_json::json!(["v9.9.9 at aaaaaaaaaaaa"])
    );

    let digest = plan["signs"]["sha256"].as_str().unwrap();
    std::fs::write(
        dir.join("2026-11-30-tool-0.3.0.outcome.json"),
        format!(
            r#"{{"outcome": 1, "digest": "sha256:{digest}", "reasons": [], "stopped": null,
               "entries": [{{"action": "merged"}}, {{"action": "tagged"}}]}}"#
        ),
    )
    .unwrap();
    let json = run(world.grove(&["inbox", "--json"])).json();
    assert!(item(&json, TOOL).is_none(), "{json:#}");

    // An outcome of other bytes is not this plan's.
    std::fs::write(
        dir.join("2026-11-30-tool-0.3.0.outcome.json"),
        r#"{"outcome": 1, "digest": "sha256:00", "reasons": [], "entries": [{"action": "done"}]}"#,
    )
    .unwrap();
    let json = run(world.grove(&["inbox", "--json"])).json();
    assert_eq!(item(&json, TOOL).unwrap()["kind"], "plan.land");
}

#[test]
fn without_a_signing_key_the_sign_step_is_manual() {
    let world = World::estate();
    let mut cmd = world.grove(&["inbox", "--json"]);
    cmd.env("GIT_CONFIG_GLOBAL", "/dev/null");
    let json = run(cmd).json();
    let plan = item(&json, TOOL).unwrap();
    assert_eq!(plan["class"], "manual");
    assert!(
        plan["next"][0]["manual"]
            .as_str()
            .unwrap()
            .contains("user.signingkey"),
        "{plan:#}"
    );
    assert_eq!(plan["signs"]["key"], Value::Null);
}

#[test]
fn a_plan_that_does_not_read_is_partial_and_the_others_stay() {
    let world = World::estate();
    let records = world.home.join("records");
    std::fs::write(
        landing(&world).join("2026-11-28-broken.md"),
        "# broken\n\n```toml\nplan = [\n```\n",
    )
    .unwrap();
    world.git(&records, &["add", "-A"]);
    world.git(&records, &["commit", "-q", "-m", "a broken plan"]);
    let out = run(world.grove(&["inbox", "--json"]));
    assert_eq!(out.code, 3, "{}", out.stderr);
    let json = out.json();
    assert_eq!(json["sources"]["landing"]["state"], "failed");
    assert!(
        json["sources"]["landing"]["detail"]
            .as_str()
            .unwrap()
            .contains("2026-11-28-broken.md: the toml block does not parse"),
        "{json:#}"
    );
    assert!(item(&json, TOOL).is_some());
}

#[test]
fn a_plan_committed_later_is_read_only_from_head() {
    let world = World::estate();
    // A plan in the working tree, not committed: grove does not see it.
    std::fs::copy(
        landing(&world).join("2026-11-30-tool-0.3.0.md"),
        landing(&world).join("2026-11-30-draft.md"),
    )
    .unwrap();
    let json = run(world.grove(&["inbox", "--json"])).json();
    let ids: Vec<&str> = json["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["id"].as_str())
        .filter(|id| id.starts_with("plan:"))
        .collect();
    assert_eq!(
        ids,
        [
            "plan:2026-11-30-tool-0.3.0",
            "plan:2026-11-29-site-1.0.1",
            "plan:2026-11-01-alpha"
        ]
    );
}

#[test]
fn reading_plans_changes_nothing() {
    let world = World::estate();
    let records = world.home.join("records");
    let state = |w: &World| {
        w.git(&records, &["rev-parse", "HEAD"])
            + &w.git(
                &records,
                &["status", "--porcelain=v2", "--branch", "--untracked-files=all"],
            )
            + &w.git(&records, &["ls-files", "-s"])
    };
    let before = state(&world);
    for args in [
        &["inbox", "--json"][..],
        &["show", "a161"],
        &["do", "a161", "--show"],
    ] {
        run(world.grove(args));
    }
    assert_eq!(state(&world), before);
    assert!(!landing(&world).join("2026-11-30-tool-0.3.0.md.sig").exists());
}
