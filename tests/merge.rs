//! Merge on pull requests (`docs/concepts/reserved-steps.md` §1), against the fake forges
//! (`tests/support/fake_forge.rs`), with stub `gh`, `fj` and `grove` on `PATH` that record their argv. No test reaches
//! a real forge, and no forge write is ever sent: the fake forge answers anything but `GET` with 405, and its log is
//! checked.
//!
//! The world: the fixture world's alpha (Forgejo, a bare remote, so its agent pull request #4 has a real head) and
//! lib (GitHub; its pull request #9 from `feature/parse` requests your review, with a real head made here).

mod common;
#[path = "support/fake_forge.rs"]
mod fake_forge;

use std::time::Duration;

use common::{Run, World, run};
use fake_forge::{FakeForge, Override};
use serde_json::{Value, json};

const CREDENTIAL: &str = "fixture-credential-0123456789";

struct MergeWorld {
    world: World,
    forgejo: FakeForge,
    github: FakeForge,
    /// alpha #4's head.
    alpha: String,
    /// lib #9's head.
    lib: String,
}

impl MergeWorld {
    fn grove(&self, args: &[&str]) -> Run {
        let out = run(self.world.grove(args));
        assert!(!out.stdout.contains(CREDENTIAL) && !out.stderr.contains(CREDENTIAL));
        out
    }

