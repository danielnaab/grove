//! External sources behind one boundary: the contracts grove reads as data.
//!
//! Each tool is run and its JSON turned into facts keyed by checkout path. Nothing outside this module knows the
//! contracts' shapes. A tool's state:
//!
//! - `absent`: the tool is not on `PATH`. Its facts are `unknown` and this alone is not partial (exit 0).
//! - `failed`: the tool ran but failed, or printed JSON that does not match the contract. Its facts are
//!   `unknown` and the exit code is 3.
//! - `ok`.
//!
//! Repository facts (`facts`: `*.facts.json` at a main checkout's `HEAD`, such as notebook-kit's `tasks/1`) run no
//! tool: they are read from git objects.
//!
//! Contracts: `status/1` from `tuteur status --json` (pins), `runs/1` or `runs/2` from `pot runs --json` (runs),
//! `release/1` from `tuteur release verify --json` (a provider's latest release, checked; tuteur 0.3.1) and
//! `doctor/1` from `pot doctor --json` (this host's pot, for its report; pot 0.7.0). Their schemas and golden
//! fixtures are copied into `tests/contracts/`. A tool too old to have a command gives `unknown` facts, never an
//! error: its output is not the contract's, so the reason names the release that has it.
//!
//! The pins tool is `tuteur`, else `graft` (tuteur's name before 0.1.0), chosen once by `PATH`, not per checkout:
//! tuteur 0.1.x reads graft's layout too (`.scions/`, graft's README marker, `graft.nix`, an input named `graft`),
//! while graft does not know tuteur's. So tuteur answers for every checkout, and graft only stands in where tuteur
//! is not installed. Facts name the tool that answered; the report's `tuteur` source covers both.

mod doctor;
pub mod facts;
pub mod landing;
mod pot;
mod release;
pub mod release_check;
pub mod runner;
mod tuteur;

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub use doctor::{HostPot, Mark};
pub use pot::{Run, Runs, Stop, Thread};
pub use release::Release;
pub use tuteur::Pins;

use crate::context::Context;
use crate::fact::Fact;
use crate::pins::Pin;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", content = "detail", rename_all = "lowercase")]
pub enum State {
    Ok,
    Absent(String),
    Failed(String),
}

impl State {
    /// Several readers' states as one: `failed` with each reason once, in order (`; `-joined), when any failed; else
    /// `ok`. (The repository facts readers are never absent.)
    pub fn merge(states: impl IntoIterator<Item = State>) -> State {
        let mut reasons: Vec<String> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for state in states {
            if let State::Failed(why) | State::Absent(why) = state {
                for part in why.split("; ") {
                    if seen.insert(part.to_string()) {
                        reasons.push(part.to_string());
                    }
                }
            }
        }
        if reasons.is_empty() {
            State::Ok
        } else {
            State::Failed(reasons.join("; "))
        }
    }
}

/// The sources' states, as every JSON document that shows facts reports them.
#[derive(Debug, Serialize)]
pub struct Report {
    pub git: State,
    /// The pins tool: tuteur, or graft standing in for it.
    pub tuteur: State,
    pub pot: State,
}

impl Report {
    /// `(column, state)` for each source whose facts are unknown, for the `? pins: ...` lines.
    pub fn unknown(&self) -> Vec<(&'static str, &State)> {
        [("pins", &self.tuteur), ("runs", &self.pot)]
            .into_iter()
            .filter(|(_, s)| **s != State::Ok)
            .collect()
    }

    pub fn partial(&self) -> bool {
        [&self.git, &self.tuteur, &self.pot]
            .into_iter()
            .any(|s| matches!(s, State::Failed(_)))
    }
}

/// The tool that reads pins: its name (`tuteur` or `graft`) and path.
struct PinsTool {
    name: &'static str,
    path: PathBuf,
}

const NO_PINS_TOOL: &str = "tuteur not found on PATH";
const NO_RELEASE_VERIFY: &str = "tuteur release verify gave no release/1 (tuteur 0.3.1 or later has it)";
const GRAFT_NO_RELEASE: &str = "graft has no release verify (tuteur 0.3.1 or later has it)";

pub struct Sources {
    pins: Option<PinsTool>,
    pot: std::result::Result<Vec<pot::Run>, State>,
}

impl Sources {
    /// Find tuteur (else graft), and leave pot unread: for commands that show no runs.
    pub fn pins_only() -> Sources {
        let pins = ["tuteur", "graft"]
            .into_iter()
            .find_map(|name| on_path(name).map(|path| PinsTool { name, path }));
        Sources {
            pins,
            pot: Err(State::Absent("pot is not read by this command".into())),
        }
    }

