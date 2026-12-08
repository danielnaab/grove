//! The tools grove starts in process groups of their own (`sources::capture`), and what becomes of them when grove is
//! told to stop.
//!
//! A tool runs in its own process group so that a timeout can kill it with everything it started. The cost is that the
//! terminal's Ctrl-C no longer reaches it, and a SIGTERM or SIGHUP to grove never did. So grove keeps the groups it
//! started and has not reaped, and on SIGINT, SIGTERM or SIGHUP it kills every one of them (SIGKILL), runs the
//! dashboard's terminal restore if the dashboard is up, then dies of the signal itself (a shell reports 130 for
//! SIGINT).
//!
//! The handling is signal-hook's self-pipe: the signal handler only writes to a pipe, and a thread does the rest, so
//! nothing but that write runs in the handler. It is installed when grove first starts a tool (or the dashboard
//! starts), and it only adds the kill to what the default action does: grove still dies of the signal, and a
//! `grove do` step, which runs in grove's own group, still gets the terminal's Ctrl-C itself.
//!
//! When grove is killed with SIGKILL nothing runs, and the tools run on until their own ends (Linux's `PR_SET_PDEATHSIG` would
//! need code between fork and exec, which is `unsafe`, and covers the direct child only, not its group).

use std::sync::{Mutex, Once};

/// The process groups grove started and has not reaped.
static GROUPS: Mutex<Vec<i32>> = Mutex::new(Vec::new());
/// What to run before grove dies of a signal (the dashboard's terminal restore).
static AT_SIGNAL: Mutex<Vec<fn()>> = Mutex::new(Vec::new());

fn groups() -> std::sync::MutexGuard<'static, Vec<i32>> {
    GROUPS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Start `cmd` as the leader of a new process group, and keep the group until the returned guard is dropped. A
/// signal that arrives while it starts waits for the group to be kept, so it never misses one.
pub fn spawn(cmd: &mut std::process::Command) -> std::io::Result<(std::process::Child, Group)> {
    use std::os::unix::process::CommandExt;
    install();
    let mut live = groups();
    let child = cmd.process_group(0).spawn()?;
    let id = i32::try_from(child.id()).expect("a pid fits in i32");
    live.push(id);
    Ok((child, Group(id)))
}

/// A process group grove started; dropping it stops keeping it. Drop it before reaping the group's leader: once the
/// leader is reaped its pid, which is the group's id, may be given to another process.
#[derive(Debug)]
pub struct Group(i32);

impl Group {
    /// Kill every process in the group.
    pub fn kill(&self) {
        kill(self.0);
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        groups().retain(|g| *g != self.0);
    }
}

fn kill(group: i32) {
    if let Some(pid) = rustix::process::Pid::from_raw(group) {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
}

/// Run `hook` before grove dies of SIGINT, SIGTERM or SIGHUP, after its tools are killed.
pub fn at_signal(hook: fn()) {
    install();
    AT_SIGNAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(hook);
}

/// Watch for SIGINT, SIGTERM and SIGHUP, once per process. If the watch cannot be set up, signals keep their default
/// action (grove dies, its tools run on).
fn install() {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let Ok(mut signals) = signal_hook::iterator::Signals::new([SIGINT, SIGTERM, SIGHUP]) else {
            return;
        };
        std::thread::spawn(move || {
            if let Some(signal) = signals.forever().next() {
                for group in groups().iter() {
                    kill(*group);
                }
                let hooks = AT_SIGNAL
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone();
                for hook in hooks {
                    hook();
                }
                let _ = signal_hook::low_level::emulate_default_handler(signal);
                // Not reached for these signals; exit as a shell would report them, in case.
                std::process::exit(128 + signal);
            }
        });
    });
}