    fn item(&self, id: &str) -> Value {
        let json = self.grove(&["inbox", "--json"]).json();
        json["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == id)
            .cloned()
            .unwrap_or_else(|| panic!("no {id} in {json:#}"))
    }

    fn alpha_id(&self) -> String {
        format!("pr:{}/daniel/alpha#4", self.forgejo.host())
    }

    fn lib_id(&self) -> String {
        format!("pr:{}/danielnaab/lib#9", self.github.host())
    }

    /// alpha's `main` branch protection.
    fn protect(&self, approvals: u64, whitelist: Option<&[&str]>) {
        self.protect_rule("main", approvals, whitelist);
    }

    /// alpha's one branch protection rule, named `rule` (a branch, or a glob).
    fn protect_rule(&self, rule: &str, approvals: u64, whitelist: Option<&[&str]>) {
        self.forgejo.put(
            "/api/v1/repos/daniel/alpha/branch_protections",
            &json!([{
                "rule_name": rule, "branch_name": "", "required_approvals": approvals,
                "enable_merge_whitelist": whitelist.is_some(),
                "merge_whitelist_usernames": whitelist.unwrap_or_default(),
            }]),
        );
    }

    fn approve(&self, at: &str) {
        self.forgejo.put(
            "/api/v1/repos/daniel/alpha/pulls/4/reviews?limit=50",
            &json!([
                {"id": 1, "state": "APPROVED", "official": true, "stale": false, "dismissed": false,
                 "commit_id": at, "user": {"login": "daniel"}},
                {"id": 2, "state": "APPROVED", "official": false, "stale": false, "dismissed": false,
                 "commit_id": at, "user": {"login": "someone"}}
            ]),
        );
    }

    /// The steps the stubs recorded, one argv per line.
    fn ran(&self) -> String {
        std::fs::read_to_string(self.world.root.join("ran")).unwrap_or_default()
    }

    /// Refresh the forges past the cache (as a person would with `grove forge --refresh`).
    fn refresh(&self) {
        assert_eq!(self.grove(&["forge", "--refresh"]).code, 0);
    }
}

/// The world, with alpha #4 green at a real head (`notes.md`, or `file`) and lib #9 green at a real head.
fn merge_world(file: &str) -> MergeWorld {
    let world = World::build();
    let forgejo = FakeForge::start("forgejo", "token", CREDENTIAL, false);
    let github = FakeForge::start("github", "Bearer", CREDENTIAL, true);

    // lib on GitHub: main and the pull request's head are real commits here, as a fetch would leave them.
    let lib = world.src("lib");
    std::fs::create_dir_all(&lib).unwrap();
    world.git(&lib, &["init", "-q", "-b", "main"]);
    std::fs::write(lib.join("README"), "lib\n").unwrap();
    world.git(&lib, &["add", "README"]);
    world.git(&lib, &["commit", "-q", "-m", "lib"]);
    world.git(
        &lib,
        &["remote", "add", "origin", "git@github.com:danielnaab/lib.git"],
    );
    world.git(&lib, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    world.git(&lib, &["update-ref", "refs/remotes/origin/trunk", "HEAD"]);
    world.git(
        &lib,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/trunk",
        ],
    );
    world.git(&lib, &["switch", "-q", "-c", "feature/parse"]);
    std::fs::write(lib.join("parse.rs"), "fn parse() {}\n").unwrap();
    world.git(&lib, &["add", "parse.rs"]);
    world.git(&lib, &["commit", "-q", "-m", "faster parsing"]);
    world.git(&lib, &["update-ref", "refs/remotes/origin/feature/parse", "HEAD"]);
    world.git(&lib, &["switch", "-q", "main"]);
    let lib_sha = world
        .git(&lib, &["rev-parse", "feature/parse"])
        .trim()
        .to_string();
    github.replace(&"f".repeat(40), &lib_sha);

    // alpha on Forgejo: the agent's branch pushed to alpha's remote and fetched.
    let alpha = world.src("alpha");
    world.git(&alpha, &["fetch", "-q", "origin"]);
    world.git(
        &alpha,
        &["switch", "-q", "-c", "agent/alpha-build", "origin/main"],
    );
    std::fs::create_dir_all(alpha.join(file).parent().unwrap()).unwrap();
    std::fs::write(alpha.join(file), "an agent's change\n").unwrap();
    world.git(&alpha, &["add", file]);
    world.git(&alpha, &["commit", "-q", "-m", "an agent's change"]);
    world.git(&alpha, &["push", "-q", "origin", "agent/alpha-build"]);
    world.git(&alpha, &["switch", "-q", "main"]);
    world.git(&alpha, &["fetch", "-q", "origin"]);
    let alpha_sha = world
        .git(&alpha, &["rev-parse", "agent/alpha-build"])
        .trim()
        .to_string();
    forgejo.replace(&"b".repeat(40), &alpha_sha);
    forgejo.put(
        &format!("/api/v1/repos/daniel/alpha/commits/{alpha_sha}/status"),
        &json!({"sha": alpha_sha, "state": "success", "statuses": [{"context": "check / test (pull_request)",
                 "status": "success", "target_url": "https://git.example.org/daniel/alpha/actions/runs/22"}],
                 "total_count": 1}),
    );

    world.stub("cred", &format!("#!/bin/sh\necho {CREDENTIAL}\n"));
    let log = world.root.join("ran");
    for tool in ["gh", "fj", "grove"] {
        world.stub(
            tool,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"{tool} $*\" >> {}\nexit 0\n",
                log.display()
            ),
        );
    }
    let ws = world.home.join(".workstation");
    let toml = ws.join("grove/grove.toml");
    world.git(&ws, &["checkout", "-q", "--", "grove/grove.toml"]);
    let mut text = std::fs::read_to_string(&toml).unwrap();
    let _ = std::fmt::Write::write_fmt(
        &mut text,
        format_args!(
            "\n[forges.forgejo]\nkind = \"forgejo\"\nurl = \"{}\"\nhosts = [\"git.example.org\"]\nowners = [\"daniel\"]\n\
             skip = [\"@infra\"]\ncredential = [\"cred\"]\n\n[forges.github]\nkind = \"github\"\nurl = \"{}\"\n\
             hosts = [\"github.com\"]\nowners = [\"danielnaab\"]\ncredential = [\"cred\"]\n",
            forgejo.url(),
            github.url()
        ),
    );
    std::fs::write(&toml, text).unwrap();
    world.git(&ws, &["commit", "-q", "-am", "grove: forges"]);
    MergeWorld {
        world,
        forgejo,
        github,
        alpha: alpha_sha,
        lib: lib_sha,
    }
}

fn argv(steps: &Value) -> Vec<Vec<String>> {
    steps
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            s["argv"]
                .as_array()
                .unwrap()
                .iter()
                .map(|w| w.as_str().unwrap().to_string())
                .collect()
        })
        .collect()
}

fn alt<'a>(item: &'a Value, key: &str) -> Option<&'a Value> {
    item["alternatives"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["key"] == key))
}

fn keys(item: &Value) -> Vec<&str> {
    item["alternatives"]
        .as_array()
        .map(|a| a.iter().map(|x| x["key"].as_str().unwrap()).collect())
        .unwrap_or_default()
}

