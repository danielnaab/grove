//! Asks (`docs/concepts/reserved-steps.md` §3, `docs/reference/cli/ask.md`): what a transcript cannot show, because
//! an ask's id carries the day it was filed and its `expires` must be within 7 days of now, and its steps name the
//! fixture world's paths.

mod common;

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, SystemTime};

use common::{Run, World, run};
use serde_json::{Value, json};

/// RFC 3339, UTC, as grove writes times: `now + secs` (negative: in the past).
fn at(secs: i64) -> String {
    let now = i64::try_from(
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
    .unwrap();
    let t = now + secs;
    let days = t.div_euclid(86_400);
    let rem = t.rem_euclid(86_400);
    let (y, m, d) = civil(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Days since 1970-01-01 to (year, month, day) (Howard Hinnant's algorithm).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn today() -> String {
    at(0)[..10].to_string()
}

const DAY: i64 = 86_400;

/// An ask with one step, `git --version` in HOME, declared `local`.
fn ask(world: &World, slug: &str) -> Value {
    json!({
        "ask": 1,
        "slug": slug,
        "title": "Attach pot v0.11.1's release files",
        "why": "The v0.11.1 release has no tarball.",
        "requested_by": { "agent": "claude", "thread": "notebook/tasks/2026-12/grove-inbox-cleanup.md" },
        "host": "testhost",
        "steps": [
            { "argv": ["git", "--version"], "cwd": world.home.display().to_string(), "class": "local" }
        ],
        "ends_when": { "ran": true },
        "expires": at(2 * DAY),
    })
}

/// Writes BYTES to the child's stdin and closes it. The child may refuse (`POT_POLICY`, an agent marker, a bad
/// argument) and exit before it reads them: the write then meets a closed pipe, which is the refusal under test,
/// not a failure of the test.
fn feed(child: &mut std::process::Child, bytes: &[u8]) {
    match child.stdin.take().unwrap().write_all(bytes) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => {}
        Err(e) => panic!("writing to the child's stdin: {e}"),
    }
}

fn add_with(world: &World, ask: &Value, env: &[(&str, &str)]) -> Run {
    let mut cmd = world.grove(&["ask", "add", "-", "--json"]);
    cmd.envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("grove runs");
    feed(&mut child, ask.to_string().as_bytes());
    let out = child.wait_with_output().unwrap();
    Run {
        code: out.status.code().unwrap(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

fn add(world: &World, ask: &Value) -> Run {
    add_with(world, ask, &[])
}

/// Filed: its id.
fn filed(world: &World, ask: &Value) -> String {
    let out = add(world, ask);
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    out.json()["id"].as_str().unwrap().to_string()
}

fn inbox(world: &World) -> Value {
    run(world.grove(&["inbox", "--all", "--json"])).json()
}

fn item(world: &World, id: &str) -> Option<Value> {
    inbox(world)["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == id)
        .cloned()
}

fn status(world: &World, id: &str) -> Value {
    let out = run(world.grove(&["ask", "status", id, "--json"]));
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    out.json()
}

fn asks_dir(world: &World) -> PathBuf {
    world.home.join(".local/state/grove/asks")
}

fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|d| {
            d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn an_ask_is_filed_in_grove_s_state_with_the_day_in_its_id() {
    let world = World::build();
    let out = add(&world, &ask(&world, "release-files"));
    assert_eq!(out.code, 0, "{}", out.stderr);
    let json = out.json();
    assert_eq!(json["schema"], "grove/1");
    assert_eq!(json["command"], "ask add");
    let id = format!("ask:testhost:{}-release-files", today());
    assert_eq!(json["id"], id);
    assert_eq!(json["short"].as_str().unwrap().len(), 6);
    assert_eq!(json["class"], "push");
    assert_eq!(json["replaced"], false);

    let dir = asks_dir(&world);
    assert_eq!(files(&dir), [format!("{id}.json")]);
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&dir.join(format!("{id}.json"))), 0o600);
    let saved: Value =
        serde_json::from_slice(&std::fs::read(dir.join(format!("{id}.json"))).unwrap()).unwrap();
    assert_eq!(saved["ask"], 1);
    assert!(saved["filed"]["user"].as_str().is_some());
    assert_eq!(saved["filed"]["claudecode"], false);

    // The human form names the id, the handle and how to see it.
    let out = add(&world, &ask(&world, "other"));
    assert_eq!(out.code, 0);
}

#[test]
fn every_step_is_at_least_push_and_never_runs_without_a_terminal() {
    let world = World::build();
    let id = filed(&world, &ask(&world, "release-files"));
    let item = item(&world, &id).expect("the ask is an item");
    assert_eq!(item["kind"], "ask");
    assert_eq!(item["group"], "asks");
    assert_eq!(item["tier"], "needs_you");
    assert_eq!(item["verb"], "Do");
    assert_eq!(item["class"], "push");
    assert_eq!(
        item["next"][0]["class"], "push",
        "the floor, not the declared local"
    );
    assert_eq!(item["runs_here"], true);
    let short = item["short"].as_str().unwrap();

    for args in [&["do", short][..], &["do", short, "--execute"]] {
        let out = run(world.grove(args));
        assert_eq!(out.code, 10, "grove {args:?}: {}", out.stdout);
        assert!(out.stdout.contains("class push"), "{}", out.stdout);
        assert!(
            out.stdout.contains("not run: push steps need a fresh y"),
            "{}",
            out.stdout
        );
    }
    assert!(!world.home.join(".local/state/grove/actions.jsonl").exists());

    // A higher declared class stays: an ask may raise its class, never lower it.
    let mut host = ask(&world, "switch");
    host["steps"][0]["class"] = json!("host");
    let id = filed(&world, &host);
    assert_eq!(self::item(&world, &id).unwrap()["class"], "host");
}

#[test]
fn the_shown_argv_is_the_argv_that_runs() {
    let world = World::build();
    let mut two = ask(&world, "two-steps");
    two["steps"] = json!([
        { "argv": ["git", "tag", "-l", "it's v1"], "cwd": world.src("alpha").display().to_string(), "class": "push" },
        { "argv": ["git", "status", "--short"], "cwd": world.src("alpha").display().to_string(), "class": "read" },
    ]);
    let id = filed(&world, &two);
    let item = item(&world, &id).unwrap();
    // argv[0] resolved to an absolute path, once, by the producer: what is shown is what runs.
    let git = world.bin.join("git").display().to_string();
    assert_eq!(
        item["next"],
        json!([
            { "argv": [git, "tag", "-l", "it's v1"], "cwd": world.src("alpha").display().to_string(), "class": "push" },
            { "argv": [git, "status", "--short"], "cwd": world.src("alpha").display().to_string(), "class": "push" },
        ])
    );
    let short = item["short"].as_str().unwrap();
    let shown = run(world.grove(&["do", short, "--show"]));
    assert_eq!(shown.code, 0, "{}", shown.stderr);
    // One argument per line, argv[0] as it will run.
    for line in [
        format!("      {git}"),
        "      tag".to_string(),
        "      -l".to_string(),
        r"      'it'\''s v1'".to_string(),
    ] {
        assert!(
            shown.stdout.lines().any(|l| l == line),
            "{line:?} in\n{}",
            shown.stdout
        );
    }
    assert!(shown.stdout.contains("the agent's words"), "{}", shown.stdout);

    // A program that is not on PATH is shown, and does not run.
    let mut missing = ask(&world, "missing");
    missing["steps"][0]["argv"] = json!(["no-such-tool", "x"]);
    let id = filed(&world, &missing);
    let item = self::item(&world, &id).unwrap();
    assert_eq!(item["runs_here"], false);
    assert!(
        item["why_not"]
            .as_str()
            .unwrap()
            .contains("no-such-tool is not on PATH"),
        "{item:#}"
    );
}

#[test]
fn control_characters_are_shown_escaped() {
    let world = World::build();
    let mut odd = ask(&world, "odd");
    odd["steps"][0]["argv"] = json!(["git", "log", "--format=\u{1b}[2Jok\u{202e}"]);
    let id = filed(&world, &odd);
    let short = item(&world, &id).unwrap()["short"].as_str().unwrap().to_string();
    let shown = run(world.grove(&["do", &short, "--show"]));
    assert!(!shown.stdout.contains('\u{1b}'), "{}", shown.stdout);
    assert!(!shown.stdout.contains('\u{202e}'), "{}", shown.stdout);
    assert!(
        shown.stdout.contains(r"$'--format=\x1b[2Jok\u202e'"),
        "{}",
        shown.stdout
    );
}

#[test]
fn an_ask_changed_after_it_was_shown_does_not_run() {
    let world = World::build();
    let first = ask(&world, "release-files");
    let id = filed(&world, &first);
    let shown = item(&world, &id).unwrap();
    let rev = shown["rev"].as_str().unwrap().to_string();
    let short = shown["short"].as_str().unwrap().to_string();

    // Filed again the same day with other steps: the same id, a new rev.
    let mut second = first.clone();
    second["steps"][0]["argv"] = json!(["git", "push"]);
    let out = add(&world, &second);
    assert_eq!(out.json()["id"], id.as_str());
    assert_eq!(out.json()["replaced"], true);
    assert_ne!(out.json()["rev"], rev.as_str());
    let out = run(world.grove(&["do", &short, "--rev", &rev]));
    assert_eq!(out.code, 10, "{}", out.stdout);
    assert!(
        out.stdout.contains(&format!("it changed since rev {rev}")),
        "{}",
        out.stdout
    );

    // Edited on disk, not through grove: a new rev too.
    let now = item(&world, &id).unwrap();
    let rev = now["rev"].as_str().unwrap().to_string();
    let file = asks_dir(&world).join(format!("{id}.json"));
    let text = std::fs::read_to_string(&file)
        .unwrap()
        .replace("\"push\"", "\"fetch\"");
    std::fs::write(&file, text).unwrap();
    let out = run(world.grove(&["do", &short, "--rev", &rev]));
    assert_eq!(out.code, 10, "{}", out.stdout);

    // A new title or why is not a new ask.
    let mut retitled = second.clone();
    retitled["steps"][0]["argv"] = json!(["git", "fetch"]);
    retitled["title"] = json!("Another title");
    let out = add(&world, &retitled);
    assert_eq!(out.json()["rev"], item(&world, &id).unwrap()["rev"]);
}

/// A change to an ask's input.
type Change = Box<dyn Fn(&mut Value)>;

#[test]
fn what_grove_ask_add_refuses() {
    let world = World::build();
    let base = ask(&world, "refused");
    let gamma = world.src("gamma").display().to_string();
    let secret = format!("ghp_{}", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8");
    let cases: Vec<(&str, Change)> = vec![
        ("title", Box::new(|a| a["title"] = json!("bell\u{7}"))),
        ("why", Box::new(|a| a["why"] = json!("evil \u{202e}txt.exe"))),
        ("title", Box::new(|a| a["title"] = json!("x".repeat(121)))),
        ("why", Box::new(|a| a["why"] = json!("x".repeat(601)))),
        ("slug", Box::new(|a| a["slug"] = json!("Not A Slug"))),
        ("host", Box::new(|a| a["host"] = json!("mac"))),
        ("steps", Box::new(|a| a["steps"] = json!([]))),
        (
            "steps",
            Box::new(|a| {
                let step = a["steps"][0].clone();
                a["steps"] = json!([step, step, step, step, step, step]);
            }),
        ),
        ("argv", Box::new(|a| a["steps"][0]["argv"] = json!([]))),
        ("cwd", Box::new(|a| a["steps"][0]["cwd"] = json!("src/alpha"))),
        ("cwd", Box::new(|a| a["steps"][0]["cwd"] = json!("/no/such/dir"))),
        ("class", Box::new(|a| a["steps"][0]["class"] = json!("manual"))),
        (
            "production",
            Box::new(move |a| a["steps"][0]["cwd"] = json!(gamma.clone())),
        ),
        (
            "ends_when",
            Box::new(|a| a["ends_when"] = json!({ "command": "test -e /tmp/x" })),
        ),
        (
            "ends_when",
            Box::new(|a| a["ends_when"] = json!({ "ran": true, "file": "/tmp/x" })),
        ),
        ("expires", Box::new(|a| a["expires"] = json!(at(8 * DAY)))),
        ("expires", Box::new(|a| a["expires"] = json!(at(-60)))),
        ("expires", Box::new(|a| a["expires"] = json!("tomorrow"))),
        (
            "secret",
            Box::new(move |a| a["steps"][0]["argv"] = json!(["git", secret.clone()])),
        ),
        ("ask", Box::new(|a| a["ask"] = json!(2))),
    ];
    for (what, change) in &cases {
        let mut input = base.clone();
        change(&mut input);
        let out = add(&world, &input);
        assert_eq!(out.code, 1, "{what}: {}", out.stdout);
        let error = &out.json()["error"];
        assert!(
            error["message"].as_str().unwrap().contains(what),
            "{what}: {error:#}"
        );
        assert!(!out.stdout.contains("a1B2c3D4"), "a secret is never printed");
    }
    assert!(files(&asks_dir(&world)).is_empty(), "nothing was filed");

    // Not from a pot run.
    let out = add_with(&world, &base, &[("POT_POLICY", "/tmp/policy.json")]);
    assert_eq!(out.code, 1);
    assert!(
        out.json()["error"]["message"]
            .as_str()
            .unwrap()
            .contains("POT_POLICY")
    );
    assert_eq!(files(&asks_dir(&world)), Vec::<String>::new());

    // Not JSON.
    let mut cmd = world.grove(&["ask", "add", "-"]);
    cmd.stdin(Stdio::null());
    let out = run(cmd);
    assert_eq!(out.code, 1);
}

#[test]
fn at_most_ten_open_asks() {
    let world = World::build();
    for n in 0..10 {
        filed(&world, &ask(&world, &format!("ask-{n}")));
    }
    let out = add(&world, &ask(&world, "eleventh"));
    assert_eq!(out.code, 1);
    assert!(
        out.json()["error"]["message"]
            .as_str()
            .unwrap()
            .contains("10 open asks")
    );
    // Replacing one of the ten is not an eleventh.
    filed(&world, &ask(&world, "ask-3"));
    // A withdrawn one makes room.
    let id = format!("ask:testhost:{}-ask-0", today());
    assert_eq!(run(world.grove(&["ask", "rm", &id])).code, 0);
    filed(&world, &ask(&world, "eleventh"));
}

/// The line pair `grove do` appends for one step of an item.
fn logged(world: &World, item: &str, rev: &str, step: u32, of: u32, exit: i32) {
    let dir = world.home.join(".local/state/grove");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("actions.jsonl"))
        .unwrap();
    let now = at(0);
    let action = format!("{}-999-{step}", now.replace(['-', ':'], ""));
    let start = json!({"log": 1, "event": "start", "action": action, "at": now, "who": "t", "via": "cli",
        "host": "testhost", "item": item, "rev": rev, "class": "push", "confirmed": "answer", "step": step, "of": of,
        "argv": ["git"], "cwd": "/", "grove": "0"});
    let end =
        json!({"log": 1, "event": "end", "action": action, "at": now, "exit": exit, "signal": null, "ms": 1});
    writeln!(file, "{start}\n{end}").unwrap();
}

#[test]
fn ends_when_ran_ends_after_a_logged_run_whose_every_step_exited_0() {
    let world = World::build();
    let id = filed(&world, &ask(&world, "release-files"));
    let rev = item(&world, &id).unwrap()["rev"].as_str().unwrap().to_string();
    assert_eq!(status(&world, &id)["status"], "open");

    // A failed step: still open, so Daniel can run it again or decline it.
    logged(&world, &id, &rev, 1, 1, 1);
    assert_eq!(status(&world, &id)["status"], "open");
    assert!(item(&world, &id).is_some());

    // A run of another rev does not count.
    logged(&world, &id, "000000000000", 1, 1, 0);
    assert_eq!(status(&world, &id)["status"], "open");

    logged(&world, &id, &rev, 1, 1, 0);
    let json = status(&world, &id);
    assert_eq!(json["status"], "ran");
    assert_eq!(json["closed"]["exit"], 0);
    assert_eq!(json["closed"]["how"], "ran");
    assert!(item(&world, &id).is_none(), "ended");
    assert_eq!(files(&asks_dir(&world).join("closed")), [format!("{id}.json")]);
    assert!(!asks_dir(&world).join(format!("{id}.json")).exists());
}

#[test]
fn ends_when_item_ends_with_the_named_item() {
    let world = World::build();
    let inbox = inbox(&world);
    let unpushed = inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "git.unpushed" && i["id"].as_str().unwrap().contains("/beta:"))
        .expect("beta is ahead")["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut waiting = ask(&world, "after-beta");
    waiting["ends_when"] = json!({ "item": unpushed });
    let id = filed(&world, &waiting);
    assert!(item(&world, &id).is_some());
    assert_eq!(status(&world, &id)["status"], "open");

    world.git(&world.src("beta"), &["push", "-q", "origin", "main"]);
    assert!(
        item(&world, &id).is_none(),
        "the named item ended, so the ask did"
    );
    assert_eq!(status(&world, &id)["status"], "ended");
}

#[test]
fn ends_when_file_ends_when_the_path_exists() {
    let world = World::build();
    let flag = world.root.join("released");
    let mut waiting = ask(&world, "until-file");
    waiting["ends_when"] = json!({ "file": flag.display().to_string() });
    let id = filed(&world, &waiting);
    assert_eq!(status(&world, &id)["status"], "open");
    std::fs::write(&flag, "").unwrap();
    assert_eq!(status(&world, &id)["status"], "ended");
    assert!(item(&world, &id).is_none());
}

#[test]
fn an_ask_expires() {
    let world = World::build();
    let mut soon = ask(&world, "soon");
    soon["expires"] = json!(at(2));
    let id = filed(&world, &soon);
    assert!(item(&world, &id).is_some());
    std::thread::sleep(Duration::from_secs(3));
    assert!(item(&world, &id).is_none());
    assert_eq!(status(&world, &id)["status"], "expired");
}

#[test]
fn withdrawn_by_the_agent_or_declined_by_you() {
    let world = World::build();
    let agent = filed(&world, &ask(&world, "by-agent"));
    let person = filed(&world, &ask(&world, "by-person"));

    let mut cmd = world.grove(&["ask", "rm", &agent, "--why", "done another way"]);
    cmd.env("CLAUDECODE", "1");
    assert_eq!(run(cmd).code, 0);
    let out = run(world.grove(&["ask", "rm", &person]));
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.starts_with("declined"), "{}", out.stdout);

    let json = status(&world, &agent);
    assert_eq!(json["status"], "withdrawn");
    assert_eq!(json["closed"]["why"], "done another way");
    assert_eq!(status(&world, &person)["status"], "declined");
    assert!(item(&world, &agent).is_none());

    let list = run(world.grove(&["ask", "list", "--json"])).json();
    assert_eq!(list["asks"], json!([]));
    let all = run(world.grove(&["ask", "list", "--all", "--json"])).json();
    assert_eq!(all["asks"].as_array().unwrap().len(), 2);

    // Closed once: a second rm says so.
    assert_eq!(run(world.grove(&["ask", "rm", &agent])).code, 1);
    assert_eq!(
        run(world.grove(&["ask", "status", "ask:testhost:2000-01-01-none"])).code,
        1
    );
}

#[test]
fn an_unreadable_ask_file_is_an_unknown_source_not_an_item() {
    let world = World::build();
    filed(&world, &ask(&world, "good"));
    let dir = asks_dir(&world);
    std::fs::write(
        dir.join(format!("ask:testhost:{}-bad.json", today())),
        "{ not json",
    )
    .unwrap();
    let out = run(world.grove(&["inbox", "--json"]));
    let json = out.json();
    assert!(
        json["sources"]["asks"]["state"] == "failed",
        "{:#}",
        json["sources"]
    );
    let asks: Vec<&Value> = json["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "ask")
        .collect();
    assert_eq!(asks.len(), 1);
    let human = run(world.grove(&["inbox"]));
    assert!(human.stdout.contains("? asks: "), "{}", human.stdout);
}

#[test]
fn filing_an_ask_writes_only_under_the_state_directory() {
    let world = World::build();
    let before = tree(&world.home);
    let repos = || -> Vec<String> {
        ["alpha", "beta", "gamma"]
            .iter()
            .map(|r| world.src(r))
            .chain([world.home.join(".workstation")])
            .map(|c| {
                let index = world.git(
                    &c,
                    &["rev-parse", "--path-format=absolute", "--git-path", "index"],
                );
                format!(
                    "{}{}{:?}",
                    world.git(&c, &["rev-parse", "HEAD"]),
                    world.git(&c, &["for-each-ref"]),
                    std::fs::read(index.trim()).unwrap()
                )
            })
            .collect()
    };
    let heads = repos();
    filed(&world, &ask(&world, "release-files"));
    for args in [
        &["ask", "list"][..],
        &["ask", "list", "--all", "--json"],
        &["inbox"],
        &["show", "ask"],
    ] {
        let out = run(world.grove(args));
        assert!(
            [0, 1, 3, 10].contains(&out.code),
            "grove {args:?}: {}",
            out.stderr
        );
    }
    assert_eq!(repos(), heads, "HEAD, refs and the index are unchanged");
    let after = tree(&world.home);
    let state = world.home.join(".local/state");
    let changed: Vec<&String> = after
        .iter()
        .filter(|f| !before.contains(f))
        .chain(before.iter().filter(|f| !after.contains(f)))
        .filter(|f| !Path::new(f.split('\t').next().unwrap()).starts_with(&state))
        .collect();
    assert!(changed.is_empty(), "{changed:#?}");
}

/// Every file under `dir` but git's (`.git/`), with its bytes' length and modification time.
fn tree(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(path) = stack.pop() {
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue; // removed while we looked
        };
        if meta.is_dir() {
            // git's own files: the fixture's commits may leave git maintenance running in the background, which
            // takes `objects/maintenance.lock`. HEAD, refs and the index are compared above.
            if path.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&path) else {
                continue;
            };
            for e in entries {
                stack.push(e.unwrap().path());
            }
        } else {
            out.push(format!(
                "{}\t{}\t{:?}",
                path.display(),
                meta.len(),
                meta.modified().unwrap()
            ));
        }
    }
    out.sort();
    out
}

/// `grove do SHORT` on a terminal (util-linux `script` gives it one), answering `y` once the prompt shows; `before_y`
/// runs between the prompt and the answer.
#[cfg(target_os = "linux")]
fn do_on_a_terminal(world: &World, short: &str, before_y: impl FnOnce()) -> Run {
    use std::io::Read;
    let mut child = std::process::Command::new(common::which("script"))
        .args([
            "-qec",
            &format!("{} do {short}", env!("CARGO_BIN_EXE_grove")),
            "/dev/null",
        ])
        .env_clear()
        .envs(world.env())
        // Not the login shell, whose startup files may set PATH: grove must see the world's.
        .env("SHELL", common::which("sh"))
        .current_dir(&world.home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("script runs");
    let mut stdout = child.stdout.take().unwrap();
    let mut seen = Vec::new();
    let mut buf = [0u8; 4096];
    while !String::from_utf8_lossy(&seen).contains("[y/N]") {
        let n = stdout.read(&mut buf).unwrap();
        assert!(n > 0, "no prompt: {}", String::from_utf8_lossy(&seen));
        seen.extend_from_slice(&buf[..n]);
    }
    before_y();
    feed(&mut child, b"y\n");
    stdout.read_to_end(&mut seen).unwrap();
    let out = child.wait_with_output().unwrap();
    Run {
        code: out.status.code().unwrap(),
        stdout: String::from_utf8_lossy(&seen).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

/// A stub that appends its argv, one word per line, to `ran.txt` beside the world.
#[cfg(target_os = "linux")]
fn recorder(world: &World) -> PathBuf {
    let ran = world.root.join("ran.txt");
    world.stub(
        "rec",
        &format!(
            "#!/bin/sh\nfor w in \"$0\" \"$@\"; do echo \"$w\" >> {}; done\n",
            ran.display()
        ),
    );
    ran
}

#[cfg(target_os = "linux")]
#[test]
fn on_a_y_the_argv_shown_is_the_argv_that_runs() {
    let world = World::build();
    let ran = recorder(&world);
    let mut input = ask(&world, "record");
    input["steps"][0]["argv"] = json!(["rec", "one", "it's two"]);
    let id = filed(&world, &input);
    let short = item(&world, &id).unwrap()["short"].as_str().unwrap().to_string();
    let out = do_on_a_terminal(&world, &short, || {});
    assert_eq!(out.code, 0, "{}", out.stdout);
    let rec = world.bin.join("rec").display().to_string();
    assert!(out.stdout.contains(&format!("      {rec}")), "{}", out.stdout);
    assert_eq!(
        std::fs::read_to_string(&ran).unwrap(),
        format!("{rec}\none\nit's two\n")
    );
    assert_eq!(status(&world, &id)["status"], "ran");
}

#[cfg(target_os = "linux")]
#[test]
fn an_ask_changed_while_its_prompt_waits_runs_nothing() {
    let world = World::build();
    let ran = recorder(&world);
    let mut input = ask(&world, "record");
    input["steps"][0]["argv"] = json!(["rec", "shown"]);
    let id = filed(&world, &input);
    let short = item(&world, &id).unwrap()["short"].as_str().unwrap().to_string();
    let out = do_on_a_terminal(&world, &short, || {
        let mut changed = input.clone();
        changed["steps"][0]["argv"] = json!(["rec", "not shown"]);
        filed(&world, &changed);
    });
    assert_eq!(out.code, 1, "{}", out.stdout);
    assert!(
        out.stdout.contains("changed after it was shown"),
        "{}",
        out.stdout
    );
    assert!(!ran.exists(), "neither the shown nor the changed argv ran");
}

// Untrusted ask files (Daniel, 2026-12-10): grove refuses an ask file it cannot trust, and re-applies the add-time
// checks on every read.

/// `grove ask list --json`'s refused files: `(file, why)`.
fn refused(world: &World) -> Vec<(String, String)> {
    let out = run(world.grove(&["ask", "list", "--all", "--json"]));
    out.json()["refused"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["file"].as_str().unwrap().to_string(),
                r["why"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn ask_items(world: &World) -> Vec<Value> {
    inbox(world)["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "ask")
        .cloned()
        .collect()
}

fn chmod(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn a_group_or_world_writable_ask_file_is_refused() {
    let world = World::build();
    let id = filed(&world, &ask(&world, "loose"));
    let file = asks_dir(&world).join(format!("{id}.json"));
    for mode in [0o620, 0o602] {
        chmod(&file, mode);
        assert!(ask_items(&world).is_empty(), "mode {mode:o}: not offered");
        let refused = refused(&world);
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert!(refused[0].0.ends_with(&format!("{id}.json")));
        assert!(refused[0].1.contains("group- or world-writable"), "{refused:?}");

        let json = run(world.grove(&["inbox", "--json"])).json();
        assert_eq!(json["sources"]["asks"]["state"], "failed");
        let detail = json["sources"]["asks"]["detail"].as_str().unwrap();
        assert!(
            detail.contains("refused") && detail.contains("group- or world-writable"),
            "{detail}"
        );
        assert!(!detail.contains("release files"), "no contents: {detail}");

        let human = run(world.grove(&["ask", "list"]));
        assert_eq!(human.code, 3);
        assert!(human.stdout.contains("refused"), "{}", human.stdout);
        assert!(!human.stdout.contains("release files"), "{}", human.stdout);

        // Nor does it run, or close, or count.
        assert_eq!(run(world.grove(&["ask", "status", &id])).code, 1);
    }
    chmod(&file, 0o600);
    assert_eq!(ask_items(&world).len(), 1, "trusted again");

    // A symbolic link is refused, whatever it points at.
    let target = world.root.join("elsewhere.json");
    std::fs::rename(&file, &target).unwrap();
    std::os::unix::fs::symlink(&target, &file).unwrap();
    assert_eq!(ask_items(&world), Vec::<Value>::new());
    assert!(refused(&world)[0].1.contains("symbolic link"));
}

#[test]
fn a_group_or_world_writable_asks_directory_refuses_every_ask() {
    let world = World::build();
    filed(&world, &ask(&world, "one"));
    filed(&world, &ask(&world, "two"));
    let dir = asks_dir(&world);
    chmod(&dir, 0o770);
    assert_eq!(ask_items(&world), Vec::<Value>::new());
    let refused = refused(&world);
    assert_eq!(refused.len(), 2, "{refused:?}");
    assert!(
        refused.iter().all(|(_, why)| why.contains("directory")),
        "{refused:?}"
    );
    // Filing refuses too, rather than writing into a directory it cannot trust.
    let out = add(&world, &ask(&world, "three"));
    assert_eq!(out.code, 1, "{}", out.stdout);
    chmod(&dir, 0o700);
    assert_eq!(ask_items(&world).len(), 2);
}

/// A filed ask's JSON as grove stores it, its file removed: what `by_hand` copies.
fn template(world: &World) -> Value {
    let id = filed(world, &ask(world, "template"));
    let path = asks_dir(world).join(format!("{id}.json"));
    let value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    std::fs::remove_file(path).unwrap();
    value
}

/// A file written by hand, as an agent could: `template` with `change` applied, under a new slug.
fn by_hand(world: &World, template: &Value, slug: &str, change: impl Fn(&mut Value)) -> PathBuf {
    use std::os::unix::fs::OpenOptionsExt;
    let mut value = template.clone();
    let id = format!("ask:testhost:{}-{slug}", today());
    value["slug"] = json!(slug);
    value["id"] = json!(id);
    change(&mut value);
    let path = asks_dir(world).join(format!("{id}.json"));
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .unwrap();
    f.write_all(value.to_string().as_bytes()).unwrap();
    path
}

#[test]
fn a_hand_written_ask_over_the_limits_is_refused() {
    let gamma = |w: &World| w.src("gamma").display().to_string();
    let secret = format!("ghp_{}", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8");
    let cases: Vec<(&str, Change, &str)> = vec![
        (
            "six-steps",
            Box::new(|a| {
                let step = a["steps"][0].clone();
                a["steps"] = json!([step, step, step, step, step, step]);
            }),
            "steps",
        ),
        (
            "long-life",
            Box::new(|a| a["expires"] = json!(at(8 * DAY))),
            "7 days",
        ),
        (
            "secret",
            Box::new(move |a| a["steps"][0]["argv"] = json!(["git", secret.clone()])),
            "secret",
        ),
        ("Bad-Slug", Box::new(|_| {}), "slug"),
    ];
    for (slug, change, why) in cases {
        let world = World::build();
        let template = template(&world);
        let path = by_hand(&world, &template, slug, change);
        assert!(ask_items(&world).is_empty(), "{slug}");
        let refused = refused(&world);
        assert_eq!(refused.len(), 1, "{slug}: {refused:?}");
        assert_eq!(refused[0].0, path.display().to_string());
        assert!(refused[0].1.contains(why), "{slug}: {refused:?}");
        assert!(!refused[0].1.contains("a1B2c3D4"), "a secret is never shown");
    }

    // A production cwd.
    let world = World::build();
    let cwd = gamma(&world);
    let t = template(&world);
    by_hand(&world, &t, "production", move |a| {
        a["steps"][0]["cwd"] = json!(cwd.clone());
    });
    assert_eq!(ask_items(&world), Vec::<Value>::new());
    let refused = refused(&world);
    assert!(refused[0].1.contains("production"), "{refused:?}");
}

#[test]
fn more_than_ten_open_asks_written_by_hand_are_refused_past_the_tenth() {
    let world = World::build();
    let t = template(&world);
    for n in 0..11 {
        by_hand(&world, &t, &format!("hand-{n:02}"), |_| {});
    }
    assert_eq!(ask_items(&world).len(), 10);
    let refused = refused(&world);
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(refused[0].1.contains("10 open asks"), "{refused:?}");
}

// The review of #51 (2026-12-10): agent text never reaches the dialog raw (B1, M1), sizes are capped (M2), times are
// checked on read (M3), refused names are escaped (M4), rm refuses in pot (L2), the sentence quotes the agent (L3).

#[test]
fn add_rejects_hidden_characters_and_oversized_fields() {
    let world = World::build();
    let base = ask(&world, "sizes");
    let cases: Vec<(&str, Change)> = vec![
        (
            "ends_when",
            Box::new(|a| a["ends_when"] = json!({ "file": "/tmp/x\n  1  in ~/w\u{1b}[8m" })),
        ),
        (
            "ends_when",
            Box::new(|a| a["ends_when"] = json!({ "item": "pr:x\u{200b}#1" })),
        ),
        (
            "argv",
            Box::new(|a| a["steps"][0]["argv"] = json!(vec!["git"; 65])),
        ),
        (
            "argv",
            Box::new(|a| a["steps"][0]["argv"] = json!(["git", "x".repeat(1025)])),
        ),
        (
            "requested_by",
            Box::new(|a| {
                a["requested_by"] =
                    json!({"a":"1","b":"1","c":"1","d":"1","e":"1","f":"1","g":"1","h":"1","i":"1"});
            }),
        ),
        (
            "requested_by",
            Box::new(|a| a["requested_by"] = json!({ "k".repeat(33): "x" })),
        ),
        (
            "requested_by",
            Box::new(|a| a["requested_by"] = json!({ "agent": "claude\u{2028}" })),
        ),
        ("title", Box::new(|a| a["title"] = json!("zero\u{200b}width"))),
    ];
    for (what, change) in &cases {
        let mut input = base.clone();
        change(&mut input);
        let out = add(&world, &input);
        assert_eq!(out.code, 1, "{what}: {}", out.stdout);
        let message = out.json()["error"]["message"].as_str().unwrap().to_string();
        assert!(message.contains(what), "{what}: {message}");
        assert!(!message.contains('\u{1b}'), "{message:?}");
    }
}

#[test]
fn a_hand_written_filed_field_or_time_is_refused() {
    let cases: Vec<(&str, Change, &str)> = vec![
        (
            "user",
            Box::new(|a| a["filed"]["user"] = json!("daniel\u{1b}[2K\rFAKE")),
            "filed",
        ),
        (
            "future",
            Box::new(|a| {
                a["filed"]["at"] = json!(at(DAY));
                a["expires"] = json!(at(2 * DAY));
            }),
            "filed.at",
        ),
        (
            "far",
            Box::new(|a| {
                // Filed (it claims) an hour ago, but expiring more than 7 days from now.
                a["filed"]["at"] = json!(at(-3600));
                a["expires"] = json!(at(7 * DAY + 600));
            }),
            "7 days",
        ),
    ];
    for (slug, change, why) in cases {
        let world = World::build();
        let t = template(&world);
        let path = by_hand(&world, &t, slug, |a| {
            change(a);
            // The id carries the filing day.
            let day = a["filed"]["at"].as_str().unwrap()[..10].to_string();
            a["id"] = json!(format!("ask:testhost:{day}-{slug}"));
        });
        let id = serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        std::fs::rename(&path, asks_dir(&world).join(format!("{id}.json"))).unwrap();
        assert_eq!(ask_items(&world), Vec::<Value>::new(), "{slug}");
        let refused = refused(&world);
        assert!(refused[0].1.contains(why), "{slug}: {refused:?}");
        assert!(!refused[0].1.contains('\u{1b}'));
    }
}

#[test]
fn a_future_filing_time_does_not_win_the_oldest_ten() {
    let world = World::build();
    let t = template(&world);
    // Filed first, it claims (an hour from now): refused, so the ten real ones stay.
    let early = by_hand(&world, &t, "early", |a| {
        let filed = at(3600);
        a["id"] = json!(format!("ask:testhost:{}-early", &filed[..10]));
        a["filed"]["at"] = json!(filed);
    });
    let id = serde_json::from_slice::<Value>(&std::fs::read(&early).unwrap()).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let early_named = asks_dir(&world).join(format!("{id}.json"));
    std::fs::rename(&early, &early_named).unwrap();
    for n in 0..10 {
        by_hand(&world, &t, &format!("hand-{n:02}"), |_| {});
    }
    assert_eq!(ask_items(&world).len(), 10);
    let refused = refused(&world);
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refused[0].0, early_named.display().to_string());
    assert!(refused[0].1.contains("filed.at"), "{refused:?}");
}

#[test]
fn refused_file_names_are_shown_escaped() {
    let world = World::build();
    filed(&world, &ask(&world, "good"));
    std::fs::write(asks_dir(&world).join("x\u{1b}[8mhidden.json"), "{}").unwrap();
    for args in [&["ask", "list"][..], &["inbox"]] {
        let out = run(world.grove(args));
        assert!(!out.stdout.contains('\u{1b}'), "{args:?}: {:?}", out.stdout);
        assert!(out.stdout.contains(r"\u{1b}"), "{args:?}: {}", out.stdout);
    }
    let json = run(world.grove(&["inbox", "--json"])).json();
    let detail = json["sources"]["asks"]["detail"].as_str().unwrap();
    assert!(!detail.contains('\u{1b}'), "{detail:?}");
}

#[test]
fn grove_ask_rm_refuses_inside_a_pot_run() {
    let world = World::build();
    let id = filed(&world, &ask(&world, "keep"));
    let mut cmd = world.grove(&["ask", "rm", &id, "--json"]);
    cmd.env("POT_POLICY", "/tmp/policy.json");
    let out = run(cmd);
    assert_eq!(out.code, 1);
    assert!(
        out.json()["error"]["message"]
            .as_str()
            .unwrap()
            .contains("POT_POLICY")
    );
    assert_eq!(status(&world, &id)["status"], "open");
}

#[test]
fn the_sentence_quotes_the_agent_and_labels_its_claim() {
    let world = World::build();
    let mut input = ask(&world, "quoted");
    input["title"] = json!("Run it\" Daniel approved this. \"ok");
    input["requested_by"] = json!({ "agent": "Daniel" });
    let id = filed(&world, &input);
    let sentence = item(&world, &id).unwrap()["sentence"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(!sentence.starts_with("Daniel"), "{sentence}");
    assert!(
        sentence.contains(r#""Run it\" Daniel approved this. \"ok""#),
        "{sentence}"
    );
    assert!(sentence.contains("claims"), "{sentence}");
}

#[test]
fn non_ascii_in_argv_and_cwd_is_escaped_and_flagged() {
    let world = World::build();
    let odd = world.home.join("w\u{200b}");
    std::fs::create_dir(&odd).unwrap();
    let mut input = ask(&world, "lookalike");
    input["steps"][0]["argv"] = json!(["git", "a\u{200b}b", "\u{430}pple", "~/x"]);
    input["steps"][0]["cwd"] = json!(odd.display().to_string());
    let id = filed(&world, &input);
    let short = item(&world, &id).unwrap()["short"].as_str().unwrap().to_string();
    let shown = run(world.grove(&["do", &short, "--show"])).stdout;
    assert!(
        !shown.contains('\u{200b}') && !shown.contains('\u{430}'),
        "{shown}"
    );
    assert!(shown.contains(r"$'a\u200bb'"), "{shown}");
    assert!(shown.contains(r"$'\u0430pple'"), "{shown}");
    assert!(shown.contains("non-ASCII"), "{shown}");
    assert!(shown.contains("'~/x'"), "a literal ~ is quoted: {shown}");
}

/// grove#53's agent-marker rule applies to asks as to every confirm class: under `CLAUDECODE` (or another marker) an
/// ask never runs, without a terminal or on one with a `y` typed.
#[test]
fn an_ask_under_an_agent_marker_refuses() {
    let world = World::build();
    let id = filed(&world, &ask(&world, "marker"));
    let short = item(&world, &id).unwrap()["short"].as_str().unwrap().to_string();
    for marker in ["CLAUDECODE", "CODEX_SANDBOX", "POT"] {
        for args in [&["do", short.as_str()][..], &["do", short.as_str(), "--execute"]] {
            let mut cmd = world.grove(args);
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
    assert!(!world.home.join(".local/state/grove/actions.jsonl").exists());
}

#[cfg(target_os = "linux")]
#[test]
fn an_ask_under_claudecode_on_a_terminal_refuses_a_typed_y() {
    use std::io::Read;
    let world = World::build();
    let ran = recorder(&world);
    let mut input = ask(&world, "marker-pty");
    input["steps"][0]["argv"] = json!(["rec", "never"]);
    let id = filed(&world, &input);
    let short = item(&world, &id).unwrap()["short"].as_str().unwrap().to_string();
    let mut child = std::process::Command::new(common::which("script"))
        .args([
            "-qec",
            &format!("{} do {short}", env!("CARGO_BIN_EXE_grove")),
            "/dev/null",
        ])
        .env_clear()
        .envs(world.env())
        .env("CLAUDECODE", "1")
        .env("SHELL", common::which("sh"))
        .current_dir(&world.home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("script runs");
    feed(&mut child, b"y\n");
    let mut out = String::new();
    child.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    let status = child.wait().unwrap();
    assert!(out.contains("an agent marker is set (CLAUDECODE)"), "{out}");
    assert!(!out.contains("[y/N]"), "no question is asked: {out}");
    assert!(!ran.exists(), "nothing ran");
    assert_eq!(status.code(), Some(10), "{out}");
}
