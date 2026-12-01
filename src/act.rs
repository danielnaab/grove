//! Acting on items (`docs/concepts/inbox.md` §4): the confirm policy, the prompt, and running steps.
//!
//! The policy is one function, so every front end (the CLI's prompt now, the TUI's dialog later) agrees on what
//! needs a `y`:
//!
//! - `read` and `local` run at once at a terminal; without one only with `--execute` (logged as such).
//! - `push`, `sign`, `merge` and `host` need a fresh `y` at a terminal, one per invocation, and never run without
//!   one.
//!
//! Steps run as the person: argv exec'd without a shell, in the step's `cwd`, with grove's environment and the
//! terminal's stdin, stdout and stderr. Output is never captured. Each step's start and end go to the action log.

use std::io::{BufRead, Write};
use std::process::{Command, Stdio};
use std::time::Instant;

use serde::Serialize;

use crate::context::Context;
use crate::error::Result;
use crate::inbox::Item;
use crate::log::{self, Confirmed};
use crate::step::{Class, Step};

/// What the policy says to do with an item that may run here.
#[derive(Debug, PartialEq, Eq)]
pub enum Policy {
    /// Run without asking.
    Run(Confirmed),
    /// Ask for a fresh `y`.
    Ask,
    /// A person has to decide; the reason.
    NeedsYou(String),
}

/// The confirm policy for a class, given whether stdin is a terminal and whether `--execute` was given.
pub fn policy(class: Class, tty: bool, execute: bool) -> Policy {
    match class {
        Class::Read | Class::Local if tty => Policy::Run(Confirmed::Key),
        Class::Read | Class::Local if execute => Policy::Run(Confirmed::Execute),
        Class::Read | Class::Local => {
            Policy::NeedsYou("no terminal; read and local steps run without one only with --execute".into())
        }
        Class::Push | Class::Sign | Class::Merge | Class::Host if tty => Policy::Ask,
        Class::Push | Class::Sign | Class::Merge | Class::Host => Policy::NeedsYou(format!(
            "{} steps need a fresh y at a terminal, and never run without one",
            class.name()
        )),
        Class::None => Policy::NeedsYou("there is nothing to run".into()),
        Class::Manual => Policy::NeedsYou("a step is for a person to do".into()),
    }
}

/// Ask `question` on `out` and read one line from `input`: only `y` runs; anything else, or end of input,
/// declines.
pub fn ask(question: &str, input: &mut impl BufRead, out: &mut impl Write) -> bool {
    let _ = write!(out, "{question} [y/N] ");
    let _ = out.flush();
    let mut answer = String::new();
    match input.read_line(&mut answer) {
        Ok(0) | Err(_) => {
            let _ = writeln!(out);
            false
        }
        Ok(_) => answer.trim() == "y",
    }
}