#[test]
#[allow(clippy::too_many_lines)] // the approval gate, then the approval, then the steps: one story
fn an_approval_gated_merge_waits_for_your_approval_then_offers_the_forgejo_steps() {
    let mw = merge_world("notes.md");
    mw.protect(1, Some(&["daniel"]));
    mw.forgejo
        .put("/api/v1/repos/daniel/alpha/pulls/4/reviews?limit=50", &json!([]));

    // Required approvals and none given: Enter opens the pull request, and there is no Merge.
    let item = mw.item(&mw.alpha_id());
    assert_eq!(item["verb"], "Open PR", "{item:#}");
    let merge = &item["facts"]["merge"]["value"];
    assert_eq!(merge["merger"], "you");
    assert_eq!(merge["ready"], false);
    assert_eq!(merge["approvals"], json!({"required": 1, "have": 0}));
    assert!(alt(&item, "merge").is_none(), "{item:#}");
    assert!(alt(&item, "land").is_some(), "Land stays in the menu");
    let sentence = item["sentence"].as_str().unwrap();
    assert!(
        sentence.contains("It needs your approval in the browser first (requires 1)"),
        "{sentence}"
    );

    // An official approval at the head (and one that is not official, which does not count): Merge is Enter's.
    mw.approve(&mw.alpha);
    mw.refresh();
    let item = mw.item(&mw.alpha_id());
    assert_eq!(item["verb"], "Merge", "{item:#}");
    assert_eq!(item["class"], "merge");
    let merge = &item["facts"]["merge"]["value"];
    assert_eq!(merge["approvals"], json!({"required": 1, "have": 1}));
    let why: Vec<&str> = merge["why"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap())
        .collect();
    assert_eq!(
        why,
        [
            "main requires 1 approval",
            "the merge whitelist does not name bot"
        ]
    );
    let alpha = mw.world.src("alpha").display().to_string();
    let host = mw.forgejo.host();
    assert_eq!(
        argv(&item["next"]),
        [
            vec!["grove", "forge", &alpha, "--pr", "4", "--expect-head", &mw.alpha],
            vec![
                "fj",
                "-H",
                &host,
                "pr",
                "merge",
                "daniel/alpha#4",
                "--method",
                "merge"
            ],
            vec![
                "grove",
                "forge",
                &alpha,
                "--pr",
                "4",
                "--expect-merged",
                &mw.alpha
            ],
        ]
    );
    let classes: Vec<&str> = item["next"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["class"].as_str().unwrap())
        .collect();
    assert_eq!(classes, ["read", "merge", "read"]);
    let home = mw.world.home.display().to_string();
    assert!(
        item["next"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["cwd"] == home.as_str())
    );
    assert_eq!(item["merges"]["style"], "merge commit");
    assert_eq!(item["merges"]["head_sha"], mw.alpha.as_str());
    assert_eq!(keys(&item), ["open", "land"]);

    // `grove show` lists the three steps; the dialog shows what merges.
    let short = item["short"].as_str().unwrap();
    let shown = mw.grove(&["show", short]);
    assert!(
        shown.stdout.contains("pr merge 'daniel/alpha#4' --method merge"),
        "{}",
        shown.stdout
    );
    let shown = mw.grove(&["do", short, "--show"]);
    assert_eq!(shown.code, 0, "{}", shown.stderr);
    assert!(
        shown.stdout.contains(&format!(
            "  merges  {host}/daniel/alpha #4 into main at {}",
            mw.alpha
        )),
        "{}",
        shown.stdout
    );

    // Without a terminal a merge never runs, with --execute or without: exit 10, and nothing ran.
    for args in [vec!["do", short], vec!["do", short, "--execute"]] {
        let out = mw.grove(&args);
        assert_eq!(out.code, 10, "{}", out.stdout);
        assert!(
            out.stdout.contains("merge steps need a fresh y"),
            "{}",
            out.stdout
        );
    }
    assert_eq!(mw.ran(), "");
    assert!(mw.forgejo.log().iter().all(|l| l.method == "GET"));
}

