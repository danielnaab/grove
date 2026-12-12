//! Forge reads against the fake forge (`tests/support/fake_forge.rs`), cases of forge note §14. No test reaches a
//! real forge. After every case, the fixture credential's bytes must appear in no output and no file under grove's
//! state directory.

mod common;
#[path = "support/fake_forge.rs"]
mod fake_forge;

use std::path::Path;
use std::time::{Duration, Instant};

use common::{Run, World, run};
use fake_forge::{FakeForge, Override};

const CREDENTIAL: &str = "fixture-credential-0123456789";

/// The base world plus forge repositories, a grove.toml whose `[forges]` point at two fake forges, and a
/// credential command (`cred`) on grove's `PATH`.
struct ForgeWorld {
    world: World,
    forgejo: FakeForge,
    github: FakeForge,
}

/// The world's extra repositories: wiki (an SSH remote on the LAN host), other (another owner), and three on GitHub:
/// tool (no origin/HEAD), lib (origin/HEAD is trunk) and corp (another owner).
fn forge_world(credential: &[&str]) -> ForgeWorld {
    let world = World::build();
    let forgejo = FakeForge::start("forgejo", "token", CREDENTIAL, false);
    let github = FakeForge::start("github", "Bearer", CREDENTIAL, true);
    for (name, url) in [
        ("wiki", "ssh://git@platform-vm:2222/daniel/wiki.git"),
        ("other", "https://git.example.org/someone/other.git"),
        ("tool", "https://github.com/danielnaab/tool.git"),
        ("lib", "git@github.com:danielnaab/lib.git"),
        ("corp", "https://github.com/example-org/corp.git"),
    ] {
        let dir = world.src(name);
        std::fs::create_dir_all(&dir).unwrap();
        world.git(&dir, &["init", "-q", "-b", "main"]);
        std::fs::write(dir.join("README"), format!("{name}\n")).unwrap();
        world.git(&dir, &["add", "README"]);
        world.git(&dir, &["commit", "-q", "-m", name]);
        world.git(&dir, &["remote", "add", "origin", url]);
    }
    let lib = world.src("lib");
    world.git(&lib, &["update-ref", "refs/remotes/origin/trunk", "HEAD"]);
    world.git(
        &lib,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/trunk",
        ],
    );
    let wiki = world.src("wiki");
    world.git(&wiki, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    world.git(
        &wiki,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );

    world.stub("cred", &format!("#!/bin/sh\necho {CREDENTIAL}\n"));
    let credential = credential
        .iter()
        .map(|w| format!("\"{w}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let ws = world.home.join(".workstation");
    let toml = ws.join("grove/grove.toml");
    world.git(&ws, &["checkout", "-q", "--", "grove/grove.toml"]);
    let mut text = std::fs::read_to_string(&toml).unwrap();
    let _ = std::fmt::Write::write_fmt(
        &mut text,
        format_args!(
            "\n[forges.forgejo]\nkind = \"forgejo\"\nurl = \"{}\"\nhosts = [\"git.example.org\", \"platform-vm\"]\n\
         owners = [\"daniel\"]\nskip = [\"@infra\"]\ncredential = [{credential}]\n\n\
         [forges.github]\nkind = \"github\"\nurl = \"{}\"\nhosts = [\"github.com\"]\nowners = [\"danielnaab\"]\n\
         credential = [{credential}]\n",
            forgejo.url(),
            github.url()
        ),
    );
    std::fs::write(&toml, text).unwrap();
    world.git(&ws, &["commit", "-q", "-am", "grove: forges"]);
    ForgeWorld {
        world,
        forgejo,
        github,
    }
}

impl ForgeWorld {
    fn grove(&self, args: &[&str]) -> Run {
        let out = run(self.world.grove(args));
        self.assert_no_leak(&out);
        out
    }

    fn state(&self) -> std::path::PathBuf {
        self.world.home.join(".local/state/grove")
    }

    /// The credential is in no output and no file grove's state holds.
    fn assert_no_leak(&self, out: &Run) {
        assert!(
            !out.stdout.contains(CREDENTIAL),
            "the credential leaked to stdout"
        );
        assert!(
            !out.stderr.contains(CREDENTIAL),
            "the credential leaked to stderr"
        );
        for file in files(&self.state()) {
            let bytes = std::fs::read(&file).unwrap_or_default();
            assert!(
                !bytes
                    .windows(CREDENTIAL.len())
                    .any(|w| w == CREDENTIAL.as_bytes()),
                "the credential leaked into {}",
                file.display()
            );
        }
    }
}

fn files(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.push(path);
        }
    }
    found
}

fn paths(forge: &FakeForge) -> Vec<String> {
    forge.log().into_iter().map(|l| l.path).collect()
}

fn repo<'a>(json: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    json["repos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == name)
        .unwrap_or_else(|| panic!("no repo {name} in {json}"))
}

fn forge<'a>(json: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    json["forges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == name)
        .unwrap()
}

#[test]
fn no_forges_configured() {
    let world = World::build();
    let out = run(world.grove(&["forge"]));
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout.starts_with("no [forges] in grove.toml"),
        "{}",
        out.stdout
    );
    let out = run(world.grove(&["forge", "--json"]));
    assert_eq!(out.json()["forges"], serde_json::json!([]));
    assert!(!world.home.join(".local/state/grove/forge").exists());
}

