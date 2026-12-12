//! Landing plans beyond the transcripts: grove signs only a committed plan, a signature or a full outcome moves
//! or ends the item, no signing key makes the step manual, a plan that does not read makes the source partial,
//! and reading plans changes nothing in their checkout.

mod common;
#[path = "support/fake_forge.rs"]
mod fake_forge;

use common::{World, run};
use fake_forge::{FakeForge, Override};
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

// ---- Superseded plans end (tiers note §4, D14, D15) ----

/// A plan for `repo`'s release, committed in the records: `entries` are its `[[entry]]` tables. Its expiry is
/// `expires` (a TOML date-time).
fn write_plan(world: &World, id: &str, expires: &str, entries: &str) {
    write_plan_created(world, id, "2026-12-10T09:00:00Z", expires, entries);
}

fn write_plan_created(world: &World, id: &str, created: &str, expires: &str, entries: &str) {
    let records = world.home.join("records");
    let text = format!(
        "---\ntype: Landing plan\ntitle: \"{id}\"\n---\n\n```toml\nplan = 1\nid = \"{id}\"\n\
         created = {created}\nexpires = {expires}\nprepared_by = {{ principal = \"agent@platform-vm\" }}\n\
         {entries}```\n"
    );
    std::fs::write(landing(world).join(format!("{id}.md")), text).unwrap();
    world.git(&records, &["add", "-A"]);
    world.git(&records, &["commit", "-q", "-m", &format!("plan {id}")]);
}

fn merge_entry(repo: &str, pr: u64, head: &str) -> String {
    format!(
        "\n[[entry]]\nkind = \"merge\"\nrepo = \"{repo}\"\npr = {pr}\nhead = {{ ref = \"agent/release-1.1.0\", sha = \"{head}\" }}\n\
         base = {{ ref = \"main\", sha = \"{base}\" }}\ncheck = \"release\"\n",
        base = "b".repeat(40)
    )
}

fn tag_entry(repo: &str, tag: &str, sha: &str) -> String {
    format!(
        "\n[[entry]]\nkind = \"tag\"\nrepo = \"{repo}\"\ntag = \"{tag}\"\nsha = \"{sha}\"\nmessage = \"{tag}\"\n\
         changelog = \"sha256:{c}\"\n",
        c = "c".repeat(64)
    )
}

/// The head a release branch had before it was rebased: a commit kit's checkout has, on no branch of `origin`.
fn rebased_away_head(world: &World) -> String {
    let kit = world.src("kit");
    let tree = world.git(&kit, &["rev-parse", "v1.0.0^{tree}"]);
    let head = world.git(
        &kit,
        &[
            "commit-tree",
            tree.trim(),
            "-p",
            "v1.0.0^{commit}",
            "-m",
            "kit: release (before the rebase)",
        ],
    );
    head.trim().to_string()
}

fn commit_of(world: &World, rev: &str) -> String {
    world
        .git(&world.src("kit"), &["rev-parse", &format!("{rev}^{{commit}}")])
        .trim()
        .to_string()
}

/// The estate's `git.example.org/daniel` on a fake GitHub forge, whose kit has the open pull requests `pulls` (head
/// branch, number). The other repositories are not on the fake forge (404): unknown.
fn kit_on_a_forge(world: &World, pulls: &[(&str, u64)]) -> FakeForge {
    let forge = FakeForge::start("github", "Bearer", "fixture-credential", true);
    put_kit_pulls(&forge, pulls);
    world.stub("cred", "#!/bin/sh\necho fixture-credential\n");
    let ws = world.home.join(".workstation");
    let toml = ws.join("grove/grove.toml");
    let mut text = std::fs::read_to_string(&toml).unwrap();
    let _ = std::fmt::Write::write_fmt(
        &mut text,
        format_args!(
            "\n[forges.github]\nkind = \"github\"\nurl = \"{}\"\nhosts = [\"git.example.org\"]\nowners = [\"daniel\"]\n\
         credential = [\"cred\"]\n",
            forge.url()
        ),
    );
    std::fs::write(&toml, text).unwrap();
    world.git(&ws, &["commit", "-q", "-am", "grove: a forge"]);
    forge
}