#[test]
fn the_merge_whitelist_says_whose_merge_it_is() {
    let mw = merge_world("notes.md");
    // A whitelist without the author: yours, and Enter merges.
    mw.protect(0, Some(&["daniel"]));
    let item = mw.item(&mw.alpha_id());
    assert_eq!(item["facts"]["merge"]["value"]["merger"], "you");
    assert_eq!(item["verb"], "Merge");

    // With the author: an agent may merge it. Land stays Enter's, with Merge in the menu. (The protection is cached
    // a day: a new grove forge cache reads it again.)
    mw.protect(0, Some(&["daniel", "bot"]));
    std::fs::remove_dir_all(mw.world.home.join(".local/state/grove/forge")).unwrap();
    mw.forgejo.take_log();
    let item = mw.item(&mw.alpha_id());
    let merge = &item["facts"]["merge"]["value"];
    assert_eq!(merge["merger"], "agent", "{merge:#}");
    assert_eq!(merge["approvals"], Value::Null);
    assert_eq!(item["verb"], "Land");
    assert!(alt(&item, "merge").is_some(), "{item:#}");
    assert!(
        item["sentence"]
            .as_str()
            .unwrap()
            .contains("An agent may merge this; Merge is in the menu"),
        "{}",
        item["sentence"]
    );
    // No approval required: the reviews are not read.
    assert!(!mw.forgejo.log().iter().any(|l| l.path.contains("/reviews")));
}

#[test]
fn an_unreadable_protection_makes_the_merge_yours() {
    let mw = merge_world("notes.md");
    mw.forgejo.set(
        "/api/v1/repos/daniel/alpha/branch_protections",
        Override::Status(403),
    );
    let item = mw.item(&mw.alpha_id());
    let merge = &item["facts"]["merge"]["value"];
    assert_eq!(merge["merger"], "you");
    assert!(
        merge["why"]
            .as_array()
            .unwrap()
            .contains(&json!("protection unknown")),
        "{merge:#}"
    );
    assert!(merge["protection"]["unknown"].is_string(), "{merge:#}");
    assert_eq!(item["verb"], "Merge");
}

#[test]
fn an_authority_path_makes_merge_a_deliberate_choice() {
    let mw = merge_world("grants.json");
    mw.protect(0, Some(&["daniel", "bot"]));
    let item = mw.item(&mw.alpha_id());
    let merge = &item["facts"]["merge"]["value"];
    assert_eq!(merge["merger"], "you");
    assert!(
        merge["why"]
            .as_array()
            .unwrap()
            .contains(&json!("touches authority paths")),
        "{merge:#}"
    );
    assert_eq!(item["verb"], "Open PR");
    assert_eq!(
        item["facts"]["land"]["value"]["authority_paths"],
        json!(["grants.json"])
    );
    assert!(alt(&item, "merge").is_some(), "{item:#}");
}

#[test]
fn no_merge_for_a_draft_pending_ci_or_a_repository_without_merge_commits() {
    let mw = merge_world("notes.md");
    mw.protect(0, Some(&["daniel"]));
    assert_eq!(mw.item(&mw.alpha_id())["verb"], "Merge");

    // Merge commits not allowed.
    mw.forgejo.put(
        "/api/v1/repos/daniel/alpha",
        &json!({"allow_merge_commits": false, "default_branch": "main", "full_name": "daniel/alpha"}),
    );
    std::fs::remove_dir_all(mw.world.home.join(".local/state/grove/forge")).unwrap();
    let item = mw.item(&mw.alpha_id());
    assert_ne!(item["verb"], "Merge");
    assert!(alt(&item, "merge").is_none());
    assert!(
        item["sentence"]
            .as_str()
            .unwrap()
            .contains("This repository allows no merge commits: merge in the browser."),
        "{}",
        item["sentence"]
    );

    // CI pending: no candidate, no merge fact.
    mw.forgejo.put(
        &format!("/api/v1/repos/daniel/alpha/commits/{}/status", mw.alpha),
        &json!({"sha": mw.alpha, "state": "pending", "statuses": [{"context": "c", "status": "pending"}]}),
    );
    mw.refresh();
    let item = mw.item(&mw.alpha_id());
    assert!(item["facts"].get("merge").is_none(), "{item:#}");
    assert!(alt(&item, "merge").is_none());

    // CI none (no statuses): not green, no Merge.
    mw.forgejo.put(
        &format!("/api/v1/repos/daniel/alpha/commits/{}/status", mw.alpha),
        &json!({"sha": mw.alpha, "state": "", "statuses": null}),
    );
    mw.refresh();
    let item = mw.item(&mw.alpha_id());
    assert!(item["facts"].get("merge").is_none(), "{item:#}");
}

