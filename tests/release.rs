//! `release.unreleased` beyond the transcripts: the release conventions as facts, the version grove fills in, an
//! open landing plan or a prepared branch, and no `release.prepare`.

mod common;
#[path = "support/fake_forge.rs"]
mod fake_forge;

use common::{World, run};
use fake_forge::FakeForge;
use serde_json::Value;

const KIT: &str = "release:git.example.org/daniel/kit";

fn item(world: &World) -> Option<Value> {
    let json = run(world.grove(&["inbox", "--json"])).json();
    json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == KIT)
        .cloned()
}

#[test]
fn kit_has_one_unreleased_commit_and_the_conventions_say_what_is_missing() {
    let world = World::estate();
    let kit = item(&world).expect("kit has an unreleased commit");
    let facts = &kit["facts"];
    assert_eq!(facts["latest"]["value"]["tag"], "v1.1.0");
    assert_eq!(facts["unreleased"]["value"]["commits"], 1);
    assert_eq!(
        facts["conventions"]["value"]["unsigned_tags"],
        serde_json::json!(["v1.2.0"])
    );
    assert_eq!(
        facts["conventions"]["value"]["changelog"],
        "no CHANGELOG.md at v1.1.0"
    );
    assert_eq!(facts["conventions"]["source"], "release conventions");
    // The version is the patch after the latest signed release (v1.1.0), whatever unsigned tags say: v1.2.0 is
    // not a release.
    assert_eq!(facts["version"]["value"]["version"], "1.1.1");
    assert_eq!(
        facts["version"]["value"]["from"],
        "the patch after the latest release"
    );
    assert!(
        facts["verified"]["value"]
            .as_str()
            .unwrap()
            .starts_with("pass (signed by fixture@person"),
        "{facts:#}"
    );
    assert_eq!(facts["verified"]["source"], "tuteur release verify");
    assert_eq!(kit["class"], "push");
    assert_eq!(kit["repo"], "git.example.org/daniel/kit");

    // No release for tool: nothing after v0.2.0.
    let json = run(world.grove(&["inbox", "--json"])).json();
    assert!(
        !json["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["id"] == "release:git.example.org/daniel/tool")
    );
}

/// tuteur's history holds graft's tags (v2.21.0 and older, never signed by a release signer) under its own
/// v0.4.1: the version comes from the latest signed release, not the highest version tag (grove-ux-pass, slice 2).
#[test]
fn old_unsigned_tags_above_the_latest_release_do_not_set_the_version() {
    let world = World::estate();
    let kit = world.src("kit");
    world.git(&kit, &["tag", "v2.21.0", "v1.1.0^{commit}"]);
    world.git(&kit, &["tag", "v2.20.3", "v1.1.0^{commit}"]);
    let kit_item = item(&world).unwrap();
    assert_eq!(kit_item["facts"]["latest"]["value"]["tag"], "v1.1.0");
    assert_eq!(kit_item["facts"]["version"]["value"]["version"], "1.1.1");
    assert!(
        kit_item["title"].as_str().unwrap().ends_with("since v1.1.0"),
        "{}",
        kit_item["title"]
    );

    // A tag at the next patch already exists (tags never move): the patch after it.
    world.git(&kit, &["tag", "v1.1.1", "v1.1.0^{commit}"]);
    let kit_item = item(&world).unwrap();
    assert_eq!(kit_item["facts"]["version"]["value"]["version"], "1.1.2");
}

/// tuteur's CHANGELOG.md keeps graft's sections (v2.22.0, never tagged in tuteur) below its own: only the newest
/// section, the first in the file, can name the version (found on platform-vm, 2026-12-02: grove proposed 2.22.0).
#[test]
fn an_old_changelog_section_below_the_newest_does_not_set_the_version() {
    let world = World::estate();
    let seed = world.root.join("seed-kit");
    world.git(&world.root, &["clone", "-q", "remotes/kit.git", "seed-kit"]);
    std::fs::write(
        seed.join("CHANGELOG.md"),
        "# Changelog\n\n## v1.1.0 - 2026-11-30\n\n- kit\n\n## v2.22.0 - 2026-11-21\n\n- from the tool before it\n",
    )
    .unwrap();
    world.git(&seed, &["add", "CHANGELOG.md"]);
    world.git(&seed, &["commit", "-q", "-m", "kit: changelog"]);
    world.git(&seed, &["push", "-q", "origin", "main"]);
    world.git(&world.src("kit"), &["fetch", "-q", "origin"]);
    let kit = item(&world).unwrap();
    assert_eq!(kit["facts"]["version"]["value"]["version"], "1.1.1");
}

#[test]
fn a_changelog_section_names_the_version() {
    let world = World::estate();
    let seed = world.root.join("seed-kit");
    world.git(&world.root, &["clone", "-q", "remotes/kit.git", "seed-kit"]);
    std::fs::write(
        seed.join("CHANGELOG.md"),
        "# Changelog\n\n## v1.3.0 - 2026-12-01\n\n- a change\n\n## v1.1.0\n",
    )
    .unwrap();
    world.git(&seed, &["add", "CHANGELOG.md"]);
    world.git(&seed, &["commit", "-q", "-m", "kit: changelog"]);
    world.git(&seed, &["push", "-q", "origin", "main"]);
    world.git(&world.src("kit"), &["fetch", "-q", "origin"]);

    let kit = item(&world).unwrap();
    assert_eq!(kit["facts"]["unreleased"]["value"]["commits"], 2);
    assert_eq!(kit["facts"]["version"]["value"]["version"], "1.3.0");
    assert_eq!(
        kit["next"][0]["argv"],
        serde_json::json!([
            "pot",
            "dispatch",
            "release-prepare",
            "--",
            "git.example.org/daniel/kit",
            "1.3.0"
        ])
    );
}

/// Merge commits are not counted (Daniel, 2026-12-10): a pull request merged with `--no-ff` adds its own commits,
/// not the merge.
#[test]
fn merge_commits_are_not_counted() {
    let world = World::estate();
    let seed = world.root.join("seed-kit");
    world.git(&world.root, &["clone", "-q", "remotes/kit.git", "seed-kit"]);
    world.git(&seed, &["checkout", "-q", "-b", "side"]);
    std::fs::write(seed.join("SIDE"), "side\n").unwrap();
    world.git(&seed, &["add", "SIDE"]);
    world.git(&seed, &["commit", "-q", "-m", "kit: a change on a branch"]);
    world.git(&seed, &["checkout", "-q", "main"]);
    world.git(&seed, &["merge", "-q", "--no-ff", "-m", "Merge side", "side"]);
    world.git(&seed, &["push", "-q", "origin", "main"]);
    world.git(&world.src("kit"), &["fetch", "-q", "origin"]);

    let kit = item(&world).unwrap();
    assert_eq!(kit["facts"]["unreleased"]["value"]["commits"], 2);
    assert!(
        kit["title"]
            .as_str()
            .unwrap()
            .ends_with("2 unreleased commits since v1.1.0"),
        "{}",
        kit["title"]
    );
}

/// A release tagged at its pull request's head, then merged with a merge commit: only the merge is on
/// `origin/main` after the tag, so there is nothing to release.
#[test]
fn a_provider_with_only_merges_since_its_release_has_no_item() {
    let world = World::estate();
    let seed = world.root.join("seed-kit");
    world.git(&world.root, &["clone", "-q", "remotes/kit.git", "seed-kit"]);
    let merge = world.git(
        &seed,
        &[
            "commit-tree",
            "v1.1.0^{tree}",
            "-p",
            "v1.1.0^{commit}",
            "-p",
            "v1.0.0^{commit}",
            "-m",
            "Merge the release",
        ],
    );
    world.git(
        &seed,
        &[
            "push",
            "-q",
            "origin",
            &format!("+{}:refs/heads/main", merge.trim()),
        ],
    );
    let kit = world.src("kit");
    world.git(&kit, &["fetch", "-q", "origin"]);
    assert_eq!(
        world
            .git(&kit, &["rev-list", "--count", "v1.1.0..origin/main"])
            .trim(),
        "1"
    );
    assert_eq!(item(&world), None);
}

#[test]
fn an_open_plan_for_it_ends_the_item() {
    let world = World::estate();
    let records = world.home.join("records");
    let plan = records.join("landing/2026-11/2026-11-30-tool-0.3.0.md");
    let text = std::fs::read_to_string(&plan)
        .unwrap()
        .replace("git.example.org/daniel/tool", "git.example.org/daniel/kit");
    std::fs::write(&plan, text).unwrap();
    world.git(&records, &["commit", "-q", "-am", "a plan for kit"]);
    assert!(item(&world).is_none());
}

/// A landing plan for kit v1.2.1 that tags `sha`, committed with an outcome where every entry landed.
fn landed_plan(world: &World, sha: &str) {
    let records = world.home.join("records");
    let dir = records.join("landing/2026-11");
    let tool = std::fs::read_to_string(dir.join("2026-11-30-tool-0.3.0.md")).unwrap();
    let text = tool
        .replace("2026-11-30-tool-0.3.0", "2026-11-30-kit-v1.2.1")
        .replace("git.example.org/daniel/tool", "git.example.org/daniel/kit")
        .replace("v9.9.9", "v1.2.1")
        .replace(&"a".repeat(40), sha);
    let plan = dir.join("2026-11-30-kit-v1.2.1.md");
    std::fs::write(&plan, &text).unwrap();
    let digest = sha256(&text);
    std::fs::write(
        dir.join("2026-11-30-kit-v1.2.1.outcome.json"),
        format!(
            r#"{{"outcome": 1, "digest": "sha256:{digest}", "reasons": [], "stopped": null,
               "entries": [{{"action": "merged"}}, {{"action": "tagged"}}]}}"#
        ),
    )
    .unwrap();
    world.git(&records, &["add", "-A"]);
    world.git(&records, &["commit", "-q", "-m", "kit v1.2.1 landed"]);
}