#[test]
#[allow(clippy::too_many_lines)] // one refresh, then the cache, then a conditional refresh: one story
fn first_refresh_then_cache_then_conditional() {
    let fw = forge_world(&["cred"]);
    let out = fw.grove(&["forge", "--json"]);
    assert_eq!(out.code, 0, "{}\n{}", out.stdout, out.stderr);
    let json = out.json();

    // The request count of the forge note's formula for this estate (§8).
    // Forgejo: me + search (2 pages) + reviews + default-branch CI ×4 + epsilon's default branch + pulls ×2 + PR CI ×3,
    // + the one merge candidate's (alpha #3, green) repository and branch protection (reserved-steps note §1.2).
    assert_eq!(
        forge(&json, "forgejo")["requests"]["total"],
        16,
        "{:#?}",
        paths(&fw.forgejo)
    );
    // GitHub: me + review search + tool's default branch + default-branch CI ×2×2 + pulls (tool 2 pages, lib) + PR CI ×3×2,
    // + the one merge candidate's (lib #9, green) repository and pull request.
    assert_eq!(
        forge(&json, "github")["requests"]["total"],
        18,
        "{:#?}",
        paths(&fw.github)
    );
    for log in fw.forgejo.log().into_iter().chain(fw.github.log()) {
        assert_eq!(log.method, "GET");
        assert_eq!(log.auth, "ok", "{}", log.path);
    }

    // Owners and skip: another owner's and a skipped repository are never requested.
    let asked = [paths(&fw.forgejo), paths(&fw.github)].concat();
    for never in ["someone/other", "example-org/corp", "daniel/gamma"] {
        assert!(!asked.iter().any(|p| p.contains(never)), "{never} was requested");
    }
    let names: Vec<&str> = json["repos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["alpha", "beta", "epsilon", "lib", "tool", "wiki"]);

    // Canonical identity: the SSH remote on platform-vm is the forge's URL.
    let wiki = repo(&json, "wiki");
    assert_eq!(wiki["id"], format!("{}/daniel/wiki", fw.forgejo.host()));
    let pull = &wiki["pulls"]["value"][0];
    assert_eq!(
        (
            &pull["number"],
            &pull["agent"],
            &pull["review_requested"],
            &pull["mine"],
            &pull["ci"]["state"]
        ),
        (
            &41.into(),
            &true.into(),
            &true.into(),
            &false.into(),
            &"pending".into()
        )
    );
    assert_eq!(wiki["ci"]["value"]["state"], "none");
    assert_eq!(repo(&json, "beta")["ci"]["value"]["state"], "failure");
    assert_eq!(repo(&json, "beta")["pulls"]["value"], serde_json::json!([]));
    assert_eq!(repo(&json, "epsilon")["default_branch"]["source"], "forgejo");
    assert_eq!(repo(&json, "epsilon")["ci"]["value"]["state"], "success");
    let alpha = &repo(&json, "alpha")["pulls"]["value"];
    assert_eq!(
        (&alpha[0]["mine"], &alpha[1]["agent"]),
        (&true.into(), &true.into())
    );

    // GitHub: paging, origin/HEAD that is not main, folding check runs and statuses.
    let tool = repo(&json, "tool");
    assert_eq!(tool["pulls"]["value"].as_array().unwrap().len(), 2);
    assert_eq!(tool["pulls"]["value"][0]["ci"]["state"], "pending");
    assert_eq!(tool["pulls"]["value"][1]["ci"]["state"], "none");
    let lib = repo(&json, "lib");
    assert_eq!(lib["default_branch"]["value"], "trunk");
    assert_eq!(lib["default_branch"]["source"], "git");
    assert_eq!(lib["ci"]["value"]["state"], "failure");
    assert_eq!(lib["ci"]["value"]["contexts"].as_array().unwrap().len(), 2);
    assert_eq!(lib["pulls"]["value"][0]["review_requested"], true);

    // Review requests: another owner's hit is dropped; a repository not checked out is kept.
    let hits = &forge(&json, "forgejo")["review_requested"]["value"];
    let hit_repos: Vec<&str> = hits
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["repo"].as_str().unwrap())
        .collect();
    assert_eq!(
        hit_repos,
        [
            format!("{}/daniel/wiki", fw.forgejo.host()),
            format!("{}/daniel/journal", fw.forgejo.host())
        ]
    );
    assert_eq!(hits[1]["checked_out"], false);

    // The cache: private, and no raw bodies.
    let dir = fw.state().join("forge");
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&dir).unwrap().permissions()) & 0o777,
        0o700
    );
    let cache = dir.join("github.json");
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&cache).unwrap().permissions()) & 0o777,
        0o600
    );
    let cached: serde_json::Value = serde_json::from_slice(&std::fs::read(&cache).unwrap()).unwrap();
    assert_eq!(cached["schema"], "grove-forge-cache/1");
    assert!(!std::fs::read_to_string(&cache).unwrap().contains("html_url"));

    // A fresh cache: no request at all.
    fw.forgejo.take_log();
    fw.github.take_log();
    let out = fw.grove(&["forge", "--json"]);
    assert_eq!(out.code, 0);
    assert!(fw.forgejo.log().is_empty() && fw.github.log().is_empty());
    assert_eq!(forge(&out.json(), "github")["requests"]["total"], 0);

    // --refresh: GitHub revalidates with If-None-Match and gets 304s; Forgejo re-reads in full. `me`, the
    // repositories and the branch protections are cached a day (the merge candidate's pull request is revalidated).
    let out = fw.grove(&["forge", "--refresh", "--json"]);
    assert_eq!(out.code, 0, "{}", out.stdout);
    let json = out.json();
    let gh = fw.github.take_log();
    assert_eq!(gh.len(), 15, "{gh:#?}");
    assert!(gh.iter().all(|l| l.if_none_match.is_some()), "{gh:#?}");
    assert_eq!(forge(&json, "github")["requests"]["not_modified"], 15);
    // The merge facts survive a 304: GitHub's `mergeable` comes from the revalidated pull request.
    let lib9 = &repo(&json, "lib")["pulls"]["value"][0];
    assert_eq!(lib9["mergeable"], true, "{lib9:#}");
    assert_eq!(lib9["merge"]["mergeable"], true, "{lib9:#}");
    let fj = fw.forgejo.take_log();
    assert_eq!(fj.len(), 12, "{fj:#?}");
    assert!(fj.iter().all(|l| l.if_none_match.is_none()));
    assert_eq!(repo(&json, "lib")["ci"]["value"]["state"], "failure");
}

#[test]
fn cached_with_an_empty_cache_makes_no_request() {
    let fw = forge_world(&["cred"]);
    let out = fw.grove(&["forge", "--cached", "--json"]);
    assert_eq!(out.code, 3, "{}", out.stdout);
    assert!(fw.forgejo.log().is_empty() && fw.github.log().is_empty());
    assert!(repo(&out.json(), "alpha")["pulls"]["unknown"].is_string());
}

#[test]
fn credential_command_absent_or_failing() {
    let fw = forge_world(&["no-such-credential-helper"]);
    let out = fw.grove(&["forge", "--json"]);
    assert_eq!(
        out.code, 0,
        "an absent credential command is not partial: {}",
        out.stdout
    );
    let json = out.json();
    assert!(
        forge(&json, "forgejo")["refresh"]["unknown"]
            .as_str()
            .unwrap()
            .contains("not found")
    );
    assert!(fw.forgejo.log().is_empty() && fw.github.log().is_empty());

    let fw = forge_world(&["false"]);
    std::os::unix::fs::symlink(common::which("false"), fw.world.bin.join("false")).unwrap();
    let out = fw.grove(&["forge"]);
    assert_eq!(out.code, 3, "{}", out.stdout);
    assert!(
        out.stdout
            .contains("? forgejo: refresh: credential command false exited 1"),
        "{}",
        out.stdout
    );
    assert!(fw.forgejo.log().is_empty());
}

#[test]
fn refused_credential_leaves_the_other_forge_alone() {
    let fw = forge_world(&["cred"]);
    fw.forgejo.set("*", Override::Status(401));
    let out = fw.grove(&["forge", "--json"]);
    assert_eq!(out.code, 3);
    let json = out.json();
    assert_eq!(
        forge(&json, "forgejo")["refresh"]["unknown"],
        "credential refused (401)"
    );
    assert_eq!(forge(&json, "github")["refresh"]["value"], "ok");
    assert!(repo(&json, "tool")["pulls"]["value"].is_array());
    assert!(repo(&json, "alpha")["pulls"]["unknown"].is_string());
}