#[test]
fn github_merges_in_one_step_guarded_by_the_head() {
    let mw = merge_world("notes.md");
    let item = mw.item(&mw.lib_id());
    assert_eq!(item["verb"], "Merge", "{item:#}");
    let merge = &item["facts"]["merge"]["value"];
    assert_eq!(merge["merger"], "you");
    assert_eq!(merge["why"], json!(["a person's pull request"]));
    assert_eq!(item["facts"]["pull"]["value"]["mergeable"], true);
    let repo = format!("{}/danielnaab/lib", mw.github.host());
    assert_eq!(
        argv(&item["next"]),
        [vec![
            "gh",
            "pr",
            "merge",
            "9",
            "--repo",
            &repo,
            "--merge",
            "--match-head-commit",
            &mw.lib
        ]]
    );

    // GitHub has not computed mergeable yet (null): not ready, read again next refresh.
    mw.github.put(
        "/api/v3/repos/danielnaab/lib/pulls/9",
        &json!({"number": 9, "state": "open", "merged": false, "mergeable": null, "mergeable_state": "unknown",
                "draft": false, "head": {"ref": "feature/parse", "sha": mw.lib}, "base": {"ref": "main"},
                "user": {"login": "contributor"}}),
    );
    mw.refresh();
    let item = mw.item(&mw.lib_id());
    assert_eq!(item["facts"]["merge"]["value"]["mergeable"], Value::Null);
    assert_eq!(item["facts"]["merge"]["value"]["ready"], false);
    assert_ne!(item["verb"], "Merge");
    assert!(alt(&item, "merge").is_none());
}

#[test]
fn grove_do_reads_a_merge_again_past_the_cache_and_refuses_a_moved_head() {
    let mw = merge_world("notes.md");
    mw.protect(0, Some(&["daniel"]));
    let item = mw.item(&mw.alpha_id());
    assert_eq!(item["verb"], "Merge");
    let (short, rev) = (
        item["short"].as_str().unwrap().to_string(),
        item["rev"].as_str().unwrap().to_string(),
    );

    // The head moves on the forge while grove's cache is fresh (5 minutes).
    let moved = "c".repeat(40);
    mw.forgejo.replace(&mw.alpha, &moved);
    mw.forgejo.take_log();
    let out = mw.grove(&["do", &short, "--rev", &rev, "--show"]);
    assert_eq!(out.code, 10, "{}{}", out.stdout, out.stderr);
    assert!(out.stdout.contains("it changed since rev"), "{}", out.stdout);
    // It was read past the cache: alpha's pull requests were asked for again.
    assert!(
        mw.forgejo
            .log()
            .iter()
            .any(|l| l.path.starts_with("/api/v1/repos/daniel/alpha/pulls?")),
        "{:#?}",
        mw.forgejo.log()
    );
    assert_eq!(mw.ran(), "", "nothing ran");
}

#[test]
fn several_merges_and_lands_go_together_under_one_y() {
    let mw = merge_world("notes.md");
    mw.protect(0, Some(&["daniel"]));
    let a = mw.item(&mw.alpha_id());
    let b = mw.item(&mw.lib_id());
    assert_eq!(
        (a["verb"].as_str(), b["verb"].as_str()),
        (Some("Merge"), Some("Merge"))
    );
    let (a, b) = (a["short"].as_str().unwrap(), b["short"].as_str().unwrap());
    let out = mw.grove(&["do", a, b, "--show"]);
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert_eq!(out.stdout.matches("  merges  ").count(), 2, "{}", out.stdout);
    // `--alt merge` names the same Merges.
    let out = mw.grove(&["do", a, b, "--alt", "merge", "--show"]);
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    // Without a terminal they never run.
    let out = mw.grove(&["do", a, b]);
    assert_eq!(out.code, 10, "{}", out.stdout);
    assert_eq!(mw.ran(), "");

    // At a terminal (script(1) gives grove one), one y runs both, each re-derived just before its steps.
    // Skipped where script(1) is missing or cannot open a pty (the Nix build's sandbox).
    let Some(script) = script() else {
        eprintln!("skipped: no working script(1), so the merges themselves are not run");
        return;
    };
    let mut child = std::process::Command::new(script)
        .args([
            "-qec",
            &format!("{} do {a} {b}", env!("CARGO_BIN_EXE_grove")),
            "/dev/null",
        ])
        // A clean environment: no agent marker (CLAUDECODE, CODEX_SANDBOX, POT, POT_POLICY), as in a Rex pane, so
        // the y is taken.
        .env_clear()
        .envs(mw.world.env())
        .env("SHELL", common::which("sh"))
        .current_dir(&mw.world.home)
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
            return;
        }
        std::thread::sleep(Duration::from_millis(4000));
    }
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("merge 2 pull requests on testhost (merge)"),
        "{text}"
    );
    let alpha = mw.world.src("alpha").display().to_string();
    let repo = format!("{}/danielnaab/lib", mw.github.host());
    let ran = mw.ran();
    let ran: Vec<&str> = ran.lines().collect();
    assert_eq!(
        ran,
        [
            format!("grove forge {alpha} --pr 4 --expect-head {}", mw.alpha),
            format!(
                "fj -H {} pr merge daniel/alpha#4 --method merge",
                mw.forgejo.host()
            ),
            format!("grove forge {alpha} --pr 4 --expect-merged {}", mw.alpha),
            format!(
                "gh pr merge 9 --repo {repo} --merge --match-head-commit {}",
                mw.lib
            ),
        ],
        "{text}"
    );
    assert!(
        mw.forgejo
            .log()
            .iter()
            .chain(&mw.github.log())
            .all(|l| l.method == "GET")
    );
}

