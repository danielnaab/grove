//! `release.unreleased` beyond the transcripts: the release conventions as facts, the version grove fills in, an
//! open landing plan or a prepared branch, and no `release.prepare`.

mod common;

use common::{World, run};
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

#[test]
fn a_prepared_branch_makes_the_step_manual() {
    let world = World::estate();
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
    let item = item(&world).unwrap();
    assert_eq!(item["class"], "manual");
    assert_eq!(
        item["next"][0]["manual"],
        "origin/agent/release-1.2.1 is prepared: ask the lead for its landing plan"
    );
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