#[test]
fn rate_limited_blocks_until_the_reset() {
    let fw = forge_world(&["cred"]);
    fw.github.set("*", Override::RateLimited(3600));
    let out = fw.grove(&["forge", "--json"]);
    assert_eq!(out.code, 3);
    let refresh = forge(&out.json(), "github")["refresh"]["unknown"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(refresh.starts_with("rate limited until "), "{refresh}");
    fw.github.clear();
    fw.github.take_log();
    let out = fw.grove(&["forge", "--refresh", "--json"]);
    assert_eq!(out.code, 3);
    assert!(fw.github.log().is_empty(), "a request before the reset");
    assert!(
        forge(&out.json(), "github")["refresh"]["unknown"]
            .as_str()
            .unwrap()
            .starts_with("rate limited until")
    );
    assert_eq!(forge(&out.json(), "forgejo")["refresh"]["value"], "ok");
}

#[test]
fn one_repository_not_found_and_a_failed_refresh_keeps_the_cache() {
    let fw = forge_world(&["cred"]);
    fw.forgejo.set(
        "/api/v1/repos/daniel/beta/commits/main/status",
        Override::Status(404),
    );
    let out = fw.grove(&["forge", "--json"]);
    assert_eq!(out.code, 3);
    let json = out.json();
    assert_eq!(repo(&json, "beta")["ci"]["unknown"], "not found (404)");
    assert_eq!(repo(&json, "alpha")["ci"]["value"]["state"], "success");

    // The forge fails as a whole: cached values stay, with their old observed_at, and the failure is beside them.
    fw.forgejo.clear();
    fw.forgejo.set("*", Override::Status(502));
    let out = fw.grove(&["forge", "--refresh", "--json"]);
    assert_eq!(out.code, 3);
    let json = out.json();
    assert_eq!(forge(&json, "forgejo")["refresh"]["unknown"], "forge error (502)");
    assert_eq!(repo(&json, "wiki")["pulls"]["value"][0]["number"], 41);
}

/// A renamed repository: GitHub answers 301 for the old name. grove follows no redirect; the repository's facts
/// are unknown with a reason that says what to do, and the forge's refresh is not failed for the others.
#[test]
fn a_moved_repository_says_so_and_fails_only_itself() {
    let fw = forge_world(&["cred"]);
    for route in [
        "/api/v3/repos/danielnaab/lib/pulls?state=open&per_page=100",
        "/api/v3/repos/danielnaab/lib/commits/trunk/status",
        "/api/v3/repos/danielnaab/lib/commits/trunk/check-runs?per_page=100",
    ] {
        fw.github.set(route, Override::Status(301));
    }
    let out = fw.grove(&["forge", "--json"]);
    assert_eq!(out.code, 3);
    let json = out.json();
    let why = repo(&json, "lib")["pulls"]["unknown"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(why.starts_with("moved (301): renamed or transferred"), "{why}");
    assert_eq!(forge(&json, "github")["refresh"]["value"], "ok");
    assert!(repo(&json, "tool")["pulls"]["value"].is_array());

    let out = fw.grove(&["forge", "--cached"]);
    assert!(out.stdout.contains("? lib: pulls: moved (301)"), "{}", out.stdout);
}

#[test]
fn inside_a_pot_run_no_credential_and_no_cache() {
    let fw = forge_world(&["cred"]);
    assert_eq!(fw.grove(&["forge"]).code, 0);
    let marker = fw.world.root.join("credential-ran");
    fw.world.stub(
        "cred",
        &format!("#!/bin/sh\ntouch {}\necho {CREDENTIAL}\n", marker.display()),
    );
    fw.forgejo.take_log();
    let mut cmd = fw.world.grove(&["forge", "--refresh", "--json"]);
    cmd.env("POT_POLICY", "/x");
    let out = run(cmd);
    fw.assert_no_leak(&out);
    assert_eq!(out.code, 0);
    assert!(!marker.exists(), "the credential command ran inside a pot run");
    assert!(fw.forgejo.log().is_empty());
    let json = out.json();
    assert!(
        repo(&json, "wiki")["pulls"]["unknown"]
            .as_str()
            .unwrap()
            .contains("inside a pot run")
    );
}

#[test]
fn a_corrupt_cache_is_empty_and_rewritten() {
    let fw = forge_world(&["cred"]);
    let dir = fw.state().join("forge");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("forgejo.json"), "{ not json").unwrap();
    let out = fw.grove(&["forge", "--json"]);
    assert_eq!(out.code, 0, "{}", out.stdout);
    let text = std::fs::read_to_string(dir.join("forgejo.json")).unwrap();
    assert!(serde_json::from_str::<serde_json::Value>(&text).is_ok());
}

/// "At once" means both refreshes are in flight together: one waits for the other's lock, then serves its cache. A
/// refresh that starts after the other has finished refreshes again, as an explicit `--refresh` should. So the test
/// holds both forges' locks itself until both processes have started, rather than hoping they overlap: under load,
/// the first could finish before the second had read the cache.
#[test]
fn two_refreshes_at_once_make_one_refresh_of_requests() {
    let fw = forge_world(&["cred"]);
    let dir = fw.state().join("forge");
    std::fs::create_dir_all(&dir).unwrap();
    let locks = [dir.join("forgejo.lock"), dir.join("github.lock")];
    for lock in &locks {
        std::fs::write(lock, "0\n").unwrap();
    }
    let a = fw.world.grove(&["forge", "--refresh", "--json"]).spawn().unwrap();
    let b = fw.world.grove(&["forge", "--refresh", "--json"]).spawn().unwrap();
    // Well within the refresh deadline (30 s), and long enough for both to reach the lock on a loaded machine.
    std::thread::sleep(Duration::from_secs(3));
    assert!(fw.forgejo.log().is_empty() && fw.github.log().is_empty());
    for lock in &locks {
        std::fs::remove_file(lock).unwrap();
    }
    let (a, b) = (a.wait_with_output().unwrap(), b.wait_with_output().unwrap());
    assert!(a.status.success() && b.status.success());
    assert_eq!(fw.forgejo.log().len(), 16, "{:#?}", paths(&fw.forgejo));
    assert_eq!(fw.github.log().len(), 18);
    let text = std::fs::read_to_string(fw.state().join("forge/github.json")).unwrap();
    assert!(serde_json::from_str::<serde_json::Value>(&text).is_ok());
}

#[test]
fn a_stalled_request_is_unknown_within_the_deadline() {
    let fw = forge_world(&["cred"]);
    fw.github.set(
        "/api/v3/repos/danielnaab/lib/pulls?state=open&per_page=100",
        Override::Stall(Duration::from_secs(40)),
    );
    let started = Instant::now();
    let out = fw.grove(&["forge", "--json"]);
    assert!(
        started.elapsed() < Duration::from_secs(32),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(out.code, 3);
    let json = out.json();
    assert!(
        repo(&json, "lib")["pulls"]["unknown"]
            .as_str()
            .unwrap()
            .contains("timed out")
    );
    assert!(repo(&json, "alpha")["pulls"]["value"].is_array());
}

#[test]
fn canonical_identity_in_ls_and_open() {
    let fw = forge_world(&["cred"]);
    let out = fw.grove(&["open", "wiki", "--print"]);
    assert_eq!(out.stdout.trim(), format!("{}/daniel/wiki", fw.forgejo.url()));
    let out = fw.grove(&["open", "wiki", "--print", "--pr", "41"]);
    assert_eq!(
        out.stdout.trim(),
        format!("{}/daniel/wiki/pulls/41", fw.forgejo.url())
    );
    let out = fw.grove(&["open", "lib", "--print", "--pr", "9"]);
    assert_eq!(
        out.stdout.trim(),
        format!("{}/danielnaab/lib/pull/9", fw.github.url())
    );
    let out = fw.grove(&["open", "beta", "--print", "--ci"]);
    assert_eq!(
        out.stdout.trim(),
        format!("{}/daniel/beta/actions", fw.forgejo.url())
    );
}

#[test]
fn inbox_pr_and_ci_items() {
    let fw = forge_world(&["cred"]);
    let out = fw.grove(&["inbox", "--json"]);
    assert_eq!(out.code, 10, "{}\n{}", out.stdout, out.stderr);
    let json = out.json();
    assert_eq!(json["sources"]["forge"]["state"], "ok");
    let items: Vec<&serde_json::Value> = json["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["group"] == "forge")
        .collect();
    let ids: Vec<&str> = items.iter().map(|i| i["id"].as_str().unwrap()).collect();
    let (fj, gh) = (fw.forgejo.host(), fw.github.host());
    let mut want = vec![
        format!("ci:{fj}/daniel/beta@main"),
        format!("ci:{gh}/danielnaab/lib@trunk"),
        format!("pr:{fj}/daniel/alpha#3"),
        format!("pr:{fj}/daniel/alpha#4"),
        format!("pr:{fj}/daniel/journal#2"),
        format!("pr:{fj}/daniel/wiki#41"),
        format!("pr:{gh}/danielnaab/lib#9"),
        format!("pr:{gh}/danielnaab/tool#12"),
    ];
    want.sort();
    let mut got: Vec<String> = ids.iter().map(ToString::to_string).collect();
    got.sort();
    assert_eq!(got, want);

    let wiki = items
        .iter()
        .find(|i| i["id"] == format!("pr:{fj}/daniel/wiki#41"))
        .unwrap();
    assert_eq!(wiki["kind"], "forge.pr");
    assert_eq!(wiki["class"], "read");
    assert_eq!(
        wiki["next"][0]["argv"],
        serde_json::json!(["grove", "open", ".", "--pr", "41"])
    );
    assert_eq!(wiki["facts"]["pull"]["source"], "forgejo");
    let journal = items
        .iter()
        .find(|i| i["id"] == format!("pr:{fj}/daniel/journal#2"))
        .unwrap();
    assert_eq!(journal["class"], "manual");
    let beta = items
        .iter()
        .find(|i| i["kind"] == "forge.ci" && i["repo"] == format!("{fj}/daniel/beta"))
        .unwrap();
    assert_eq!(
        beta["next"][0]["argv"],
        serde_json::json!(["grove", "open", ".", "--ci"])
    );

    // Unknown is not ended: with the forge down, the items stay, from the cache with their ages.
    fw.forgejo.set("*", Override::Status(503));
    fw.github.set("*", Override::Status(503));
    assert_eq!(fw.grove(&["forge", "--refresh"]).code, 3);
    let out = fw.grove(&["inbox", "--json"]);
    assert_eq!(out.code, 3, "{}", out.stdout);
    let json = out.json();
    assert_eq!(json["sources"]["forge"]["state"], "failed");
    let again = json["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["group"] == "forge")
        .count();
    assert_eq!(again, 8);
}

/// `docs/reference/cli/forge.md`, against the fake forges. Their hosts are `[FORGEJO]` and `[GITHUB]`.
#[test]
fn forge_transcript() {
    let fw = forge_world(&["cred"]);
    let cases = trycmd::TestCases::new();
    cases.register_bin("grove", fw.world.grove_bin());
    for (key, value) in fw.world.env() {
        cases.env(key, value);
    }
    cases
        .insert_var("[HOME]", fw.world.home.display().to_string())
        .unwrap()
        .insert_var("[FORGEJO]", fw.forgejo.host())
        .unwrap()
        .insert_var("[GITHUB]", fw.github.host())
        .unwrap();
    cases.case("docs/reference/cli/forge.md").run();
    drop(cases);
    fw.assert_no_leak(&Run {
        code: 0,
        stdout: String::new(),
        stderr: String::new(),
    });
}

// Land, and Land and tag, on pull requests (G2.1 slice 2, docs/concepts/inbox.md §14). alpha's remote is a bare
// repository in the world (its URL is the forge's, rewritten by `insteadOf`), so a Land really pushes there.

/// alpha's agent pull request's id (the forge's host is the fake forge's).
fn alpha_pr(fw: &ForgeWorld) -> String {
    format!("pr:{}/daniel/alpha#4", fw.forgejo.host())
}

/// Make alpha's agent pull request (#4) real: a commit changing `file` on `branch`, from alpha's `origin/main`,
/// pushed to alpha's remote and fetched; the fake forge's head SHA (and its head branch's name) point at it.
fn agent_head(fw: &ForgeWorld, branch: &str, file: &str) -> String {
    let world = &fw.world;
    let alpha = world.src("alpha");
    world.git(&alpha, &["fetch", "-q", "origin"]);
    world.git(&alpha, &["switch", "-q", "-c", branch, "origin/main"]);
    std::fs::create_dir_all(alpha.join(file).parent().unwrap()).unwrap();
    std::fs::write(alpha.join(file), "an agent's change\n").unwrap();
    world.git(&alpha, &["add", file]);
    world.git(&alpha, &["commit", "-q", "-m", "an agent's change"]);
    world.git(&alpha, &["push", "-q", "origin", branch]);
    world.git(&alpha, &["switch", "-q", "main"]);
    world.git(&alpha, &["fetch", "-q", "origin"]);
    let sha = world.git(&alpha, &["rev-parse", branch]).trim().to_string();
    fw.forgejo.replace(&"b".repeat(40), &sha);
    fw.forgejo.replace("agent/alpha-build", branch);
    sha
}

/// CI at `sha` on alpha: `state`.
fn alpha_ci(fw: &ForgeWorld, sha: &str, state: &str) {
    fw.forgejo.put(
        &format!("/api/v1/repos/daniel/alpha/commits/{sha}/status"),
        &serde_json::json!({
            "sha": sha,
            "state": state,
            "statuses": [{"context": "check / test (pull_request)", "description": "", "id": 0, "status": state,
                          "target_url": "https://git.example.org/daniel/alpha/actions/runs/22"}],
            "total_count": 1
        }),
    );
}

fn inbox_item(fw: &ForgeWorld, id: &str) -> serde_json::Value {
    let json = fw.grove(&["inbox", "--json"]).json();
    json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == id)
        .cloned()
        .unwrap_or_else(|| panic!("no {id} in {json:#}"))
}

fn alt<'a>(item: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    item["alternatives"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["key"] == key))
}

fn argv(steps: &serde_json::Value) -> Vec<Vec<String>> {
    steps
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            s["argv"].as_array().map_or_else(
                || vec![s["manual"].as_str().unwrap().to_string()],
                |a| a.iter().map(|w| w.as_str().unwrap().to_string()).collect(),
            )
        })
        .collect()
}