fn sha256(text: &str) -> String {
    let out = std::process::Command::new(common::which("sha256sum"))
        .arg("-")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child.stdin.take().unwrap().write_all(text.as_bytes())?;
            child.wait_with_output()
        })
        .unwrap();
    String::from_utf8(out.stdout).unwrap()[..64].to_string()
}

/// The lander landed and tagged kit v1.2.1, but kit's checkout has not fetched since: its newest local release is
/// still v1.1.0. The plan's outcome says the tag landed, so what grove sees on `origin/main` is released.
#[test]
fn a_plan_that_landed_a_newer_tag_ends_the_item_before_a_fetch() {
    let world = World::estate();
    let kit = world.src("kit");
    let main = world.git(&kit, &["rev-parse", "origin/main"]);
    landed_plan(&world, main.trim());
    assert_eq!(item(&world), None);
}

/// The same, but the tagged commit is not in kit's checkout: grove cannot tell what it covers, so the item stays.
#[test]
fn a_landed_plan_whose_commit_grove_has_not_fetched_keeps_the_item() {
    let world = World::estate();
    landed_plan(&world, &"e".repeat(40));
    let kit = item(&world).expect("kit still has an unreleased commit");
    assert_eq!(kit["facts"]["latest"]["value"]["tag"], "v1.1.0");
}

