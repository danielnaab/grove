//! `grove watch`: the inbox as the terminal's program status (OSC 7501). `blocked` while the needs-you tier has a
//! visible item, `idle` when it has none (housekeeping alone too), `error` when grove cannot tell; the saved inbox is
//! looked at between full reads; a signal kills the read it started and clears the record; `--session` makes it one
//! per id. The long-running cases read its JSON Lines as they come.

mod common;

use std::io::BufRead;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use common::{World, run, which};
use serde_json::Value;

const OSC: &str = "\x1b]7501;";
const CLEAR: &str = "\x1b]7501;state=clear:id=grove-watch:app=grove\x1b\\";

/// The OSC 7501 records in `out`, as their `KEY=VALUE` lists.
fn records(out: &str) -> Vec<String> {
    out.split(OSC)
        .skip(1)
        .map(|r| r.split("\x1b\\").next().unwrap().to_string())
        .collect()
}

/// A long-running `grove watch ARGS`, its stdout lines sent on a channel as they come.
fn watcher(world: &World, args: &[&str], env: &[(&str, &str)]) -> (std::process::Child, Receiver<String>) {
    let mut cmd = world.grove(args);
    cmd.envs(env.iter().copied())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let mut child = cmd.spawn().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (send, lines) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if send.send(line).is_err() {
                break;
            }
        }
    });
    (child, lines)
}

/// The next JSON document the watcher prints that `wanted` accepts, within `secs`.
fn next_doc(lines: &Receiver<String>, secs: u64, wanted: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match lines.recv_timeout(left) {
            Ok(line) => {
                let doc: Value =
                    serde_json::from_str(&line).unwrap_or_else(|e| panic!("not JSON ({e}): {line}"));
                assert_eq!(doc["schema"], "grove/1");
                assert_eq!(doc["command"], "watch");
                if wanted(&doc) {
                    return doc;
                }
            }
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                panic!("no such document within {secs}s")
            }
        }
    }
}