/// The fake forge's open pull requests of kit: `pulls` (head branch, number).
fn put_kit_pulls(forge: &FakeForge, pulls: &[(&str, u64)]) {
    let body: Vec<Value> = pulls
        .iter()
        .map(|(head, number)| {
            serde_json::json!({
                "base": {"ref": "main", "sha": "0".repeat(40)},
                "draft": false,
                "head": {"label": format!("daniel:{head}"), "ref": head, "sha": "a".repeat(40)},
                "html_url": format!("https://git.example.org/daniel/kit/pull/{number}"),
                "id": 700 + number,
                "number": number,
                "requested_reviewers": [],
                "state": "open",
                "title": format!("kit: {head}"),
                "updated_at": "2026-12-08T09:00:00Z",
                "user": {"login": "agent", "type": "User"}
            })
        })
        .collect();
    forge.put(
        "/api/v3/repos/daniel/kit/pulls?state=open&per_page=100",
        &Value::Array(body),
    );
}

fn states(plan: &Value) -> Vec<(String, String)> {
    plan["facts"]["settled"]["value"]
        .as_array()
        .unwrap_or_else(|| panic!("no settled fact: {plan:#}"))
        .iter()
        .map(|e| {
            (
                e["entry"].as_str().unwrap().to_string(),
                e["state"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

const EVIDENCE: &str = "plan:2026-12-10-kit-v1.1.0";
const SECOND: &str = "plan:2026-12-10-kit-v1.1.0-b";

/// The evidence case (2026-12-10, grove v0.11.0): the first plan's head failed its check and the branch was rebased;
/// a second plan merged the rebased head as another pull request and tagged the release there. The first plan's
/// pull request is closed and its tag taken at another commit, so it ends, expired or not, whoever landed it.
#[test]
fn a_plan_superseded_by_a_second_plan_ends() {
    let world = World::estate();
    let forge = kit_on_a_forge(&world, &[("agent/other", 8)]);
    let kit = format!("{}/daniel/kit", forge.host());
    let old = rebased_away_head(&world);
    let landed = commit_of(&world, "v1.1.0");
    write_plan(
        &world,
        "2026-12-10-kit-v1.1.0",
        "2026-12-11T09:00:00Z",
        &(merge_entry(&kit, 3, &old) + &tag_entry(&kit, "v1.1.0", &old)),
    );
    write_plan(
        &world,
        "2026-12-10-kit-v1.1.0-b",
        "2099-01-01T00:00:00Z",
        &(merge_entry(&kit, 4, &landed) + &tag_entry(&kit, "v1.1.0", &landed)),
    );
    let json = run(world.grove(&["inbox", "--json"])).json();
    assert!(item(&json, EVIDENCE).is_none(), "{json:#}");
    assert!(item(&json, SECOND).is_none(), "{json:#}");
    // The fixture's own plans are not settled: they stay.
    assert!(item(&json, TOOL).is_some());
}

/// Without the forge's pull requests, grove cannot tell a closed pull request from an open one: the plan stays,
/// and says which entry it waits on.
#[test]
fn a_plan_whose_pull_request_the_forge_cannot_say_stays() {
    let world = World::estate();
    let kit = "git.example.org/daniel/kit";
    let old = rebased_away_head(&world);
    write_plan(
        &world,
        "2026-12-10-kit-v1.1.0",
        "2026-12-11T09:00:00Z",
        &(merge_entry(kit, 3, &old) + &tag_entry(kit, "v1.1.0", &old)),
    );
    let json = run(world.grove(&["inbox", "--json"])).json();
    let plan = item(&json, EVIDENCE).expect("the plan stays");
    let short = &old[..12];
    assert_eq!(
        states(plan),
        [
            (format!("merge {kit}#3 main -> {short}"), "unknown".to_string()),
            (format!("tag {kit} v1.1.0 at {short}"), "taken".to_string()),
        ]
    );
}

/// A plan with one entry still to land stays, and its `settled` fact says which: a merged head is done, a tag that
/// exists unsigned is taken, a tag that does not exist is open, and a pull request the forge lists is open.
#[test]
fn a_plan_with_an_open_entry_stays_with_its_settled_fact() {
    let world = World::estate();
    let forge = kit_on_a_forge(&world, &[("agent/release-1.3.0", 8)]);
    let kit = format!("{}/daniel/kit", forge.host());
    let v1_1 = commit_of(&world, "v1.1.0");
    let v1_2 = commit_of(&world, "v1.2.0");
    let old = rebased_away_head(&world);
    write_plan(
        &world,
        "2026-12-10-kit-v1.3.0",
        "2099-01-01T00:00:00Z",
        &(merge_entry(&kit, 4, &v1_1)
            + &tag_entry(&kit, "v1.2.0", &v1_2)
            + &merge_entry(&kit, 8, &old)
            + &tag_entry(&kit, "v1.3.0", &v1_2)),
    );
    let json = run(world.grove(&["inbox", "--json"])).json();
    let plan = item(&json, "plan:2026-12-10-kit-v1.3.0").expect("the plan stays");
    let got: Vec<String> = states(plan).into_iter().map(|(_, s)| s).collect();
    assert_eq!(got, ["done", "taken", "open", "open"]);
    assert_eq!(
        plan["facts"]["settled"]["value"][0]["entry"],
        format!("merge {kit}#4 main -> {}", &v1_1[..12])
    );
    // The settled fact does not change the item's rev: a state change is not new until it ends the item.
    let rev = plan["rev"].clone();
    world.git(&world.src("kit"), &["tag", "-d", "v1.2.0"]);
    let json = run(world.grove(&["inbox", "--json"])).json();
    let plan = item(&json, "plan:2026-12-10-kit-v1.3.0").unwrap();
    assert_eq!(states(plan)[1].1, "open");
    assert_eq!(plan["rev"], rev);
}

/// An unsigned plan (and an expired one, and a signed one) whose entries all landed ends without an outcome (D15), and kit's
/// unreleased commit no longer waits on it: `release.unreleased` comes back.
#[test]
fn a_plan_whose_entries_all_landed_ends_signed_or_not_and_the_release_does_not_wait_on_it() {
    for (expires, signed) in [
        ("2099-01-01T00:00:00Z", false),
        ("2026-12-11T09:00:00Z", false),
        ("2099-01-01T00:00:00Z", true),
    ] {
        let world = World::estate();
        let kit = "git.example.org/daniel/kit";
        let v1_1 = commit_of(&world, "v1.1.0");
        write_plan(
            &world,
            "2026-12-10-kit-v1.1.0",
            expires,
            &(merge_entry(kit, 4, &v1_1) + &tag_entry(kit, "v1.1.0", &v1_1)),
        );
        if signed {
            std::fs::write(
                landing(&world).join("2026-12-10-kit-v1.1.0.md.sig"),
                "a signature\n",
            )
            .unwrap();
        }
        let json = run(world.grove(&["inbox", "--json"])).json();
        assert!(item(&json, EVIDENCE).is_none(), "{expires}: {json:#}");
        assert!(
            item(&json, "release:git.example.org/daniel/kit").is_some(),
            "{expires}: {json:#}"
        );
    }
}

/// Now, plus `minutes`, as a TOML date-time.
fn now_plus(minutes: i64) -> String {
    let out = std::process::Command::new(common::which("date"))
        .args(["-u", "-d", &format!("{minutes} min"), "+%Y-%m-%dT%H:%M:%SZ"])
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// A pull list read before the plan was written (the cache, within its 5 minutes) cannot say that a pull request
/// opened since is closed: the entry is `unknown`, and the plan stays (review of #60).
#[test]
fn a_pull_list_older_than_the_plan_does_not_close_its_pull_request() {
    let world = World::estate();
    let forge = kit_on_a_forge(&world, &[]);
    let kit = format!("{}/daniel/kit", forge.host());
    // A refresh before the pull request exists; the next inbox reads the cache.
    run(world.grove(&["inbox", "--json"]));
    // The agent opens #9, and writes a plan for it a minute later.
    put_kit_pulls(&forge, &[("agent/release-1.3.0", 9)]);
    let old = rebased_away_head(&world);
    write_plan_created(
        &world,
        "2026-12-10-kit-merge",
        &now_plus(1),
        "2099-01-01T00:00:00Z",
        &merge_entry(&kit, 9, &old),
    );
    let json = run(world.grove(&["inbox", "--json"])).json();
    let plan = item(&json, "plan:2026-12-10-kit-merge").expect("the plan stays");
    assert_eq!(states(plan)[0].1, "unknown");
}

/// A forge that is configured but fails (no list) keeps a plan whose only entry it would have closed.
#[test]
fn a_failing_forge_keeps_a_plan_whose_pull_request_it_cannot_list() {
    let world = World::estate();
    let forge = kit_on_a_forge(&world, &[]);
    forge.set("*", Override::Status(500));
    let kit = format!("{}/daniel/kit", forge.host());
    let old = rebased_away_head(&world);
    write_plan(
        &world,
        "2026-12-10-kit-merge",
        "2099-01-01T00:00:00Z",
        &merge_entry(&kit, 3, &old),
    );
    let json = run(world.grove(&["inbox", "--json"])).json();
    let plan = item(&json, "plan:2026-12-10-kit-merge").expect("the plan stays");
    assert_eq!(states(plan)[0].1, "unknown");
}

/// A plan the forge's half ends (its pull request closed, its tag taken) no longer holds kit's release back.
#[test]
fn a_plan_the_forge_ends_no_longer_holds_the_release() {
    let world = World::estate();
    let forge = kit_on_a_forge(&world, &[]);
    let kit = format!("{}/daniel/kit", forge.host());
    let old = rebased_away_head(&world);
    write_plan(
        &world,
        "2026-12-10-kit-v1.1.0",
        "2099-01-01T00:00:00Z",
        &(merge_entry(&kit, 3, &old) + &tag_entry(&kit, "v1.1.0", &old)),
    );
    let json = run(world.grove(&["inbox", "--json"])).json();
    assert!(item(&json, EVIDENCE).is_none(), "{json:#}");
    assert!(item(&json, &format!("release:{kit}")).is_some(), "{json:#}");

    // While a plan stays (its pull request open), it holds the release.
    put_kit_pulls(&forge, &[("agent/release-1.1.0", 3)]);
    run(world.grove(&["forge", "--refresh", "--json"]));
    let json = run(world.grove(&["inbox", "--json"])).json();
    assert!(item(&json, EVIDENCE).is_some(), "{json:#}");
    assert!(item(&json, &format!("release:{kit}")).is_none(), "{json:#}");
}

/// Badly formed entries are `unknown`, never settled: a merge with no pull request number or a head that is no full
/// SHA (it never reaches git as a revision), a tag with a commit shorter than 7 hex digits.
#[test]
fn badly_formed_entries_are_unknown() {
    let world = World::estate();
    let kit = "git.example.org/daniel/kit";
    let v1_1 = commit_of(&world, "v1.1.0");
    let entries = merge_entry(kit, 0, &v1_1)
        + &merge_entry(kit, 4, "main")
        + &merge_entry(kit, 4, "--output=/tmp/x")
        + &tag_entry(kit, "v1.1.0", &v1_1[..6])
        + &tag_entry(kit, "v1.1.0", "zzzzzzzz");
    write_plan(&world, "2026-12-10-kit-bad", "2099-01-01T00:00:00Z", &entries);
    let json = run(world.grove(&["inbox", "--json"])).json();
    let plan = item(&json, "plan:2026-12-10-kit-bad").expect("the plan stays");
    let got: Vec<String> = states(plan).into_iter().map(|(_, s)| s).collect();
    assert_eq!(got, ["unknown"; 5]);
}
