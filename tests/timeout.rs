//! A tool that does not finish: `tuteur status` past `sources.timeout` is killed with everything it started, and the
//! pins source is partial (exit 3), naming the repository. When grove is told to stop (SIGINT, SIGTERM) while it
//! runs, grove kills it too, then dies of the signal.

mod common;

use common::{World, run, which};

/// The estate with `sources.timeout = SECONDS`, and a tuteur that hangs in ~/src/app with a child of its own (as git
/// remote-https would be), writing both pids to the returned file; elsewhere it is the fixture's.
fn hanging_tuteur(seconds: u32) -> (World, std::path::PathBuf) {
    tuteur_in_app(seconds, "exec {sleep} 60")
}

/// The estate with `sources.timeout = SECONDS`, and a tuteur that, in ~/src/app, starts a child of its own that keeps
/// its stdout (`{sleep} 60 &`), writes both pids to the returned file, then runs `then` (`{sleep}` is sleep's path).
fn tuteur_in_app(seconds: u32, then: &str) -> (World, std::path::PathBuf) {
    let world = World::estate();
    let ws = world.home.join(".workstation");
    let toml = ws.join("grove/grove.toml");
    let text = std::fs::read_to_string(&toml).unwrap();
    std::fs::write(&toml, format!("{text}\n[sources]\ntimeout = {seconds}\n")).unwrap();
    world.git(&ws, &["commit", "-q", "-am", "sources.timeout"]);

    let pids = world.root.join("pids");
    std::fs::remove_file(world.bin.join("tuteur")).unwrap();
    world.stub(
        "tuteur",
        &format!(
            "#!/bin/sh\ncase \"$3\" in\n*/src/app)\n  {sleep} 60 &\n  echo $! >>{pids}\n  echo $$ >>{pids}\n  {then} ;;\nesac\nexec {stub} \"$@\"\n",
            then = then.replace("{sleep}", &which("sleep").display().to_string()),
            sleep = which("sleep").display(),
            pids = pids.display(),
            stub = world.root.join("stubs/tuteur").display(),
        ),
    );
    (world, pids)
}

/// Every process the stub started is gone (or a zombie no one has reaped yet).
fn all_gone(pids: &std::path::Path) {
    std::thread::sleep(std::time::Duration::from_millis(300));
    let pids = std::fs::read_to_string(pids).unwrap();
    assert_ne!(pids.trim(), "");
    for pid in pids.split_whitespace() {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        let state = stat.rsplit(')').next().unwrap_or("").trim_start().chars().next();
        assert!(
            stat.is_empty() || state == Some('Z'),
            "process {pid} is still running: {stat}"
        );
    }
}

#[test]
fn a_tuteur_status_past_the_timeout_is_killed_with_its_children_and_the_pins_are_partial() {
    let (world, pids) = hanging_tuteur(1);
    let started = std::time::Instant::now();
    let out = run(world.grove(&["inbox", "--json"]));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(15),
        "it waited for tuteur"
    );
    assert_eq!(out.code, 3, "{}", out.stderr);
    let json = out.json();
    assert_eq!(json["sources"]["tuteur"]["state"], "failed");
    let detail = json["sources"]["tuteur"]["detail"].as_str().unwrap();
    assert!(
        detail.starts_with("tuteur status in ~/src/app did not finish in 1s"),
        "{detail}"
    );

    let human = run(world.grove(&["inbox"]));
    assert_eq!(human.code, 3);
    assert!(
        human.stdout.contains(
            "? pins: tuteur status in ~/src/app did not finish in 1s (sources.timeout in grove.toml)"
        ),
        "{}",
        human.stdout
    );

    all_gone(&pids);
}

/// grove is sent `signal` while tuteur hangs: it kills tuteur's group and dies of the signal, at once.
fn stopped_by(signal: rustix::process::Signal, number: i32) {
    use std::os::unix::process::ExitStatusExt;
    let (world, pids) = hanging_tuteur(60);
    let mut grove = world
        .grove(&["inbox", "--json"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let started = std::time::Instant::now();
    while std::fs::read_to_string(&pids).unwrap_or_default().lines().count() < 2 {
        assert!(started.elapsed().as_secs() < 30, "tuteur never started");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let pid = rustix::process::Pid::from_child(&grove);
    rustix::process::kill_process(pid, signal).unwrap();
    let sent = std::time::Instant::now();
    let status = loop {
        if let Some(status) = grove.try_wait().unwrap() {
            break status;
        }
        assert!(sent.elapsed().as_secs() < 5, "grove did not stop");
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    assert_eq!(status.signal(), Some(number), "{status:?}");
    all_gone(&pids);
}

#[test]
fn sigint_kills_the_running_tools_and_grove_dies_of_it() {
    stopped_by(rustix::process::Signal::INT, 2);
}

#[test]
fn sigterm_kills_the_running_tools_and_grove_dies_of_it() {
    stopped_by(rustix::process::Signal::TERM, 15);
}

#[test]
fn a_tool_that_exits_but_leaves_a_child_holding_its_output_is_killed_at_the_timeout() {
    // tuteur ends at once, but a child it started keeps its stdout open: grove waited for that to close, with no
    // timeout. Now the timeout covers the whole run, output included.
    let (world, pids) = tuteur_in_app(1, "exit 0");
    let started = std::time::Instant::now();
    let out = run(world.grove(&["inbox", "--json"]));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(15),
        "it waited for the child holding tuteur's output"
    );
    assert_eq!(out.code, 3, "{}", out.stderr);
    let detail = out.json()["sources"]["tuteur"]["detail"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        detail.starts_with("tuteur status in ~/src/app did not finish in 1s"),
        "{detail}"
    );
    all_gone(&pids);
}