fn stop(child: &mut std::process::Child) -> std::process::ExitStatus {
    let pid = rustix::process::Pid::from_child(child);
    rustix::process::kill_process(pid, rustix::process::Signal::TERM).unwrap();
    let sent = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        assert!(sent.elapsed().as_secs() < 10, "grove watch did not stop");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn once_reports_blocked_while_something_needs_you() {
    let world = World::estate();
    let mut cmd = world.grove(&["watch", "--once"]);
    cmd.env("GROVE_STATUS", "on");
    let out = run(cmd);
    assert_eq!(out.code, 10, "{}", out.stderr);
    let records = records(&out.stdout);
    assert_eq!(records.len(), 1, "{:?}", out.stdout);
    assert!(
        records[0].starts_with("state=blocked:id=grove-watch:app=grove:title="),
        "{}",
        records[0]
    );
    // After the record, one line for people: the state and grove inbox's own summary line.
    let line = out.stdout.rsplit("\x1b\\").next().unwrap();
    assert!(line.starts_with("blocked · "), "{line}");
    assert!(line.contains(" need you: "), "{line}");
    // It read in full, which saves the inbox (`grove inbox --cached` prints it).
    assert!(world.home.join(".local/state/grove/inbox.json").exists());
}

#[test]
fn outside_rex_no_record_is_written() {
    let world = World::estate();
    for env in [&[][..], &[("REX_BLOCK", "block:abc")], &[("GROVE_STATUS", "off")]] {
        let mut cmd = world.grove(&["watch", "--once"]);
        cmd.envs(env.iter().copied());
        let out = run(cmd);
        assert_eq!(out.code, 10, "{env:?}: {}", out.stderr);
        // REX_BLOCK alone is not enough: stdout is a pipe here, not the pane's terminal.
        assert!(!out.stdout.contains(OSC), "{env:?}: {:?}", out.stdout);
    }
}

#[test]
fn housekeeping_alone_is_idle() {
    let world = World::build();
    let inbox = run(world.grove(&["inbox", "--json"]));
    assert_eq!(
        inbox.code, 0,
        "the plain world has housekeeping only: {}",
        inbox.stdout
    );
    assert!(inbox.json()["summary"]["housekeeping"].as_u64().unwrap() > 0);

    let mut cmd = world.grove(&["watch", "--once", "--json"]);
    cmd.env("GROVE_STATUS", "on");
    let out = run(cmd);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(
        out.stdout.starts_with(&format!("{OSC}state=idle:")),
        "{}",
        out.stdout
    );
    let json: Value = serde_json::from_str(out.stdout.rsplit("\x1b\\").next().unwrap().trim()).unwrap();
    assert_eq!(json["state"], "idle");
    assert_eq!(json["inbox"], "clear");
    assert_eq!(json["needs_you"], 0);
}

#[test]
fn a_partial_inbox_with_nothing_that_needs_you_is_not_reported_idle() {
    let world = World::build();
    world.stub("pot", "#!/bin/sh\necho 'pot: broken' >&2\nexit 1\n");
    let out = run(world.grove(&["watch", "--once", "--json"]));
    assert_eq!(out.code, 3, "{}", out.stderr);
    let json = out.json();
    assert_eq!(json["inbox"], "partial");
    assert_eq!(json["state"], "error", "no complete read to keep a state from");
    assert_eq!(json["unread"], serde_json::json!(["runs"]));
    assert!(
        json["summary"]
            .as_str()
            .unwrap()
            .ends_with("unread: runs (no complete read yet)"),
        "{}",
        json["summary"]
    );
}

/// Only items for agents visible: `idle`, the count in the title, and `--once` exits 11 (tiers note §7.1, §7.3).
#[test]
fn agents_only_is_idle_and_once_exits_11() {
    let world = World::estate();
    let inbox = run(world.grove(&["inbox", "--json"])).json();
    for item in inbox["items"].as_array().unwrap() {
        if item["tier"] == "needs_you" {
            let out = run(world.grove(&["snooze", item["id"].as_str().unwrap(), "1d"]));
            assert_eq!(out.code, 0, "{}", out.stderr);
        }
    }
    let out = run(world.grove(&["watch", "--once", "--json"]));
    assert_eq!(out.code, 11, "{}\n{}", out.stdout, out.stderr);
    let json = out.json();
    assert_eq!(json["state"], "idle");
    assert_eq!(json["inbox"], "agents");
    assert_eq!(json["needs_you"], 0);
    assert_eq!(json["agents"], 1);
    assert_eq!(json["elsewhere"], 4);
    assert_eq!(json["title"], "grove: nothing needs you · 1 for agents");
    assert!(
        json["summary"]
            .as_str()
            .unwrap()
            .starts_with("nothing needs you · for agents: 1 in 1 repository · elsewhere: 4 on 2 hosts"),
        "{}",
        json["summary"]
    );
}

#[test]
fn a_partial_inbox_with_something_that_needs_you_is_blocked() {
    let world = World::estate();
    std::fs::remove_file(world.bin.join("pot")).unwrap();
    world.stub("pot", "#!/bin/sh\necho 'pot: broken' >&2\nexit 1\n");
    let out = run(world.grove(&["watch", "--once", "--json"]));
    assert_eq!(out.code, 3, "{}", out.stderr);
    let json = out.json();
    assert_eq!(json["state"], "blocked");
    assert_eq!(json["inbox"], "partial");
    assert!(json["needs_you"].as_u64().unwrap() > 0);
}

#[test]
fn a_read_that_fails_is_an_error_with_groves_message() {
    let world = World::build();
    let ws = world.home.join(".workstation");
    std::fs::write(ws.join("grove/grove.toml"), "version = 1\n[nope]\n").unwrap();
    world.git(&ws, &["commit", "-q", "-am", "a broken grove.toml"]);
    let out = run(world.grove(&["watch", "--once", "--json"]));
    assert_eq!(out.code, 1, "{}", out.stdout);
    let json = out.json();
    assert_eq!(json["state"], "error");
    assert_eq!(json["inbox"], "failed");
    let message = json["error"]["message"].as_str().unwrap();
    assert!(message.contains("unknown key nope"), "{message}");
}

#[test]
fn between_full_reads_it_looks_at_the_saved_inbox_and_hiding_everything_makes_it_idle() {
    let world = World::estate();
    let (mut child, lines) = watcher(&world, &["watch", "--json", "--interval", "600"], &[]);
    let first = next_doc(&lines, 60, |d| d["reading"] == false && d["state"] != "working");
    assert_eq!(first["state"], "blocked", "{first}");

    // Snooze everything that needs you, from another grove: no full read runs (the next is 10 minutes away), but
    // the watcher looks at the saved inbox again, with the hidden items as they are now.
    let inbox = run(world.grove(&["inbox", "--cached", "--json"])).json();
    for item in inbox["items"].as_array().unwrap() {
        if item["tier"] == "needs_you" {
            let out = run(world.grove(&["snooze", item["id"].as_str().unwrap(), "1d"]));
            assert_eq!(out.code, 0, "{}", out.stderr);
        }
    }
    // What is left is for agents (kit's unreleased commit): idle, with its count in the title.
    let idle = next_doc(&lines, 45, |d| d["state"] == "idle");
    assert_eq!(idle["inbox"], "agents");
    assert_eq!(idle["agents"], 1);
    assert_eq!(idle["title"], "grove: nothing needs you · 1 for agents");
    assert_eq!(idle["observed_at"], first["observed_at"], "the same saved read");

    let status = stop(&mut child);
    assert_eq!(std::os::unix::process::ExitStatusExt::signal(&status), Some(15));
}

#[test]
fn a_signal_kills_the_running_read_with_its_tools_and_clears_the_record() {
    use std::io::Read;
    use std::os::unix::process::ExitStatusExt;
    let world = World::estate();
    // A tuteur that hangs (and writes its pid), so the watcher's first full read is still running when it is told
    // to stop.
    let pids = world.root.join("pids");
    std::fs::remove_file(world.bin.join("tuteur")).unwrap();
    world.stub(
        "tuteur",
        &format!(
            "#!/bin/sh\necho $$ >>{pids}\nexec {sleep} 60\n",
            pids = pids.display(),
            sleep = which("sleep").display()
        ),
    );
    let mut child = world
        .grove(&["watch", "--interval", "600"])
        .env("GROVE_STATUS", "on")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while std::fs::read_to_string(&pids).unwrap_or_default().is_empty() {
        assert!(started.elapsed().as_secs() < 30, "tuteur never started");
        std::thread::sleep(Duration::from_millis(50));
    }
    let status = stop(&mut child);
    assert_eq!(status.signal(), Some(15), "{status:?}");
    let mut out = String::new();
    child.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    assert!(out.contains(&format!("{OSC}state=working:")), "{out:?}");
    assert!(out.ends_with(CLEAR), "the record is cleared last: {out:?}");

    // The read got SIGTERM and killed its tools, as grove inbox does when told to stop.
    let deadline = Instant::now() + Duration::from_secs(5);
    for pid in std::fs::read_to_string(&pids).unwrap().split_whitespace() {
        loop {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            let state = stat.rsplit(')').next().unwrap_or("").trim_start().chars().next();
            if stat.is_empty() || state == Some('Z') {
                break;
            }
            assert!(Instant::now() < deadline, "tuteur {pid} is still running: {stat}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    // And it held no lock past its end: a full read can start at once.
    let out = run(world.grove(&["inbox", "--no-wait", "--json"]));
    assert_ne!(
        out.json().get("cached"),
        Some(&Value::Bool(true)),
        "the read did not wait"
    );
}

#[test]
fn one_watcher_per_session() {
    let world = World::estate();
    let (mut first, lines) = watcher(
        &world,
        &["watch", "--json", "--interval", "600", "--session", "s1"],
        &[],
    );
    next_doc(&lines, 60, |_| true);

    let second = run(world.grove(&["watch", "--once", "--session", "s1"]));
    assert_eq!(second.code, 0, "{}", second.stderr);
    assert_eq!(
        second.stdout,
        "grove watch is already running for session s1 on testhost\n"
    );
    let json = run(world.grove(&["watch", "--once", "--session", "s1", "--json"])).json();
    assert_eq!(json["already_running"], true);
    assert_eq!(json["session"], "s1");

    let other = run(world.grove(&["watch", "--once", "--session", "s2"]));
    assert_eq!(other.code, 10, "another session's watcher runs: {}", other.stderr);

    stop(&mut first);
    let again = run(world.grove(&["watch", "--once", "--session", "s1"]));
    assert_eq!(again.code, 10, "the lock ends with its watcher: {}", again.stdout);
}

#[test]
fn inside_a_pot_run_it_refuses() {
    let world = World::estate();
    let mut cmd = world.grove(&["watch", "--once"]);
    cmd.env("POT_POLICY", "/nonexistent/policy.json");
    let out = run(cmd);
    assert_eq!(out.code, 1);
    assert!(
        out.stderr.starts_with("grove: grove is inside a pot run"),
        "{}",
        out.stderr
    );
}

#[test]
fn an_interval_out_of_range_is_a_usage_error() {
    let world = World::build();
    let out = run(world.grove(&["watch", "--interval", "1"]));
    assert_eq!(out.code, 1);
    assert_eq!(
        out.stderr,
        "grove: --interval must be a number of seconds from 5 to 86400\n  try: grove watch --help\n"
    );
}

/// Put back `bin/pot` as a pot that fails, so every full read from now on is partial (`runs` unread).
fn break_pot(world: &World) {
    let _ = std::fs::remove_file(world.bin.join("pot"));
    world.stub("pot", "#!/bin/sh\necho 'pot: broken' >&2\nexit 1\n");
}

#[test]
fn a_partial_inbox_keeps_the_last_complete_state_only_while_it_is_young() {
    // Housekeeping only (idle); then pot breaks, so reads are partial with nothing that needs you.
    let world = World::build();
    let (mut child, lines) = watcher(&world, &["watch", "--json", "--interval", "5"], &[]);
    let complete = next_doc(&lines, 60, |d| d["inbox"] == "clear");
    assert_eq!(complete["state"], "idle", "{complete}");
    break_pot(&world);

    // The next read (5 s later) is partial: the idle of the complete read is kept, and the summary says so.
    let kept = next_doc(&lines, 30, |d| d["inbox"] == "partial");
    assert_eq!(kept["state"], "idle", "{kept}");
    assert_eq!(kept["kept"], true, "{kept}");
    assert!(
        kept["summary"]
            .as_str()
            .unwrap()
            .contains("unread: runs (kept idle from the complete read "),
        "{kept}"
    );

    // Twice the interval after the complete read, it is not kept any more: a partial read is no all-clear.
    let expired = next_doc(&lines, 30, |d| d["inbox"] == "partial" && d["kept"] == false);
    assert_eq!(expired["state"], "error", "{expired}");
    assert!(
        expired["summary"]
            .as_str()
            .unwrap()
            .contains("is too old to keep"),
        "{expired}"
    );
    stop(&mut child);
}

#[test]
fn after_a_failed_read_the_next_good_read_reports_again() {
    let world = World::build();
    let ws = world.home.join(".workstation");
    let config = ws.join("grove/grove.toml");
    let good = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, "version = 1\n[nope]\n").unwrap();
    world.git(&ws, &["commit", "-q", "-am", "a broken grove.toml"]);

    let (mut child, lines) = watcher(&world, &["watch", "--json", "--interval", "5"], &[]);
    let failed = next_doc(&lines, 60, |d| d["inbox"] == "failed");
    assert_eq!(failed["state"], "error", "{failed}");

    std::fs::write(&config, good).unwrap();
    world.git(&ws, &["commit", "-q", "-am", "grove.toml mended"]);
    let back = next_doc(&lines, 30, |d| d["inbox"] != "failed");
    assert_eq!(back["state"], "idle", "{back}");
    assert!(back.get("error").is_none(), "{back}");
    stop(&mut child);
}

#[test]
fn a_full_read_is_due_an_interval_after_the_saved_one_whoever_read_it() {
    // A pot that logs each call, so the test can tell when a full read runs.
    let world = World::estate();
    let calls = world.root.join("pot-calls");
    std::fs::remove_file(world.bin.join("pot")).unwrap();
    world.stub(
        "pot",
        &format!(
            "#!/bin/sh\necho \"$@\" >>{calls}\nexec {pot} \"$@\"\n",
            calls = calls.display(),
            pot = world.root.join("stubs/pot").display()
        ),
    );
    let read = run(world.grove(&["inbox", "--json"])).json();
    assert!(calls.exists(), "a full read calls pot");
    std::fs::remove_file(&calls).unwrap();

    // Two watchers (two sessions) started just after a full read: neither reads, both report the saved one.
    let (mut one, one_lines) = watcher(&world, &["watch", "--json", "--interval", "600"], &[]);
    let (mut two, two_lines) = watcher(&world, &["watch", "--json", "--interval", "600"], &[]);
    for lines in [&one_lines, &two_lines] {
        let doc = next_doc(lines, 30, |_| true);
        assert_eq!(doc["reading"], false, "{doc}");
        assert_eq!(doc["observed_at"], read["observed_at"], "{doc}");
    }
    std::thread::sleep(Duration::from_secs(2));
    assert!(!calls.exists(), "no full read ran");
    stop(&mut one);
    stop(&mut two);
}

#[test]
fn a_read_that_could_not_save_is_an_error() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::build();
    assert_eq!(run(world.grove(&["inbox"])).code, 0);
    // The saved inbox's time is to the second: the next read must be in a later one.
    std::thread::sleep(Duration::from_millis(1100));
    let state = world.home.join(".local/state/grove");
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o555)).unwrap();
    let out = run(world.grove(&["watch", "--once", "--json"]));
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(out.code, 1, "{}", out.stdout);
    let json = out.json();
    assert_eq!(json["state"], "error");
    assert_eq!(json["inbox"], "failed");
    let message = json["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("could not save it in ~/.local/state/grove/inbox.json"),
        "{message}"
    );
}