/// script(1), when it works here.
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

#[test]
fn expect_head_and_expect_merged_check_one_pull_request_past_the_cache() {
    let mw = merge_world("notes.md");
    let sha = mw.alpha.clone();
    let ok = mw.grove(&["forge", "alpha", "--pr", "4", "--expect-head", &sha]);
    assert_eq!(ok.code, 0, "{}{}", ok.stdout, ok.stderr);
    assert!(ok.stdout.contains("daniel/alpha#4: open at"), "{}", ok.stdout);

    // The head moves: exit 10, and what differs.
    mw.forgejo.replace(&sha, &"c".repeat(40));
    let moved = mw.grove(&["forge", "alpha", "--pr", "4", "--expect-head", &sha]);
    assert_eq!(moved.code, 10, "{}{}", moved.stdout, moved.stderr);
    assert!(
        moved.stderr.starts_with(&format!(
            "grove: daniel/alpha#4 moved: its head is ccccccc, not {}",
            &sha[..7]
        )),
        "{}",
        moved.stderr
    );
    let json = mw.grove(&["forge", "alpha", "--pr", "4", "--expect-head", &sha, "--json"]);
    assert_eq!(json.code, 10);
    assert_eq!(json.json()["ok"], false);

    // The forge cannot be read: exit 1.
    mw.forgejo
        .set("/api/v1/repos/daniel/alpha/pulls/4", Override::Status(503));
    let down = mw.grove(&["forge", "alpha", "--pr", "4", "--expect-head", &sha]);
    assert_eq!(down.code, 1, "{}{}", down.stdout, down.stderr);
    assert!(
        down.stderr
            .starts_with("grove: cannot read pull request #4 of alpha"),
        "{}",
        down.stderr
    );

    // Merged (fixture #2): its merge commit's parents include the head, or loudly not.
    let merged = mw.grove(&["forge", "alpha", "--pr", "2", "--expect-merged", &"7".repeat(40)]);
    assert_eq!(merged.code, 0, "{}{}", merged.stdout, merged.stderr);
    let other = mw.grove(&["forge", "alpha", "--pr", "2", "--expect-merged", &"8".repeat(40)]);
    assert_eq!(other.code, 10);
    assert!(other.stderr.contains("merged ANOTHER HEAD"), "{}", other.stderr);
    // An open pull request is not merged.
    mw.forgejo.clear();
    let open = mw.grove(&["forge", "alpha", "--pr", "3", "--expect-merged", &"a".repeat(40)]);
    assert_eq!(open.code, 10);
    assert!(
        open.stderr.contains("is not merged (it is open)"),
        "{}",
        open.stderr
    );
}

/// `docs/reference/cli/merge.md`, against the fake forges.
#[test]
fn merge_transcript() {
    let mw = merge_world("notes.md");
    mw.protect(1, Some(&["daniel"]));
    mw.approve(&mw.alpha);
    let cases = trycmd::TestCases::new();
    cases.register_bin("grove", mw.world.grove_bin());
    for (key, value) in mw.world.env() {
        cases.env(key, value);
    }
    cases
        .insert_var("[HOME]", mw.world.home.display().to_string())
        .unwrap()
        .insert_var("[FORGEJO]", mw.forgejo.host())
        .unwrap()
        .insert_var("[GITHUB]", mw.github.host())
        .unwrap()
        .insert_var("[ALPHA]", mw.alpha.clone())
        .unwrap()
        .insert_var("[LIB]", mw.lib.clone())
        .unwrap();
    cases.case("docs/reference/cli/merge.md").run();
}