#[test]
#[allow(clippy::too_many_lines)] // pending CI, then green, then shown, refused without a terminal, and landed
fn an_agents_pull_request_lands_as_a_fast_forward_pinned_to_its_head() {
    let fw = forge_world(&["cred"]);
    let sha = agent_head(&fw, "agent/alpha-build", "notes.md");
    let alpha = fw.world.src("alpha").display().to_string();

    // CI pending: Enter opens the pull request; Land waits in the menu.
    let item = inbox_item(&fw, &alpha_pr(&fw));
    assert_eq!(item["verb"], "Open PR", "{item:#}");
    let land = &item["facts"]["land"]["value"];
    assert_eq!(land["head_sha"], sha.as_str());
    assert_eq!(land["fast_forward"], true);
    assert_eq!(land["authority_paths"], serde_json::json!([]));
    assert_eq!(land["ci"], "pending");
    let steps = alt(&item, "land").expect("a land alternative");
    assert_eq!(steps["class"], "push");
    assert_eq!(
        argv(&steps["next"]),
        [
            vec!["git", "-C", &alpha, "fetch", "origin"],
            vec![
                "git",
                "-C",
                &alpha,
                "push",
                "origin",
                &format!("{sha}:refs/heads/main")
            ],
        ]
    );
    let sentence = item["sentence"].as_str().unwrap();
    assert!(
        sentence.contains("the forge marks the pull request merged when its commit reaches main"),
        "{sentence}"
    );
    assert!(sentence.contains("Land is in the menu"), "{sentence}");

    // CI green, a fast-forward, no authority path: Land is Enter's action.
    alpha_ci(&fw, &sha, "success");
    assert_eq!(fw.grove(&["forge", "--refresh"]).code, 0);
    let item = inbox_item(&fw, &alpha_pr(&fw));
    assert_eq!(item["verb"], "Land", "{item:#}");
    assert_eq!(item["class"], "push");
    assert_eq!(argv(&item["next"])[1][5], format!("{sha}:refs/heads/main"));
    assert!(alt(&item, "open").is_some());
    let short = item["short"].as_str().unwrap();

    let shown = fw.grove(&["do", short, "--show"]);
    assert_eq!(shown.code, 0, "{}", shown.stderr);
    assert!(
        shown
            .stdout
            .contains("the forge marks the pull request merged when its commit reaches the base branch"),
        "{}",
        shown.stdout
    );
    // Without a terminal, a push never runs.
    let refused = fw.grove(&["do", short]);
    assert_eq!(refused.code, 10);
    assert!(
        refused.stdout.contains("push steps need a fresh y"),
        "{}",
        refused.stdout
    );
    let remote_main = |fw: &ForgeWorld| {
        fw.world
            .git(&fw.world.root.join("remotes/alpha.git"), &["rev-parse", "main"])
            .trim()
            .to_string()
    };
    assert_ne!(remote_main(&fw), sha);

    // At a terminal (script(1) gives grove one), a y lands it: the remote's main is the head shown.
    // Skipped where script(1) is missing or cannot open a pty (the Nix build's sandbox).
    let script = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join("script"))
        .find(|p| p.is_file())
        .filter(|script| {
            std::process::Command::new(script)
                .args(["-qec", "true", "/dev/null"])
                .env("SHELL", common::which("sh"))
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        });
    let Some(script) = script else {
        eprintln!("skipped: no working script(1), so the landing itself is not run");
        return;
    };
    let mut child = std::process::Command::new(script)
        .args([
            "-qec",
            &format!("{} do {short}", env!("CARGO_BIN_EXE_grove")),
            "/dev/null",
        ])
        .env_clear()
        .envs(fw.world.env())
        .env("SHELL", common::which("sh"))
        .current_dir(&fw.world.home)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        if stdin.write_all(b"y\n").is_err() {
            let out = child.wait_with_output().unwrap();
            eprintln!(
                "skipped: script(1) ended early: {}",
                String::from_utf8_lossy(&out.stdout)
            );
            return;
        }
        std::thread::sleep(Duration::from_millis(3000));
    }
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(remote_main(&fw), sha, "{text}");
}

