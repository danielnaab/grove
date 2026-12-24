//! `grove sync` fetches each remote's facts notes beside its branches (commit facts §3): the refspec
//! `+refs/notes/facts/*:refs/notes/remotes/REMOTE/facts/*` is given on the command line, so a repository's config is
//! never edited, and the local `refs/notes/facts/*` are never touched.

mod common;

use common::{World, run};

const LOCAL: &str = "refs/notes/facts/check-1";
const FETCHED: &str = "refs/notes/remotes/origin/facts/check-1";

fn ref_or_none(world: &World, dir: &std::path::Path, name: &str) -> String {
    world.git(dir, &["for-each-ref", "--format=%(objectname)", name])
}

#[test]
fn sync_fetches_notes_beside_branches_and_leaves_local_notes_and_config_alone() {
    let world = World::build();
    let alpha = world.src("alpha");
    // A local result not yet pushed, on HEAD's tree.
    let tree = world.git(&alpha, &["rev-parse", "HEAD^{tree}"]);
    world.git(
        &alpha,
        &[
            "notes",
            "--ref",
            LOCAL,
            "add",
            "-m",
            "{\"local\":true}",
            tree.trim(),
        ],
    );
    let local_before = ref_or_none(&world, &alpha, LOCAL);
    assert_ne!(local_before.trim(), "", "the local notes ref exists");
    assert_eq!(ref_or_none(&world, &alpha, FETCHED).trim(), "");
    let origin_before = world.git(&alpha, &["rev-parse", "origin/main"]);
    let config = alpha.join(".git/config");
    let config_before = std::fs::read(&config).unwrap();

    let out = run(world.grove(&["sync", "--json"]));
    // epsilon's remote fails, as in the plain world.
    assert_eq!(out.code, 3, "{}", out.stderr);
    let json = out.json();
    let results = json["results"].as_array().unwrap();
    let row = |repo: &str| {
        results
            .iter()
            .find(|r| r["repo"] == repo)
            .unwrap_or_else(|| panic!("no row for {repo}"))
    };
    assert_eq!(row("alpha")["result"], "updated");
    assert_eq!(
        row("alpha")["updated"],
        serde_json::json!(["origin/main", "notes/remotes/origin/facts/check-1"])
    );
    // beta's remote has no notes refs: not an error.
    assert_eq!(row("beta")["result"], "unchanged");
    assert!(row("beta")["error"].is_null());

    // The remote's notes arrived beside the branch, which still moved.
    let fetched = ref_or_none(&world, &alpha, FETCHED);
    let remote = world.root.join("remotes/alpha.git");
    assert_eq!(fetched, ref_or_none(&world, &remote, LOCAL));
    assert_ne!(
        origin_before,
        world.git(&alpha, &["rev-parse", "origin/main"]),
        "origin/main moves"
    );
    // The local notes ref and the config are untouched.
    assert_eq!(local_before, ref_or_none(&world, &alpha, LOCAL));
    assert_eq!(
        config_before,
        std::fs::read(&config).unwrap(),
        ".git/config must not change"
    );
    // Nothing but the fetched notes ref appeared under refs/notes.
    assert_eq!(
        world.git(&alpha, &["for-each-ref", "--format=%(refname)", "refs/notes"]),
        format!("{LOCAL}\n{FETCHED}\n")
    );

    // A second sync has nothing new.
    let again = run(world.grove(&["sync", "alpha", "--json"]));
    assert_eq!(again.code, 0, "{}", again.stderr);
    assert_eq!(again.json()["results"][0]["result"], "unchanged");
}