/// One step's outcome.
#[derive(Debug, Clone, Serialize)]
pub struct Ran {
    pub argv: Vec<String>,
    pub cwd: std::path::PathBuf,
    /// The exit code, or null when the step was killed by a signal or could not start.
    pub exit: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signal: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Ran {
    pub fn ok(&self) -> bool {
        self.exit == Some(0)
    }

    /// `exit 2`, `killed by signal 9`, `could not start: …`.
    pub fn outcome(&self) -> String {
        match (self.exit, self.signal, &self.error) {
            (_, _, Some(error)) => format!("could not start: {error}"),
            (Some(code), _, _) => format!("exit {code}"),
            (None, Some(signal), _) => format!("killed by signal {signal}"),
            (None, None, None) => "no exit code".into(),
        }
    }
}

/// Numbers actions within one invocation, so `TIME-PID-N` is unique per host.
#[derive(Default)]
pub struct Counter(usize);

/// Run an item's steps in order, stopping at the first that fails. Human progress goes to stdout unless
/// `quiet` (JSON), where the steps' stdout goes to stderr, so grove's stdout stays one document.
pub fn run(
    ctx: &Context,
    item: &Item,
    confirmed: Confirmed,
    counter: &mut Counter,
    quiet: bool,
) -> Result<Vec<Ran>> {
    let state = ctx.state_dir();
    let who = log::who();
    let of = item.next.len();
    let mut done = Vec::new();
    for (n, step) in item.next.iter().enumerate() {
        let Step::Run { argv, cwd, class } = step else {
            break; // a manual step never reaches here: runs_here is false
        };
        counter.0 += 1;
        let started = std::time::SystemTime::now();
        let action = format!(
            "{}-{}-{}",
            crate::output::timestamp(started).replace(['-', ':'], ""),
            std::process::id(),
            counter.0
        );
        log::append(
            &state,
            &log::Start {
                log: 1,
                event: "start",
                action: &action,
                at: crate::output::timestamp(started),
                who: &who,
                via: "cli",
                host: &ctx.host,
                item: &item.id,
                rev: &item.rev,
                class: *class,
                confirmed,
                step: n + 1,
                of,
                argv,
                cwd,
                grove: env!("CARGO_PKG_VERSION"),
            },
        )?;
        let shown = crate::inbox::shown_step(ctx, &Step::run(argv.clone(), cwd, *class));
        let shown = shown
            .split_once(" && ")
            .filter(|(cd, _)| cd.starts_with("cd "))
            .map_or(shown.as_str(), |(_, rest)| rest)
            .to_string();
        if !quiet {
            println!("step {} of {of}: {shown}", n + 1);
        }
        let _ = std::io::stdout().flush();
        let clock = Instant::now();
        let ran = spawn(argv, cwd, quiet);
        let ms = u64::try_from(clock.elapsed().as_millis()).unwrap_or(u64::MAX);
        log::append(
            &state,
            &log::End {
                log: 1,
                event: "end",
                action: &action,
                at: crate::output::timestamp(std::time::SystemTime::now()),
                exit: ran.exit,
                signal: ran.signal,
                ms,
                error: ran.error.clone(),
            },
        )?;
        if !quiet {
            println!("step {} of {of}: {}", n + 1, ran.outcome());
        }
        let ok = ran.ok();
        done.push(ran);
        if !ok {
            if !quiet {
                eprintln!(
                    "grove: step {} of {of} failed ({}): {shown}",
                    n + 1,
                    done.last().map(Ran::outcome).unwrap_or_default()
                );
            }
            break;
        }
    }
    Ok(done)
}

fn spawn(argv: &[String], cwd: &std::path::Path, quiet: bool) -> Ran {
    use std::os::unix::process::ExitStatusExt;
    let mut ran = Ran {
        argv: argv.to_vec(),
        cwd: cwd.to_path_buf(),
        exit: None,
        signal: None,
        error: None,
    };
    let Some((program, rest)) = argv.split_first() else {
        ran.error = Some("an empty argv".into());
        return ran;
    };
    let mut command = Command::new(program);
    command.args(rest).current_dir(cwd);
    if quiet {
        // Keep grove's stdout for its JSON: the step's stdout goes to the terminal's stderr.
        if let Ok(fd) = std::os::fd::AsFd::as_fd(&std::io::stderr()).try_clone_to_owned() {
            command.stdout(Stdio::from(fd));
        }
    }
    match command.status() {
        Ok(status) => {
            ran.exit = status.code();
            ran.signal = status.signal();
        }
        Err(e) => ran.error = Some(format!("{program}: {e}")),
    }
    ran
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirm_policy() {
        use Class::*;
        for class in [Read, Local] {
            assert_eq!(policy(class, true, false), Policy::Run(Confirmed::Key));
            assert_eq!(policy(class, false, true), Policy::Run(Confirmed::Execute));
            assert!(matches!(policy(class, false, false), Policy::NeedsYou(_)));
        }
        for class in [Push, Sign, Merge, Host] {
            assert_eq!(policy(class, true, false), Policy::Ask);
            assert_eq!(policy(class, true, true), Policy::Ask);
            assert!(matches!(policy(class, false, true), Policy::NeedsYou(_)));
            assert!(matches!(policy(class, false, false), Policy::NeedsYou(_)));
        }
        assert!(matches!(policy(Manual, true, true), Policy::NeedsYou(_)));
        assert!(matches!(policy(None, true, true), Policy::NeedsYou(_)));
    }

    #[test]
    fn only_a_y_runs() {
        let answer = |text: &str| {
            let mut out = Vec::new();
            ask("run it?", &mut text.as_bytes(), &mut out)
        };
        assert!(answer("y\n"));
        assert!(!answer("yes\n"));
        assert!(!answer("Y\n"));
        assert!(!answer("\n"));
        assert!(!answer("n\n"));
        assert!(!answer("yy\n"));
        assert!(!answer(""));
        let mut out = Vec::new();
        ask("run it?", &mut "y\n".as_bytes(), &mut out);
        assert_eq!(String::from_utf8(out).unwrap(), "run it? [y/N] ");
    }
}