#[test]
fn authority_paths_and_a_head_that_is_not_a_fast_forward_hold_land_back() {
    let fw = forge_world(&["cred"]);
    let sha = agent_head(&fw, "agent/alpha-build", ".github/workflows/ci.yml");
    alpha_ci(&fw, &sha, "success");
    let item = inbox_item(&fw, &alpha_pr(&fw));
    // It touches an authority path: Enter opens it; Land is a deliberate choice in the menu.
    assert_eq!(item["verb"], "Open PR");
    assert_eq!(
        item["facts"]["land"]["value"]["authority_paths"],
        serde_json::json!([".github/workflows/ci.yml"])
    );
    assert!(alt(&item, "land").is_some());
    assert!(
        item["sentence"]
            .as_str()
            .unwrap()
            .contains("touches authority paths (.github/workflows/ci.yml)"),
        "{}",
        item["sentence"]
    );

    // main moves on: the head is no longer a fast-forward of it, and grove offers no Land (git would refuse it).
    let seed = fw.world.root.join("seed-alpha");
    fw.world.git(
        &fw.world.root,
        &["clone", "-q", "remotes/alpha.git", "seed-alpha"],
    );
    std::fs::write(seed.join("other"), "moved on\n").unwrap();
    fw.world.git(&seed, &["add", "other"]);
    fw.world.git(&seed, &["commit", "-q", "-m", "main moves on"]);
    fw.world.git(&seed, &["push", "-q", "origin", "main"]);
    fw.world.git(&fw.world.src("alpha"), &["fetch", "-q", "origin"]);
    let item = inbox_item(&fw, &alpha_pr(&fw));
    assert_eq!(item["facts"]["land"]["value"]["fast_forward"], false);
    assert!(alt(&item, "land").is_none(), "{item:#}");
    assert!(
        item["sentence"]
            .as_str()
            .unwrap()
            .contains("not a fast-forward of main"),
        "{}",
        item["sentence"]
    );
}

/// A `tuteur` on PATH whose `release check` prints tuteur's `ready.json` (release-check/1), its repository and
/// commit made this world's: a signed tag, its push, and `tuteur release verify`.
fn tuteur_with_release_check(fw: &ForgeWorld) {
    let fixture = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/contracts/release-check-1/ready.json"
    ))
    .unwrap();
    let file = fw.world.root.join("release-check-ready.json");
    std::fs::write(&file, fixture).unwrap();
    let sed = common::which("sed");
    fw.world.stub(
        "tuteur",
        &format!(
            r#"#!/bin/sh
# release check -C DIR --json VERSION SHA
if [ "$1 $2" = "release check" ]; then
  exec {sed} -e "s|/home/ada/src/page-rules|$4|g" -e "s|8a9f383ed1175e901c9ddae9358c906cd744c94d|$7|g" \
    -e "s|1\.1\.0|$6|g" {file}
fi
exit 2
"#,
            sed = sed.display(),
            file = file.display()
        ),
    );
}