/// What grove must not change in a checkout: HEAD, every ref, the index's bytes and the working tree's state.
fn fingerprint(mw: &MergeWorld, name: &str) -> String {
    let dir = mw.world.src(name);
    let index = mw.world.git(
        &dir,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    );
    format!(
        "{}{}{:?}{}",
        mw.world.git(&dir, &["rev-parse", "HEAD"]),
        mw.world.git(&dir, &["for-each-ref"]),
        std::fs::read(index.trim()).unwrap(),
        mw.world
            .git(&dir, &["status", "--porcelain", "--untracked-files=all"]),
    )
}

#[test]
fn reading_merges_and_checking_them_change_no_repository() {
    let mw = merge_world("notes.md");
    let before: Vec<String> = ["alpha", "lib"].iter().map(|n| fingerprint(&mw, n)).collect();
    let item = mw.item(&mw.alpha_id());
    let short = item["short"].as_str().unwrap().to_string();
    for args in [
        vec!["inbox"],
        vec!["show", &short],
        vec!["do", &short, "--show"],
        vec!["forge", "alpha", "--pr", "4", "--expect-head", &mw.alpha],
        vec!["forge", "alpha", "--pr", "2", "--expect-merged", &"7".repeat(40)],
    ] {
        mw.grove(&args);
    }
    let after: Vec<String> = ["alpha", "lib"].iter().map(|n| fingerprint(&mw, n)).collect();
    assert_eq!(before, after);
    assert_eq!(mw.ran(), "");
    assert!(
        mw.forgejo
            .log()
            .iter()
            .chain(&mw.github.log())
            .all(|l| l.method == "GET")
    );
}

#[test]
fn a_glob_rule_protects_the_base_and_no_matching_rule_makes_the_merge_yours() {
    let mw = merge_world("notes.md");
    let cache = mw.world.home.join(".local/state/grove/forge");
    // Forgejo rule names may be globs: `ma*` protects main, and its whitelist names the author.
    mw.protect_rule("ma*", 0, Some(&["daniel", "bot"]));
    let item = mw.item(&mw.alpha_id());
    assert_eq!(item["facts"]["merge"]["value"]["merger"], "agent", "{item:#}");

    // Rules that protect other branches only: none matches main, so it fails closed.
    mw.protect_rule("release/*", 0, Some(&["daniel", "bot"]));
    std::fs::remove_dir_all(&cache).unwrap();
    let item = mw.item(&mw.alpha_id());
    let merge = &item["facts"]["merge"]["value"];
    assert_eq!(merge["merger"], "you", "{merge:#}");
    assert!(
        merge["why"]
            .as_array()
            .unwrap()
            .contains(&json!("no protection rule matches main")),
        "{merge:#}"
    );

    // No rules at all: no gate.
    mw.forgejo
        .put("/api/v1/repos/daniel/alpha/branch_protections", &json!([]));
    std::fs::remove_dir_all(&cache).unwrap();
    let item = mw.item(&mw.alpha_id());
    assert_eq!(item["facts"]["merge"]["value"]["merger"], "agent", "{item:#}");
}

#[test]
fn a_merge_whose_forge_facts_cannot_be_read_again_runs_nothing() {
    let mw = merge_world("notes.md");
    mw.protect(0, Some(&["daniel"]));
    let item = mw.item(&mw.alpha_id());
    assert_eq!(item["verb"], "Merge");
    let short = item["short"].as_str().unwrap().to_string();
    // The forge fails now; the cache still holds the facts it showed.
    mw.forgejo.set("*", Override::Status(503));
    let out = mw.grove(&["do", &short, "--show"]);
    assert_eq!(out.code, 10, "{}{}", out.stdout, out.stderr);
    assert!(
        out.stdout.contains("could not read its forge facts again"),
        "{}",
        out.stdout
    );
    assert_eq!(mw.ran(), "");
}

#[test]
fn an_agent_marker_refuses_every_confirm_class() {
    let mw = merge_world("notes.md");
    mw.protect(0, Some(&["daniel"]));
    let item = mw.item(&mw.alpha_id());
    let short = item["short"].as_str().unwrap().to_string();
    for marker in ["CLAUDECODE", "CODEX_SANDBOX", "POT"] {
        // A merge, and a Land (push).
        for args in [
            vec!["do", short.as_str()],
            vec!["do", short.as_str(), "--alt", "land"],
        ] {
            let mut cmd = mw.world.grove(&args);
            cmd.env(marker, "1");
            let out = run(cmd);
            assert_eq!(out.code, 10, "{marker} {args:?}: {}{}", out.stdout, out.stderr);
            assert!(
                out.stdout.contains(&format!("an agent marker is set ({marker})")),
                "{}",
                out.stdout
            );
        }
    }
    // --show still shows; nothing ran.
    let mut cmd = mw.world.grove(&["do", &short, "--show"]);
    cmd.env("CLAUDECODE", "1");
    assert_eq!(run(cmd).code, 0);
    assert_eq!(mw.ran(), "");
}