    /// Find tuteur (else graft) and pot, and read pot's runs once.
    pub fn load() -> Sources {
        let pot = match on_path("pot") {
            None => Err(State::Absent("pot not found on PATH".into())),
            Some(pot) => run(&pot, &["runs", "--json"], "pot runs")
                .and_then(|out| pot::parse(&out).map_err(|e| format!("pot runs --json: {e}")))
                .map_err(State::Failed),
        };
        let pins = ["tuteur", "graft"]
            .into_iter()
            .find_map(|name| on_path(name).map(|path| PinsTool { name, path }));
        Sources { pins, pot }
    }

    /// The `pins` fact for a checkout. The pins tool runs only where `.gitmodules` exists (tuteur and graft both
    /// pin with submodules): elsewhere there are none.
    pub fn pins(&self, ctx: &Context, checkout: &Path) -> Fact<Pins> {
        self.status(ctx, checkout, tuteur::parse)
    }

    /// The pins `status/1` names in a checkout (tuteur's own and its patterns'), for `grove rollout`.
    pub fn pinned(&self, ctx: &Context, checkout: &Path) -> Fact<Vec<Pin>> {
        self.status(ctx, checkout, tuteur::parse_pins)
    }

    /// Run `tuteur status -C CHECKOUT --json` and read it with `parse`.
    fn status<T: Default>(
        &self,
        ctx: &Context,
        checkout: &Path,
        parse: fn(&[u8]) -> std::result::Result<T, String>,
    ) -> Fact<T> {
        let Some(tool) = &self.pins else {
            return Fact::unknown(NO_PINS_TOOL, "tuteur", ctx.now);
        };
        if !checkout.join(".gitmodules").exists() {
            return Fact::known(T::default(), ".gitmodules", ctx.now);
        }
        let dir = checkout.to_string_lossy();
        let name = tool.name;
        let result = run(
            &tool.path,
            &["status", "-C", &dir, "--json"],
            &format!("{name} status in {}", ctx.tilde(checkout)),
        )
        .and_then(|out| {
            parse(&out).map_err(|e| format!("{name} status --json in {}: {e}", ctx.tilde(checkout)))
        });
        match result {
            Ok(value) => Fact::known(value, name, ctx.now),
            Err(reason) => Fact::unknown(reason, name, ctx.now),
        }
    }

    /// The pins tool's state over the facts a command read: absent, else the first failure, else ok.
    pub fn tuteur_state<'a, T: 'a>(&self, facts: impl IntoIterator<Item = &'a Fact<T>>) -> State {
        if self.pins.is_none() {
            return State::Absent(NO_PINS_TOOL.into());
        }
        let failed: Vec<&String> = facts.into_iter().filter_map(|p| p.value.as_ref().err()).collect();
        match failed.as_slice() {
            [] => State::Ok,
            [one] => State::Failed((*one).clone()),
            [first, rest @ ..] => State::Failed(format!("{first} (and {} more)", rest.len())),
        }
    }

    /// A provider's release `tag` at `commit`, as `tuteur release verify -C CHECKOUT --json TAG` checks it. tuteur
    /// prints the report whatever the result (exit 1 for a fail, 3 for an unknown), so the exit code is not read.
    pub fn release(&self, ctx: &Context, checkout: &Path, tag: &str, commit: &str) -> Fact<Release> {
        let tool = match &self.pins {
            None => return Fact::unknown(NO_PINS_TOOL, release::SOURCE, ctx.now),
            Some(t) if t.name != "tuteur" => {
                return Fact::unknown(GRAFT_NO_RELEASE, release::SOURCE, ctx.now);
            }
            Some(t) => t,
        };
        let dir = checkout.to_string_lossy();
        let out = output_of(
            &tool.path,
            &["release", "verify", "-C", &dir, "--json", tag],
            None,
        );
        let result = out.and_then(|(stdout, first)| {
            if stdout.iter().all(u8::is_ascii_whitespace) {
                return Err(format!("{NO_RELEASE_VERIFY}: {first}"));
            }
            release::parse(&stdout, tag, commit).map_err(|e| format!("tuteur release verify --json: {e}"))
        });
        match result {
            Ok(value) => Fact::known(value, release::SOURCE, ctx.now),
            Err(reason) => Fact::unknown(reason, release::SOURCE, ctx.now),
        }
    }