#[test]
fn a_release_branch_offers_land_and_tag_with_tuteurs_steps() {
    let fw = forge_world(&["cred"]);
    let sha = agent_head(&fw, "agent/release-1.3.0", "CHANGELOG.md");
    let alpha = fw.world.src("alpha").display().to_string();

    // No tuteur release check: Land only, and the item says why.
    let item = inbox_item(&fw, &alpha_pr(&fw));
    assert!(alt(&item, "tag").is_none());
    assert!(alt(&item, "land").is_some());
    assert_eq!(
        item["facts"]["land"]["value"]["release"]["verdict"],
        "unavailable"
    );
    assert!(
        item["sentence"].as_str().unwrap().contains("Land only"),
        "{}",
        item["sentence"]
    );

    // tuteur's check says ok: Land and tag is Land, the check again, then tuteur's steps with tuteur's classes.
    tuteur_with_release_check(&fw);
    alpha_ci(&fw, &sha, "success");
    assert_eq!(fw.grove(&["forge", "--refresh"]).code, 0);
    let item = inbox_item(&fw, &alpha_pr(&fw));
    assert_eq!(item["verb"], "Land and tag", "{item:#}");
    assert_eq!(item["class"], "sign");
    let steps = argv(&item["next"]);
    assert_eq!(
        steps[1],
        [
            "git",
            "-C",
            &alpha,
            "push",
            "origin",
            &format!("{sha}:refs/heads/main")
        ]
    );
    assert_eq!(
        steps[2],
        ["tuteur", "release", "check", "-C", &alpha, "1.3.0", &sha]
    );
    // tuteur's steps, as release-check/1 publishes them: run in the repository (cwd), no -C.
    assert_eq!(
        steps[3],
        ["git", "tag", "-s", "-m", "page-rules v1.3.0", "v1.3.0", &sha]
    );
    // The tag's signature is checked before it is pushed.
    assert_eq!(steps[4], ["git", "tag", "-v", "v1.3.0"]);
    assert_eq!(steps[5], ["git", "push", "origin", "refs/tags/v1.3.0"]);
    assert_eq!(
        steps[6],
        ["tuteur", "release", "verify", "-C", &alpha, "--json", "v1.3.0"]
    );
    assert_eq!(item["next"][3]["cwd"], alpha.as_str());
    let classes: Vec<&str> = item["next"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["class"].as_str().unwrap())
        .collect();
    assert_eq!(classes, ["local", "push", "read", "sign", "read", "push", "read"]);
    assert!(alt(&item, "land").is_some(), "Land alone stays in the menu");
    assert!(
        item["signer"].as_str().unwrap().starts_with("git's signing key"),
        "{}",
        item["signer"]
    );
    let shown = fw.grove(&["do", item["short"].as_str().unwrap(), "--show"]);
    assert!(
        shown.stdout.contains("  signed with git's signing key"),
        "{}",
        shown.stdout
    );

    // A security key in the ssh agent: the tag is signed with it, and the dialog says so.
    fw.world.stub(
        "ssh-add",
        "#!/bin/sh\necho 'sk-ssh-ed25519@openssh.com AAAAGgfixturekey12345678 daniel@yubikey'\n",
    );
    let mut cmd = fw.world.grove(&["inbox", "--json"]);
    cmd.env("SSH_AUTH_SOCK", "/nonexistent/agent.sock");
    let json = run(cmd).json();
    let item = json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == alpha_pr(&fw).as_str())
        .unwrap();
    let steps = argv(&item["next"]);
    assert_eq!(
        steps[3][..5],
        [
            "git",
            "-c",
            "gpg.format=ssh",
            "-c",
            "user.signingkey=key::sk-ssh-ed25519@openssh.com AAAAGgfixturekey12345678 daniel@yubikey"
        ]
    );
    assert_eq!(
        steps[3][5..],
        ["tag", "-s", "-m", "page-rules v1.3.0", "v1.3.0", &sha]
    );
    assert_eq!(
        item["signer"],
        "the person key: the security key in your ssh agent (sk-ssh-ed25519@openssh.com …12345678 daniel@yubikey)"
    );
}

#[test]
fn several_lands_go_together() {
    let fw = forge_world(&["cred"]);
    agent_head(&fw, "agent/alpha-build", "notes.md");
    let pr4 = inbox_item(&fw, &alpha_pr(&fw));
    let pr12 = inbox_item(&fw, &format!("pr:{}/danielnaab/tool#12", fw.github.host()));
    let (a, b) = (pr4["short"].as_str().unwrap(), pr12["short"].as_str().unwrap());
    let out = fw.grove(&["do", a, b, "--alt", "land", "--show"]);
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert_eq!(
        out.stdout.matches("alternative land: Land").count(),
        2,
        "{}",
        out.stdout
    );
    // Without a terminal they never run.
    let out = fw.grove(&["do", a, b, "--alt", "land"]);
    assert_eq!(out.code, 10, "{}", out.stdout);
}