/// kit's release branch `agent/release-1.2.1`, as Prepare release leaves it (fetched).
fn prepared(world: &World) {
    let kit = world.src("kit");
    let head = world.git(&kit, &["rev-parse", "origin/main"]);
    world.git(
        &kit,
        &[
            "update-ref",
            "refs/remotes/origin/agent/release-1.2.1",
            head.trim(),
        ],
    );
}

/// The estate's `git.example.org/daniel` on a fake GitHub forge (`[forges.github]`), whose kit has the open pull
/// requests `pulls` (head branch, number). The other repositories are not on the fake forge (404): unknown.
fn kit_on_a_forge(world: &World, pulls: &[(&str, u64)]) -> FakeForge {
    let forge = FakeForge::start("github", "Bearer", "fixture-credential", true);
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
                "title": format!("kit: release {head}"),
                "updated_at": "2026-12-08T09:00:00Z",
                "user": {"login": "agent", "type": "User"}
            })
        })
        .collect();
    forge.put(
        "/api/v3/repos/daniel/kit/pulls?state=open&per_page=100",
        &Value::Array(body),
    );
    forge
}

fn release_item(world: &World, forge: &FakeForge) -> Value {
    let json = run(world.grove(&["inbox", "--json"])).json();
    let id = format!("release:{}/daniel/kit", forge.host());
    json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == id.as_str())
        .cloned()
        .unwrap_or_else(|| panic!("no {id} in {json:#}"))
}

#[test]
fn a_prepared_release_with_its_pull_request_offers_write_plan() {
    let world = World::estate();
    prepared(&world);
    let forge = kit_on_a_forge(&world, &[("agent/release-1.2.1", 7), ("agent/other", 8)]);
    let item = release_item(&world, &forge);
    assert_eq!(item["verb"], "Write plan", "{item:#}");
    assert_eq!(item["class"], "local");
    // Writing the plan is the lead's; Daniel's part starts at Sign plan (tiers note §2.1).
    assert_eq!(item["tier"], "agents");
    let argv: Vec<&str> = item["next"][0]["argv"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap())
        .collect();
    assert_eq!(
        argv[..6],
        [
            "asst",
            "land",
            "plan",
            "daniel/kit#7",
            "daniel/kit@v1.2.1",
            "--id"
        ]
    );
    // DATE-NAME-vX.Y.Z, written to the plans directory's month: release.plans is ~/records/landing.
    let id = argv[6];
    assert_eq!(id.len(), "2026-12-08-kit-v1.2.1".len(), "{id}");
    assert!(id.ends_with("-kit-v1.2.1"), "{id}");
    assert_eq!(argv[7], "--out");
    let out = world.home.join("records/landing").join(&id[..7]);
    assert_eq!(argv[8], out.display().to_string());
    assert_eq!(argv.len(), 9);
    assert_eq!(item["facts"]["hand_off"]["value"]["pull"], 7);
    assert!(
        item["sentence"].as_str().unwrap().contains("pull request #7"),
        "{}",
        item["sentence"]
    );

    // Written, not yet committed: committing it is yours, and Sign plan offers it once it is.
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join(format!("{id}.md")), "a plan\n").unwrap();
    let item = release_item(&world, &forge);
    assert_eq!(item["verb"], "Commit plan", "{item:#}");
    assert_eq!(item["class"], "manual");
    let text = item["next"][0]["manual"].as_str().unwrap();
    assert!(
        text.starts_with(&format!("commit ~/records/landing/{}/{id}.md", &id[..7])),
        "{text}"
    );
}