    /// Whether commit `sha` may be tagged as release `version`, and the steps that tag it, as `tuteur release check
    /// -C CHECKOUT --json VERSION SHA` publishes them (`release_check`). Unknown, with the reason, without tuteur, with
    /// a tuteur that has no `release check`, or when its output is not the contract's.
    pub fn release_check(
        &self,
        ctx: &Context,
        checkout: &Path,
        version: &str,
        sha: &str,
    ) -> Fact<release_check::Check> {
        const SOURCE: &str = "tuteur release check";
        let tool = match &self.pins {
            None => return Fact::unknown(NO_PINS_TOOL, SOURCE, ctx.now),
            Some(t) if t.name != "tuteur" => {
                return Fact::unknown("graft has no release check", SOURCE, ctx.now);
            }
            Some(t) => t,
        };
        let dir = checkout.to_string_lossy();
        let result = output_of(
            &tool.path,
            &["release", "check", "-C", &dir, "--json", version, sha],
            None,
        )
        .and_then(|(stdout, first)| {
            if stdout.iter().all(u8::is_ascii_whitespace) {
                return Err(format!(
                    "tuteur release check is not available ({first}): this tuteur has no release check"
                ));
            }
            release_check::parse(&stdout, sha, checkout)
                .map_err(|e| format!("tuteur release check --json: {e}"))
        });
        match result {
            Ok(check) => Fact::known(check, SOURCE, ctx.now),
            Err(reason) => Fact::unknown(reason, SOURCE, ctx.now),
        }
    }

    /// The releases' state: absent with no tuteur, or when tuteur printed no release/1 for any release (a tuteur
    /// older than 0.3.1); else ok, and each release it could not check is its own unknown fact.
    pub fn release_state(&self, facts: &[&Fact<Release>]) -> State {
        match &self.pins {
            None => State::Absent(NO_PINS_TOOL.into()),
            Some(t) if t.name != "tuteur" => State::Absent(GRAFT_NO_RELEASE.into()),
            Some(_)
                if !facts.is_empty()
                    && facts
                        .iter()
                        .all(|f| f.value.as_ref().is_err_and(|r| r.starts_with(NO_RELEASE_VERIFY))) =>
            {
                State::Absent(facts[0].value.as_ref().err().cloned().unwrap_or_default())
            }
            Some(_) => State::Ok,
        }
    }

    /// Every run pot listed, for the inbox; or pot's state when it could not be read.
    pub fn all_runs(&self) -> std::result::Result<&[pot::Run], &State> {
        self.pot.as_deref()
    }

    /// The `runs` fact for a checkout: pot's runs whose workspace is this checkout.
    pub fn runs(&self, ctx: &Context, checkout: &Path) -> Fact<Runs> {
        match &self.pot {
            Ok(runs) => Fact::known(pot::runs_in(runs, checkout), "pot", ctx.now),
            Err(State::Absent(reason) | State::Failed(reason)) => {
                Fact::unknown(reason.clone(), "pot", ctx.now)
            }
            Err(State::Ok) => unreachable!("an error state is never Ok"),
        }
    }

    /// The report, given the pins facts this command read (the pins tool's state is the worst of them).
    pub fn report<'a>(&self, pins: impl IntoIterator<Item = &'a Fact<Pins>>) -> Report {
        let tuteur = self.tuteur_state(pins);
        let pot = match &self.pot {
            Ok(_) => State::Ok,
            Err(state) => state.clone(),
        };
        Report {
            git: State::Ok,
            tuteur,
            pot,
        }
    }
}

/// This host's pot, from `pot doctor --json` (run from `/`, so no repository's kits are read). pot prints the
/// document whether or not a row is marked (exit 0 or 1). No pot, or one older than 0.7.0, is `unknown`.
pub fn host_pot(ctx: &Context) -> HostPot {
    doctor(ctx).0
}

/// This host's pot doctor, and the source's state: `absent` with no pot, or a pot older than 0.7.0 (no doctor/1);
/// `failed` when pot doctor could not run or printed something that is not doctor/1.
pub fn doctor(ctx: &Context) -> (HostPot, State) {
    let at = crate::output::timestamp(ctx.now);
    let Some(pot) = on_path("pot") else {
        let reason = "pot not found on PATH";
        return (HostPot::unknown(reason, at), State::Absent(reason.into()));
    };
    let result = output_of(&pot, &["doctor", "--json"], Some(Path::new("/")))
        .map_err(State::Failed)
        .and_then(|(stdout, first)| {
            if stdout.iter().all(u8::is_ascii_whitespace) {
                return Err(State::Absent(format!(
                    "pot doctor --json gave no doctor/1 (pot 0.7.0 or later has it): {first}"
                )));
            }
            doctor::parse(&stdout, at.clone()).map_err(|e| State::Failed(format!("pot doctor --json: {e}")))
        });
    match result {
        Ok(pot) => (pot, State::Ok),
        Err(state) => {
            let reason = match &state {
                State::Absent(r) | State::Failed(r) => r.clone(),
                State::Ok => String::new(),
            };
            (HostPot::unknown(reason, at), state)
        }
    }
}

/// Seconds one run of a tool may take (`sources.timeout`); `Setup::load` sets it from the config.
static TIMEOUT: AtomicU64 = AtomicU64::new(crate::config::DEFAULT_TOOL_TIMEOUT.as_secs());