#[test]
fn a_missing_credential_is_an_item_until_it_works() {
    let fw = forge_world(&["cat", "~/.config/grove-forge/token"]);
    std::os::unix::fs::symlink(common::which("cat"), fw.world.bin.join("cat")).unwrap();
    let json = fw.grove(&["inbox", "--json"]).json();
    let items: Vec<&serde_json::Value> = json["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "forge.credential")
        .collect();
    assert_eq!(items.len(), 2, "{json:#}");
    let forgejo = items
        .iter()
        .find(|i| i["id"] == "credential:testhost:forgejo")
        .unwrap();
    assert_eq!(forgejo["class"], "manual");
    assert_eq!(forgejo["verb"], "Add token");
    assert_eq!(forgejo["tier"], "needs_you");
    let steps = argv(&forgejo["next"]);
    assert!(
        steps[0][0].contains("read:repository, read:issue and read:user"),
        "{steps:?}"
    );
    assert!(steps[0][0].contains("/user/settings/applications"), "{steps:?}");
    assert!(
        steps[1][0].ends_with(
            "mkdir -p ~/.config/grove-forge; (umask 077; read -rs t; printf '%s\\n' \"$t\" > ~/.config/grove-forge/token)"
        ),
        "{steps:?}"
    );
    assert!(
        forgejo["title"]
            .as_str()
            .unwrap()
            .contains("credential command cat exited 1"),
        "{}",
        forgejo["title"]
    );

    // The token saved: the next refresh reads the forges, and the items end.
    let dir = fw.world.home.join(".config/grove-forge");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("token"), format!("{CREDENTIAL}\n")).unwrap();
    let json = fw.grove(&["inbox", "--json"]).json();
    assert!(
        !json["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "forge.credential"),
        "{json:#}"
    );
}

#[test]
fn a_pull_request_merged_by_a_step_leaves_the_inbox_and_the_saved_inbox_at_once() {
    let fw = forge_world(&["cred"]);
    let id = format!("pr:{}/daniel/wiki#41", fw.forgejo.host());
    let item = inbox_item(&fw, &id); // a full read: refreshes the forge, and saves the inbox
    let short = item["short"].as_str().unwrap().to_string();
    assert_eq!(argv(&item["next"]), [["grove", "open", ".", "--pr", "41"]]);

    // The forge merges it while grove's cache is still fresh (5 minutes): no open pull request in wiki any more.
    fw.forgejo.put(
        "/api/v1/repos/daniel/wiki/pulls?state=open&limit=50",
        &serde_json::json!([]),
    );
    fw.forgejo.put(
        "/api/v1/repos/issues/search?type=pulls&state=open&review_requested=true&limit=50",
        &serde_json::json!([]),
    );
    fw.world.stub("grove", "#!/bin/sh\nexit 0\n"); // the step, `grove open . --pr 41`
    fw.forgejo.take_log();
    let out = fw.grove(&["do", &short, "--execute"]);
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    // Read your writes: wiki's forge facts are read again past the cache time, and only wiki's.
    let asked = paths(&fw.forgejo);
    assert!(
        asked
            .iter()
            .any(|p| p.starts_with("/api/v1/repos/daniel/wiki/pulls")),
        "{asked:?}"
    );
    assert!(!asked.iter().any(|p| p.contains("/daniel/alpha/")), "{asked:?}");
    assert!(
        out.stdout.contains(&format!("ended: forge.pr {short}")),
        "{}",
        out.stdout
    );

    let saved = fw.grove(&["inbox", "--cached", "--json"]).json();
    assert_eq!(saved["cached"], true);
    let ids: Vec<&str> = saved["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert!(!ids.contains(&id.as_str()), "{ids:?}");
    assert!(
        ids.contains(&format!("pr:{}/daniel/alpha#4", fw.forgejo.host()).as_str()),
        "other repositories' items stay: {ids:?}"
    );
}

/// A pull request merged outside grove stays in the inbox while the forge's cache is fresh (5 minutes): `grove inbox`
/// says how old the forge's facts are, and `grove forge --refresh` reads them again.
#[test]
fn inbox_says_how_old_the_forge_facts_are_and_a_refresh_ends_a_merged_pull_request() {
    let fw = forge_world(&["cred"]);
    let id = format!("pr:{}/danielnaab/lib#9", fw.github.host());
    let has = |json: &serde_json::Value| {
        json["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["id"] == id.as_str())
    };
    assert!(has(&fw.grove(&["inbox", "--json"]).json()));

    // Merged on the forge (by hand, not through grove): it is no longer open.
    fw.github.put(
        "/api/v3/repos/danielnaab/lib/pulls?state=open&per_page=100",
        &serde_json::json!([]),
    );
    let out = fw.grove(&["inbox"]);
    let line = out
        .stdout
        .lines()
        .find(|l| l.starts_with("forge read "))
        .unwrap_or_else(|| panic!("no forge age: {}", out.stdout));
    assert!(
        line.ends_with(" ago (grove forge --refresh reads it again)"),
        "{line}"
    );
    assert!(has(&fw.grove(&["inbox", "--json"]).json()));

    assert_eq!(fw.grove(&["forge", "--refresh"]).code, 0);
    assert!(!has(&fw.grove(&["inbox", "--json"]).json()));
}

/// RFC 3339 (UTC, seconds) of `t`, as grove's state files write it.
fn rfc3339(t: std::time::SystemTime) -> String {
    let secs = t.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Howard Hinnant's civil_from_days.
    let z = i64::try_from(days).unwrap() + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// Change forge `name`'s cache file with `f`.
fn edit_cache(fw: &ForgeWorld, name: &str, f: impl FnOnce(&mut serde_json::Value)) {
    let path = fw.state().join(format!("forge/{name}.json"));
    let mut cache: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    f(&mut cache);
    std::fs::write(&path, serde_json::to_vec_pretty(&cache).unwrap()).unwrap();
}

fn cache(fw: &ForgeWorld, name: &str) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(fw.state().join(format!("forge/{name}.json"))).unwrap()).unwrap()
}

fn has_item(fw: &ForgeWorld, id: &str) -> bool {
    fw.grove(&["inbox", "--json"]).json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["id"] == id)
}

/// A closed record in the forge cache (what `grove do` writes after a merge or a land, tiers note §5, D16) outranks
/// an open list read before it, and a 304 for that list; a list fetched after it decides again: it drops the record
/// when the pull request is gone, and shows the pull request again when it was reopened. A record older than a day
/// is dropped.
#[test]
fn a_closed_record_outranks_an_older_open_list_until_a_newer_list() {
    let fw = forge_world(&["cred"]);
    let id = format!("pr:{}/danielnaab/lib#9", fw.github.host());
    assert!(has_item(&fw, &id));
    let list = "/api/v3/repos/danielnaab/lib/pulls?state=open&per_page=100";

    // Merged through grove a moment ago: the record is newer than the list grove fetched.
    let now = std::time::SystemTime::now();
    edit_cache(&fw, "github", |c| {
        c["closed"] = serde_json::json!({
            "danielnaab/lib#9": {"merged": true, "head_sha": "f".repeat(40), "observed_at": rfc3339(now)}
        });
    });
    assert!(!has_item(&fw, &id), "the closed record ends it");

    // Closed unmerged: it may be reopened, so only a list ends it. A record from the future (a clock stepped back)
    // or more than a day old hides nothing, even in a read of the cache alone.
    for (merged, at) in [
        (false, now),
        (true, now + Duration::from_secs(3600)),
        (true, now - Duration::from_secs(2 * 86_400)),
    ] {
        edit_cache(&fw, "github", |c| {
            c["closed"]["danielnaab/lib#9"] = serde_json::json!({
                "merged": merged, "head_sha": "f".repeat(40), "observed_at": rfc3339(at)
            });
        });
        assert!(has_item(&fw, &id), "merged {merged}, observed {}", rfc3339(at));
    }
    edit_cache(&fw, "github", |c| {
        c["closed"]["danielnaab/lib#9"]["observed_at"] = rfc3339(now).into();
    });
    assert!(!has_item(&fw, &id));

    // GitHub still answers the list with a 304 (its ETag has not moved): the record still outranks it.
    fw.github.take_log();
    assert_eq!(fw.grove(&["forge", "--refresh"]).code, 0);
    let log = fw.github.take_log();
    assert!(
        log.iter().any(|l| l.path == list && l.if_none_match.is_some()),
        "{log:#?}"
    );
    assert!(!has_item(&fw, &id), "a 304 does not bring it back");
    assert!(cache(&fw, "github")["closed"]["danielnaab/lib#9"].is_object());

    // Reopened: a list fetched after the record (a 200) lists it, and it shows again.
    edit_cache(&fw, "github", |c| {
        c["closed"]["danielnaab/lib#9"]["observed_at"] = rfc3339(now - Duration::from_secs(60)).into();
    });
    let mut body: serde_json::Value = {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/forge/github.json");
        let fixture: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        fixture[list]["body"].clone()
    };
    body[0]["title"] = "lib: faster parsing (reopened)".into();
    fw.github.put(list, &body);
    assert_eq!(fw.grove(&["forge", "--refresh"]).code, 0);
    assert!(has_item(&fw, &id), "a newer list shows it again");

    // A list fetched after the record without the pull request drops the record.
    edit_cache(&fw, "github", |c| {
        c["closed"] = serde_json::json!({
            "danielnaab/lib#9": {"merged": true, "head_sha": "f".repeat(40),
                                 "observed_at": rfc3339(now - Duration::from_secs(60))},
            "danielnaab/tool#12": {"merged": false, "head_sha": "", "observed_at":
                                   rfc3339(now - Duration::from_secs(2 * 86_400))}
        });
    });
    fw.github.put(list, &serde_json::json!([]));
    assert_eq!(fw.grove(&["forge", "--refresh"]).code, 0);
    assert!(!has_item(&fw, &id));
    let closed = &cache(&fw, "github")["closed"];
    assert!(
        closed.get("danielnaab/lib#9").is_none(),
        "dropped by a newer list: {closed:#}"
    );
    assert!(
        closed.get("danielnaab/tool#12").is_none(),
        "dropped after a day: {closed:#}"
    );
}

/// Read your writes needs a read that began after the write (tiers note §5): when another grove holds the forge
/// cache's lock while `grove do` reads again, a refresh that started before the steps is not taken as the read;
/// `grove do` refreshes after it.
#[test]
fn read_again_takes_no_refresh_that_started_before_the_steps() {
    let fw = forge_world(&["cred"]);
    let id = format!("pr:{}/daniel/wiki#41", fw.forgejo.host());
    let item = inbox_item(&fw, &id);
    let short = item["short"].as_str().unwrap().to_string();

    // Merged on the forge; grove's cache still lists it.
    fw.forgejo.put(
        "/api/v1/repos/daniel/wiki/pulls?state=open&limit=50",
        &serde_json::json!([]),
    );
    fw.forgejo.put(
        "/api/v1/repos/issues/search?type=pulls&state=open&review_requested=true&limit=50",
        &serde_json::json!([]),
    );
    fw.world.stub("grove", "#!/bin/sh\nexit 0\n"); // the step, `grove open . --pr 41`

    // Another grove's refresh holds the lock while the step runs...
    let lock = fw.state().join("forge/forgejo.lock");
    std::fs::write(&lock, "1\n").unwrap();
    let child = fw
        .world
        .grove(&["do", &short, "--execute"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(2500));
    fw.forgejo.take_log();
    // ...and finishes: it started before the step (its `refreshed_at` is its start), with the old list.
    edit_cache(&fw, "forgejo", |c| {
        c["refreshed_at"] = rfc3339(std::time::SystemTime::now() - Duration::from_secs(90)).into();
    });
    std::fs::remove_file(&lock).unwrap();
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{stdout}");
    let asked = paths(&fw.forgejo);
    assert!(
        asked
            .iter()
            .any(|p| p.starts_with("/api/v1/repos/daniel/wiki/pulls")),
        "grove do read wiki again itself: {asked:?}"
    );
    assert!(stdout.contains(&format!("ended: forge.pr {short}")), "{stdout}");
}

/// script(1), when it works here (it gives grove a terminal, for the `y` of a confirm class). None where it is
/// missing or cannot open a pty (the Nix build's sandbox): those tests are skipped there.
fn script() -> Option<std::path::PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join("script"))
        .find(|p| p.is_file())
        .filter(|script| {
            std::process::Command::new(script)
                .args(["-qec", "true", "/dev/null"])
                .env("SHELL", common::which("sh"))
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        })
}

