//! Upgrade pull requests (inbox note §12, tiers note §2.4): a pull request whose head is tuteur's upgrade branch
//! (`patterns/upgrade`) is an inbox item for agents, whoever opened it, and the repository's `pin.behind` items fold
//! under it while it is open.

mod common;
#[path = "support/fake_forge.rs"]
mod fake_forge;

use common::{World, run};
use fake_forge::FakeForge;
use serde_json::{Value, json};

const CREDENTIAL: &str = "fixture-credential-0123456789";

/// The estate (app pins kit v1.0.0, behind v1.1.0), with app on the forge (`daniel/app`) and the fake Forgejo in
/// grove.toml.
fn upgrade_world() -> (World, FakeForge) {
    let world = World::estate();
    let forgejo = FakeForge::start("forgejo", "token", CREDENTIAL, false);
    let app = world.src("app");
    world.git(
        &app,
        &[
            "remote",
            "add",
            "origin",
            "https://git.example.org/daniel/app.git",
        ],
    );
    world.git(&app, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    world.git(
        &app,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    world.git(&app, &["branch", "-q", "--set-upstream-to", "origin/main"]);
    world.stub("cred", &format!("#!/bin/sh\necho {CREDENTIAL}\n"));
    let ws = world.home.join(".workstation");
    let toml = ws.join("grove/grove.toml");
    world.git(&ws, &["checkout", "-q", "--", "grove/grove.toml"]);
    let mut text = std::fs::read_to_string(&toml).unwrap();
    let _ = std::fmt::Write::write_fmt(
        &mut text,
        format_args!(
            "\n[forges.forgejo]\nkind = \"forgejo\"\nurl = \"{}\"\nhosts = [\"git.example.org\"]\n\
             owners = [\"daniel\"]\ncredential = [\"cred\"]\n",
            forgejo.url()
        ),
    );
    std::fs::write(&toml, text).unwrap();
    world.git(&ws, &["commit", "-q", "-am", "grove: forges"]);
    forgejo.put(
        "/api/v1/repos/daniel/app/commits/main/status",
        &json!({"sha": "1111111111111111111111111111111111111111", "state": "success", "statuses": [], "total_count": 0}),
    );
    forgejo.put("/api/v1/repos/daniel/app/pulls?state=open&limit=50", &json!([]));
    // The estate's other repositories on the forge: green, so every forge fact is known.
    for name in ["gamma", "kit", "tool"] {
        forgejo.put(
            &format!("/api/v1/repos/daniel/{name}/commits/main/status"),
            &json!({"sha": "1111111111111111111111111111111111111111", "state": "success", "statuses": [],
                    "total_count": 0}),
        );
    }
    (world, forgejo)
}

/// The forge lists app #7, opened by the upgrade-bot on `head`, with CI green at its head.
fn open_pull(forgejo: &FakeForge, head: &str) {
    open_pull_with(forgejo, head, "success");
}

/// The forge lists app #7, opened by the upgrade-bot on `head`, with CI `ci` at its head.
fn open_pull_with(forgejo: &FakeForge, head: &str, ci: &str) {
    let sha = "7777777777777777777777777777777777777777";
    forgejo.put(
        "/api/v1/repos/daniel/app/pulls?state=open&limit=50",
        &json!([{"base": {"label": "main", "ref": "main", "sha": "0000000000000000000000000000000000000000"},
                 "draft": false, "head": {"label": head, "ref": head, "sha": sha},
                 "html_url": "https://git.example.org/daniel/app/pulls/7", "id": 207, "mergeable": true,
                 "number": 7, "requested_reviewers": null, "state": "open", "title": "tuteur: upgrade",
                 "updated_at": "2026-12-14T06:00:00Z",
                 "user": {"avatar_url": "", "full_name": "", "id": 9, "login": "upgrade-bot"}}]),
    );
    // The owner's search, which says which repositories have open pull requests: the fixture's, and app #7.
    let search = "/api/v1/repos/issues/search?type=pulls&state=open&owner=daniel&limit=50";
    let mut hits = forgejo.body(search).expect("the owner's search");
    hits.as_array_mut().unwrap().retain(|h| h["number"] != 7);
    hits.as_array_mut().unwrap().push(json!({"html_url": "https://git.example.org/daniel/app/pulls/7", "id": 207,
        "number": 7, "pull_request": {"draft": false, "merged": false},
        "repository": {"full_name": "daniel/app", "id": 17, "name": "app", "owner": "daniel"}, "state": "open",
        "title": "tuteur: upgrade", "updated_at": "2026-12-14T06:00:00Z",
        "user": {"avatar_url": "", "full_name": "", "id": 9, "login": "upgrade-bot"}}));
    forgejo.put(search, &hits);
    forgejo.put(
        &format!("/api/v1/repos/daniel/app/commits/{sha}/status"),
        &json!({"sha": sha, "state": ci, "statuses": [{"context": "check / test (pull_request)",
                "description": "", "id": 0, "status": ci,
                "target_url": "https://git.example.org/daniel/app/actions/runs/7"}], "total_count": 1}),
    );
    forgejo.put(
        "/api/v1/repos/daniel/app",
        &json!({"allow_merge_commits": true, "allow_rebase": true, "allow_squash_merge": true,
                "default_branch": "main", "full_name": "daniel/app", "id": 17, "name": "app"}),
    );
    forgejo.put("/api/v1/repos/daniel/app/branch_protections", &json!([]));
}

fn inbox(world: &World, args: &[&str]) -> common::Run {
    let out = run(world.grove(args));
    assert!(!out.stdout.contains(CREDENTIAL) && !out.stderr.contains(CREDENTIAL));
    out
}

fn refreshed(world: &World) -> Value {
    inbox(world, &["forge", "--refresh"]);
    inbox(world, &["inbox", "--json"]).json()
}

fn find(json: &Value, pred: impl Fn(&Value) -> bool) -> Option<&Value> {
    json["items"].as_array().unwrap().iter().find(|i| pred(i))
}

fn app_pin(json: &Value) -> Value {
    find(json, |i| {
        i["kind"] == "pin.behind" && i["title"].as_str().unwrap().starts_with("app:")
    })
    .unwrap_or_else(|| panic!("no pin.behind for app: {json:#}"))
    .clone()
}

#[test]
fn an_upgrade_pull_request_is_for_agents_and_folds_the_repositorys_pins() {
    let (world, forgejo) = upgrade_world();

    // No upgrade pull request: app's pin behind is housekeeping, on its own.
    let json = refreshed(&world);
    let pin = app_pin(&json);
    assert_eq!(pin["tier"], "housekeeping");
    assert!(pin.get("folded_into").is_none(), "{pin:#}");

    // The upgrade-bot's upgrade pull request: an inbox item for agents, whoever opened it.
    open_pull(&forgejo, "patterns/upgrade");
    let json = refreshed(&world);
    let id = format!("pr:{}/daniel/app#7", forgejo.host());
    let pull = find(&json, |i| i["id"] == id.as_str()).unwrap_or_else(|| panic!("no {id}: {json:#}"));
    assert_eq!(pull["kind"], "forge.pr");
    assert_eq!(pull["tier"], "agents");
    assert_eq!(
        pull["title"],
        "app #7: tuteur: upgrade (an upgrade bot's, CI success)"
    );
    let facts = &pull["facts"]["pull"]["value"];
    assert_eq!(facts["upgrade"], true);
    assert_eq!(facts["agent"], false);
    // Its merge is a person's (reserved steps §1.1), offered as today.
    assert_eq!(pull["facts"]["merge"]["value"]["merger"], "you");
    assert!(
        pull["facts"]["merge"]["value"]["why"]
            .as_array()
            .unwrap()
            .contains(&json!("an upgrade bot's pull request")),
        "{pull:#}"
    );
    // Its head is not fetched here, so which paths it touches is unknown: Enter opens it, Merge is in the menu.
    assert_eq!(pull["verb"], "Open PR");
    let alternatives: Vec<&Value> = pull["alternatives"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| &a["key"])
        .collect();
    assert_eq!(alternatives, [&json!("merge")], "{pull:#}");

    // app's pins behind fold under it: listed and counted there, not in housekeeping.
    let pin = app_pin(&json);
    assert_eq!(pin["folded_into"], id.as_str(), "{pin:#}");
    let folded = &pull["facts"]["pins"]["value"];
    assert_eq!(
        folded,
        &json!([{ "id": pin["id"], "title": pin["title"] }]),
        "{pull:#}"
    );
    let sentence = pull["sentence"].as_str().unwrap();
    assert!(sentence.contains("an upgrade bot's"), "{sentence}");
    assert!(
        sentence.contains("1 pin behind in this repository is folded under it"),
        "{sentence}"
    );
    let housekeeping = json["housekeeping"].as_array().unwrap();
    assert!(
        housekeeping.iter().all(|l| l["name"] != "app"),
        "{housekeeping:#?}"
    );
    let agents = json["agents"].as_array().unwrap();
    let line = agents
        .iter()
        .find(|l| l["name"] == "app")
        .expect("an agents line for app");
    assert_eq!(line["summary"], "1 upgrade · 1 pin behind");

    let out = inbox(&world, &["forge"]);
    assert!(
        out.stdout
            .contains("app    #7  patterns/upgrade   upgrade-bot  success  upgrade\n"),
        "{}",
        out.stdout
    );
    let out = inbox(&world, &["inbox", "app"]);
    assert_eq!(out.code, 11, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stdout.starts_with(
            "for agents (grove inbox --tier agents lists them)\n  app  1 upgrade · 1 pin behind\n\n\
             nothing needs you · for agents: 1 in 1 repository\n"
        ),
        "{}",
        out.stdout
    );
    let pin_id = pin["id"].as_str().unwrap();
    let out = inbox(&world, &["show", pin_id]);
    assert!(
        out.stdout.contains(&format!("folded into  {id}")),
        "{}",
        out.stdout
    );

    // Another branch of the upgrade-bot's is no upgrade: not in the inbox, and the pin stays housekeeping.
    open_pull(&forgejo, "upgrade-bot/other");
    let json = refreshed(&world);
    assert!(find(&json, |i| i["id"] == id.as_str()).is_none(), "{json:#}");
    assert!(app_pin(&json).get("folded_into").is_none());
}

/// tuteur's status of app says `edit` of its pattern kit (stubs/status/app.json, as `tuteur status --json` prints).
fn app_scion(world: &World, edit: impl Fn(&mut Value)) {
    let file = world.root.join("stubs/status/app.json");
    let mut status: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    edit(&mut status["scions"][0]);
    std::fs::write(&file, status.to_string()).unwrap();
}

/// `tuteur upgrade` moves tagged pins to newer tags; it leaves a pattern pinned at a bare commit alone, and a pin
/// off release is no step behind a release. Such pins stay housekeeping under an open upgrade pull request.
#[test]
fn only_a_tagged_pin_behind_folds_and_a_red_upgrade_stays_for_agents() {
    let (world, forgejo) = upgrade_world();
    open_pull_with(&forgejo, "patterns/upgrade", "failure");
    let id = format!("pr:{}/daniel/app#7", forgejo.host());

    // Red CI: still visible, for agents, and the tagged pin behind folds under it.
    let json = refreshed(&world);
    let pull = find(&json, |i| i["id"] == id.as_str()).unwrap_or_else(|| panic!("no {id}: {json:#}"));
    assert_eq!(pull["tier"], "agents", "{pull:#}");
    assert!(pull["hidden"].is_null(), "{pull:#}");
    assert_eq!(
        pull["title"],
        "app #7: tuteur: upgrade (an upgrade bot's, CI failure)"
    );
    assert_eq!(app_pin(&json)["folded_into"], id.as_str());

    // At a release commit with no tag (a pattern pinned by commit): behind, but not tuteur upgrade's to move.
    let commit = world
        .git(&world.src("kit"), &["rev-parse", "v1.0.0^{commit}"])
        .trim()
        .to_string();
    app_scion(&world, |s| s["tag"] = Value::Null);
    let json = refreshed(&world);
    let pin = app_pin(&json);
    assert_eq!(pin["facts"]["state"]["value"], "behind", "{pin:#}");
    assert_eq!(pin["facts"]["pin"]["value"]["commit"], commit.as_str());
    assert!(pin.get("folded_into").is_none(), "untagged: {pin:#}");
    assert_eq!(pin["tier"], "housekeeping");
    let pull = find(&json, |i| i["id"] == id.as_str()).unwrap();
    assert!(pull["facts"].get("pins").is_none(), "{pull:#}");

    // Off release: a tag that is no release of kit.
    app_scion(&world, |s| {
        s["tag"] = json!("v0.9.9");
        s["commit"] = json!("0123456789abcdef0123456789abcdef01234567");
    });
    let json = refreshed(&world);
    let pin = app_pin(&json);
    assert_eq!(pin["facts"]["state"]["value"], "off_release", "{pin:#}");
    assert!(pin.get("folded_into").is_none(), "off release: {pin:#}");
    assert_eq!(pin["tier"], "housekeeping");
}

/// Commit `text` at the end of the world's grove.toml (grove reads it at HEAD).
fn configure(world: &World, text: &str) {
    let ws = world.home.join(".workstation");
    let toml = ws.join("grove/grove.toml");
    let mut config = std::fs::read_to_string(&toml).unwrap();
    config.push_str(text);
    std::fs::write(&toml, config).unwrap();
    world.git(&ws, &["commit", "-q", "-am", "grove: inbox"]);
}

/// Another upgrade bot's branch is an upgrade only when grove.toml names it (`[inbox] upgrade_branches`); then its
/// pull request is for agents as tuteur's is, and folds no pins: they are tuteur's to move.
#[test]
fn a_configured_upgrade_branch_is_for_agents_and_folds_no_pins() {
    let (world, forgejo) = upgrade_world();
    open_pull(&forgejo, "example-kit/upgrade");
    let id = format!("pr:{}/daniel/app#7", forgejo.host());

    // Not configured: no item, and the pin stays housekeeping.
    let json = refreshed(&world);
    assert!(find(&json, |i| i["id"] == id.as_str()).is_none(), "{json:#}");
    assert!(app_pin(&json).get("folded_into").is_none());

    configure(
        &world,
        "\n[inbox]\nupgrade_branches = [\"example-kit/upgrade\"]\n",
    );
    let json = refreshed(&world);
    let pull = find(&json, |i| i["id"] == id.as_str()).unwrap_or_else(|| panic!("no {id}: {json:#}"));
    assert_eq!(pull["tier"], "agents", "{pull:#}");
    assert_eq!(
        pull["title"],
        "app #7: tuteur: upgrade (an upgrade bot's, CI success)"
    );
    assert_eq!(pull["facts"]["pull"]["value"]["upgrade"], true);
    assert!(
        pull["facts"]["merge"]["value"]["why"]
            .as_array()
            .unwrap()
            .contains(&json!("an upgrade bot's pull request")),
        "{pull:#}"
    );
    assert!(pull["facts"].get("pins").is_none(), "{pull:#}");
    let pin = app_pin(&json);
    assert!(pin.get("folded_into").is_none(), "{pin:#}");
    assert_eq!(pin["tier"], "housekeeping");
    let line = json["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["name"] == "app")
        .expect("an agents line for app");
    assert_eq!(line["summary"], "1 upgrade");
    let out = inbox(&world, &["forge"]);
    assert!(
        out.stdout
            .contains("app    #7  example-kit/upgrade  upgrade-bot  success  upgrade\n"),
        "{}",
        out.stdout
    );
}

/// A value that is no branch name is a config error that names the fix; grove reads nothing with it.
#[test]
fn an_invalid_upgrade_branch_is_a_config_error() {
    let (world, _forgejo) = upgrade_world();
    configure(
        &world,
        "\n[inbox]\nupgrade_branches = [\"example kit/upgrade\"]\n",
    );
    let out = inbox(&world, &["inbox"]);
    assert_eq!(out.code, 1, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stderr.contains(
            "inbox.upgrade_branches: \"example kit/upgrade\" is not a branch name (write it as git does, such as \
             \"example-kit/upgrade\")"
        ),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("  fix: $EDITOR "), "{}", out.stderr);
    let out = inbox(&world, &["config", "check"]);
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert!(out.stderr.contains("upgrade_branches"), "{}", out.stderr);
}
