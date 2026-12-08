//! A tool that does not finish: `tuteur status` past `sources.timeout` is killed with everything it started, and the
//! pins source is partial (exit 3), naming the repository.

mod common;

use common::{World, run, which};

#[test]
fn a_tuteur_status_past_the_timeout_is_killed_with_its_children_and_the_pins_are_partial() {
    let world = World::estate();
    let ws = world.home.join(".workstation");
    let toml = ws.join("grove/grove.toml");
    let mut text = std::fs::read_to_string(&toml).unwrap();
    text.push_str("\n[sources]\ntimeout = 1\n");
    std::fs::write(&toml, text).unwrap();
    world.git(&ws, &["commit", "-q", "-am", "sources.timeout = 1"]);

    // tuteur hangs in ~/src/app, with a child of its own (as git remote-https would be); elsewhere it is the fixture's.
    let pids = world.root.join("pids");
    std::fs::remove_file(world.bin.join("tuteur")).unwrap();
    world.stub(
        "tuteur",
        &format!(
            "#!/bin/sh\ncase \"$3\" in\n*/src/app)\n  {sleep} 60 &\n  echo $! >>{pids}\n  echo $$ >>{pids}\n  exec {sleep} 60 ;;\nesac\nexec {stub} \"$@\"\n",
            sleep = which("sleep").display(),
            pids = pids.display(),
            stub = world.root.join("stubs/tuteur").display(),
        ),
    );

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

    // Every process the stub started is gone.
    std::thread::sleep(std::time::Duration::from_millis(300));
    let pids = std::fs::read_to_string(&pids).unwrap();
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