#[test]
fn a_prepared_release_without_its_pull_request_is_waiting_not_needs_you() {
    let world = World::estate();
    prepared(&world);
    let forge = kit_on_a_forge(&world, &[("agent/other", 8)]);
    let item = release_item(&world, &forge);
    assert_eq!(item["verb"], "Waiting on PR", "{item:#}");
    assert_eq!(item["class"], "manual");
    assert_eq!(item["tier"], "housekeeping");
    assert_eq!(
        item["next"][0]["manual"],
        "waiting on a pull request from agent/release-1.2.1 (whoever prepared it opens it)"
    );
    let human = run(world.grove(&["inbox", "--housekeeping"]));
    assert!(human.stdout.contains("kit  1 waiting"), "{}", human.stdout);
}

#[test]
fn a_prepared_branch_without_a_forge_says_how_to_write_its_plan() {
    let world = World::estate();
    prepared(&world);
    let item = item(&world).unwrap();
    assert_eq!(item["verb"], "Write plan");
    assert_eq!(item["class"], "manual");
    assert_eq!(item["tier"], "agents");
    let text = item["next"][0]["manual"].as_str().unwrap();
    assert!(
        text.starts_with(
            "write its landing plan with agent/release-1.2.1's pull request number as PR: asst land plan \
             daniel/kit#PR daniel/kit@v1.2.1 --id "
        ),
        "{text}"
    );
    assert!(text.contains(" --out ~/records/landing/"), "{text}");
}

#[test]
fn without_release_prepare_the_step_is_manual() {
    let world = World::estate();
    let ws = world.home.join(".workstation");
    let toml = ws.join("grove/grove.toml");
    let text = std::fs::read_to_string(&toml).unwrap();
    let text: String = text
        .lines()
        .filter(|l| !l.starts_with("prepare = "))
        .fold(String::new(), |all, l| all + l + "\n");
    std::fs::write(&toml, text).unwrap();
    world.git(&ws, &["commit", "-q", "-am", "no release.prepare"]);
    let item = item(&world).unwrap();
    assert_eq!(item["class"], "manual");
    assert_eq!(
        item["next"][0]["manual"],
        "prepare kit 1.1.1 by hand, or set [release] prepare in grove.toml"
    );
}

#[test]
fn a_prepared_branch_at_or_below_the_latest_release_is_ignored() {
    // origin/agent/release-1.1.0 and -1.0.0 were released (v1.1.0 is kit's latest signed tag): left-over branches
    // that name no release still to come, so the item offers a prepare as if they were not there.
    let world = World::estate();
    let kit = world.src("kit");
    let head = world.git(&kit, &["rev-parse", "origin/main"]);
    // agent/release-verify is work on release tooling, not a prepared release.
    for branch in ["release-1.1.0", "release-1.0.0", "release-verify"] {
        world.git(
            &kit,
            &[
                "update-ref",
                &format!("refs/remotes/origin/agent/{branch}"),
                head.trim(),
            ],
        );
    }
    let found = item(&world).unwrap();
    assert_eq!(found["class"], "push", "{found:#}");
    assert_eq!(found["facts"]["prepared"]["value"], serde_json::json!([]));
    assert_eq!(found["next"][0]["argv"][2], "release-prepare");

    // One above the latest release is still prepared.
    world.git(
        &kit,
        &[
            "update-ref",
            "refs/remotes/origin/agent/release-1.2.1",
            head.trim(),
        ],
    );
    let found = item(&world).unwrap();
    assert_eq!(found["class"], "manual");
    assert_eq!(
        found["facts"]["prepared"]["value"],
        serde_json::json!(["origin/agent/release-1.2.1"])
    );
}