/// How long one run of a tool may take from now on (`sources.timeout`).
pub fn set_timeout(timeout: Duration) {
    TIMEOUT.store(timeout.as_secs().max(1), Ordering::Relaxed);
}

/// Run `cmd` with stdin closed and its output captured, in a process group of its own (killed if grove is told to
/// stop: `children`), for at most `sources.timeout`, its output included. Past it, the whole group is killed (a tool's
/// children too: `git remote-https` waiting on the network, or one that keeps the tool's output open after the tool
/// ends) and the run is an error that says so: `WHAT did not finish in 20s`.
///
/// The tool is not reaped until its group is no longer kept: until then its pid, and so its group's id, cannot be
/// given to another process, so neither the timeout's kill nor a signal's can reach a group that is not the tool's.
fn capture(mut cmd: Command, what: &str) -> std::result::Result<Output, String> {
    use std::io::Read;
    use std::sync::mpsc::RecvTimeoutError;
    enum Event {
        Exited(std::io::Result<()>),
        Stdout(Vec<u8>),
        Stderr(Vec<u8>),
    }
    let timeout = Duration::from_secs(TIMEOUT.load(Ordering::Relaxed));
    let deadline = std::time::Instant::now() + timeout;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Kept while it runs: grove kills the group if it is told to stop (`children`).
    let (mut child, group) =
        crate::children::spawn(&mut cmd).map_err(|e| format!("{what} could not start: {e}"))?;
    let (send, events) = std::sync::mpsc::channel();
    let drain = |pipe: Option<Box<dyn Read + Send>>, event: fn(Vec<u8>) -> Event| {
        let send = send.clone();
        std::thread::spawn(move || {
            let mut out = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut out);
            }
            let _ = send.send(event(out));
        });
    };
    drain(
        child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>),
        Event::Stdout,
    );
    drain(
        child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>),
        Event::Stderr,
    );
    let pid = rustix::process::Pid::from_child(&child);
    std::thread::spawn(move || {
        use rustix::process::{WaitIdOptions, waitid};
        // Wait for it to end, but leave it a zombie (NOWAIT): `child.wait()` reaps it below.
        let exited = loop {
            match waitid(
                rustix::process::WaitId::Pid(pid),
                WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
            ) {
                Err(e) if e == rustix::io::Errno::INTR => {}
                other => break other.map(|_| ()).map_err(std::io::Error::from),
            }
        };
        let _ = send.send(Event::Exited(exited));
    });
    let (mut exited, mut stdout, mut stderr) = (None, None, None);
    let failed = loop {
        if exited.is_some() && stdout.is_some() && stderr.is_some() {
            break None;
        }
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match events.recv_timeout(left) {
            Ok(Event::Exited(Ok(()))) => exited = Some(()),
            Ok(Event::Exited(Err(e))) => break Some(format!("{what} could not be waited for: {e}")),
            Ok(Event::Stdout(out)) => stdout = Some(out),
            Ok(Event::Stderr(out)) => stderr = Some(out),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                break Some(format!(
                    "{what} did not finish in {}s (sources.timeout in grove.toml)",
                    timeout.as_secs()
                ));
            }
        }
    };
    if let Some(failed) = failed {
        group.kill();
        drop(group);
        // Reaped on a thread of its own: a process in uninterruptible sleep dies only when it wakes. The readers end
        // with the group (a child that left it keeps them).
        std::thread::spawn(move || child.wait());
        return Err(failed);
    }
    drop(group);
    let status = child
        .wait()
        .map_err(|e| format!("{what} could not be waited for: {e}"))?;
    Ok(Output {
        status,
        stdout: stdout.unwrap_or_default(),
        stderr: stderr.unwrap_or_default(),
    })
}

/// Run a tool for a document it prints whatever its exit code: its stdout, and its first stderr line (for the
/// reason, when stdout is empty).
fn output_of(
    program: &Path,
    args: &[&str],
    cwd: Option<&Path>,
) -> std::result::Result<(Vec<u8>, String), String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let name = program
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let out = capture(cmd, &format!("{name} {}", args[0]))?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let first = stderr
        .lines()
        .find(|l| !l.trim().is_empty())
        .map_or_else(|| format!("no output ({})", out.status), str::to_string);
    Ok((out.stdout, first))
}

/// Run a tool and return its stdout, or why it failed.
fn run(program: &Path, args: &[&str], what: &str) -> std::result::Result<Vec<u8>, String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    let out = capture(cmd, what)?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    let first = stderr
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("no message");
    Err(format!("{what} failed ({}): {first}", out.status))
}

/// An executable named `name` on `PATH`.
pub fn on_path(name: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|p| {
            p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}