#[test]
fn a_y_on_stdin_does_not_answer_only_the_terminal_does() {
    let mw = merge_world("notes.md");
    mw.protect(0, Some(&["daniel"]));
    let item = mw.item(&mw.alpha_id());
    assert_eq!(item["verb"], "Merge");
    let short = item["short"].as_str().unwrap().to_string();
    let Some(script) = script() else {
        eprintln!("skipped: no working script(1)");
        return;
    };
    // grove's stdin is a file holding y, inside a terminal (script's pty) that also gets a y: neither runs it. The
    // answer is read from /dev/tty, and a confirm class needs stdin to be that terminal.
    let yes = mw.world.root.join("yes");
    std::fs::write(&yes, "y\n").unwrap();
    let out = std::process::Command::new(script)
        .args([
            "-qec",
            &format!("{} do {short} < {}", env!("CARGO_BIN_EXE_grove"), yes.display()),
            "/dev/null",
        ])
        .env_clear()
        .envs(mw.world.env())
        .env("SHELL", common::which("sh"))
        .current_dir(&mw.world.home)
        .stdin(std::fs::File::open(&yes).unwrap())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert_ne!(out.status.code(), Some(0), "{text}");
    assert!(text.contains("not run"), "{text}");
    assert_eq!(mw.ran(), "", "{text}");
}

/// After `grove do` merges a pull request, it reads that pull request again past the cache and records it closed
/// in the forge cache, so the item ends at once: though GitHub still answers the open list with a 304 (tiers note
/// §5, D16).
#[test]
fn a_merge_ends_its_item_at_once_though_the_open_list_is_unchanged() {
    let mw = merge_world("notes.md");
    let item = mw.item(&mw.lib_id());
    assert_eq!(item["verb"], "Merge", "{item:#}");
    let short = item["short"].as_str().unwrap().to_string();

    // `gh pr merge` merges it in the fake forge: the pull request is closed and merged; the open list is as it was.
    let mut merged = mw.github.body("/api/v3/repos/danielnaab/lib/pulls/9").unwrap();
    merged["state"] = "closed".into();
    merged["merged"] = true.into();
    mw.github
        .stage("merge", &[("/api/v3/repos/danielnaab/lib/pulls/9", merged)]);
    mw.world.stub(
        "gh",
        &format!(
            "#!{}\nprintf '%s\\n' \"gh $*\" >> {}\nexec 3<>/dev/tcp/127.0.0.1/{}\n\
             printf 'GET /__fake/apply/merge HTTP/1.1\\r\\nHost: fake\\r\\nConnection: close\\r\\n\\r\\n' >&3\n\
             while IFS= read -r -u 3 _; do :; done\n",
            common::which("bash").display(),
            mw.world.root.join("ran").display(),
            mw.github.port
        ),
    );
    let Some(script) = script() else {
        eprintln!("skipped: no working script(1), so the merge itself is not run");
        return;
    };
    let mut child = std::process::Command::new(script)
        .args([
            "-qec",
            &format!("{} do {short}", env!("CARGO_BIN_EXE_grove")),
            "/dev/null",
        ])
        .env_clear()
        .envs(mw.world.env())
        .env("SHELL", common::which("sh"))
        .current_dir(&mw.world.home)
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
            return;
        }
        let until = std::time::Instant::now() + Duration::from_secs(30);
        while child.try_wait().unwrap().is_none() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(mw.ran().starts_with("gh pr merge 9"), "{text}");
    assert!(
        text.contains(&format!("ended: forge.pr {short} is no longer in the inbox")),
        "{text}"
    );
    // The open list was revalidated (a 304), and the closed record outranks it in every later read of the cache.
    assert!(mw.github.log().iter().any(|l| l.path
        == "/api/v3/repos/danielnaab/lib/pulls?state=open&per_page=100"
        && l.if_none_match.is_some()));
    let json = mw.grove(&["inbox", "--json"]).json();
    assert!(
        json["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["id"] != mw.lib_id().as_str()),
        "{json:#}"
    );
}