/// `grove ARGS` at a terminal, answering its question with y: what the terminal showed, or None when script(1)
/// does not work here.
fn at_a_terminal(fw: &ForgeWorld, args: &str) -> Option<String> {
    let Some(script) = script() else {
        eprintln!("skipped: no working script(1), so the step itself is not run");
        return None;
    };
    let mut child = std::process::Command::new(script)
        .args([
            "-qec",
            &format!("{} {args}", env!("CARGO_BIN_EXE_grove")),
            "/dev/null",
        ])
        // A clean environment: no agent marker, as in a Rex pane, so the y is taken.
        .env_clear()
        .envs(fw.world.env())
        .env("SHELL", common::which("sh"))
        .current_dir(&fw.world.home)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().unwrap();
        std::thread::sleep(Duration::from_millis(2000));
        if stdin.write_all(b"y\n").is_err() {
            let _ = child.wait();
            eprintln!("skipped: script(1) ended early");
            return None;
        }
        // Keep the terminal open until grove is done.
        let until = Instant::now() + Duration::from_secs(30);
        while child.try_wait().unwrap().is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let out = child.wait_with_output().unwrap();
    Some(String::from_utf8_lossy(&out.stdout).replace('\r', ""))
}

/// The `grove/1` document in what a terminal showed.
fn json_in(text: &str) -> serde_json::Value {
    let at = text
        .find("{\n  \"schema\"")
        .unwrap_or_else(|| panic!("no JSON in {text}"));
    serde_json::Deserializer::from_str(&text[at..])
        .into_iter::<serde_json::Value>()
        .next()
        .unwrap()
        .unwrap()
}

/// alpha's agent pull request, green, a fast-forward: Land is Enter's action. Its short handle.
fn landable(fw: &ForgeWorld) -> String {
    let sha = agent_head(fw, "agent/alpha-build", "notes.md");
    alpha_ci(fw, &sha, "success");
    assert_eq!(fw.grove(&["forge", "--refresh"]).code, 0);
    let item = inbox_item(fw, &alpha_pr(fw));
    assert_eq!(item["verb"], "Land", "{item:#}");
    item["short"].as_str().unwrap().to_string()
}

/// alpha #4 as the forge has it, `open` or merged.
fn alpha_pull(fw: &ForgeWorld, merged: bool) -> serde_json::Value {
    let mut pull = fw
        .forgejo
        .body("/api/v1/repos/daniel/alpha/pulls/4")
        .expect("alpha #4");
    if merged {
        pull["state"] = "closed".into();
        pull["merged"] = true.into();
    }
    pull
}

/// After a Land, grove reads the pull request again past the cache; a forge that marks it merged only on the third
/// read (it had not processed the push) is read at most twice more, 1 s and 2 s later (tiers note §5).
#[test]
fn a_land_ends_its_item_when_the_forge_marks_it_merged() {
    let fw = forge_world(&["cred"]);
    let short = landable(&fw);
    fw.forgejo.sequence(
        "/api/v1/repos/daniel/alpha/pulls/4",
        &[
            alpha_pull(&fw, false),
            alpha_pull(&fw, false),
            alpha_pull(&fw, true),
        ],
    );
    fw.forgejo.take_log();
    let started = Instant::now();
    let Some(text) = at_a_terminal(&fw, &format!("do {short} --json")) else {
        return;
    };
    let json = json_in(&text);
    let result = &json["results"][0];
    assert_eq!(result["ended"], true, "{text}");
    let reread = &result["reread"][0];
    assert_eq!(
        reread["pull"],
        format!("{}/daniel/alpha#4", fw.forgejo.host()),
        "{json:#}"
    );
    assert_eq!(reread["state"], "closed", "{json:#}");
    assert_eq!(reread["merged"], true, "{json:#}");
    assert!(reread["observed_at"].is_string(), "{json:#}");
    let reads = paths(&fw.forgejo)
        .iter()
        .filter(|p| *p == "/api/v1/repos/daniel/alpha/pulls/4")
        .count();
    assert_eq!(reads, 3);
    assert!(started.elapsed() >= Duration::from_secs(3));
    // Every later read of the cache has it ended, though the forge's open list may still name it.
    assert!(!has_item(&fw, &alpha_pr(&fw)));
}

/// A Land the forge has still not marked merged after three reads: the item stays, marked done and confirming.
#[test]
fn a_land_the_forge_has_not_marked_merged_yet_says_so() {
    let fw = forge_world(&["cred"]);
    let short = landable(&fw);
    let Some(text) = at_a_terminal(&fw, &format!("do {short}")) else {
        return;
    };
    assert!(
        text.contains(&format!(
            "landed; the forge has not marked it merged yet: grove show {short}"
        )),
        "{text}"
    );
    assert!(!text.contains("still in the inbox"), "{text}");
}

/// The forge failing on the read after a Land: nothing is recorded, the item stays with its `acted` mark, and
/// `grove do` says why and what helps. The step's own exit decides grove's.
#[test]
fn a_land_whose_pull_request_cannot_be_read_again_says_why() {
    let fw = forge_world(&["cred"]);
    let short = landable(&fw);
    fw.forgejo
        .set("/api/v1/repos/daniel/alpha/pulls/4", Override::Status(500));
    let Some(text) = at_a_terminal(&fw, &format!("do {short}")) else {
        return;
    };
    assert!(text.contains("could not read daniel/alpha#4 again"), "{text}");
    assert!(text.contains("  try: grove forge --refresh"), "{text}");
    assert!(!cache(&fw, "forgejo")["closed"].is_object());
    let saved = fw.grove(&["inbox", "--cached", "--json"]).json();
    let item = saved["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == alpha_pr(&fw).as_str())
        .unwrap_or_else(|| panic!("still in the saved inbox: {saved:#}"));
    assert_eq!(item["acted"]["class"], "push", "{item:#}");
}
