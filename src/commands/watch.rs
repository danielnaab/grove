//! `grove watch`: report the inbox as the terminal's program status, for a small background Rex pane
//! (`docs/reference/cli/watch.md`). Long-running and quiet; it reads, and changes nothing but grove's own state (the
//! saved inbox its full reads save, as `grove inbox` does).
//!
//! - A full read is due `watch.interval` (default 5 minutes) after the saved inbox's `observed_at`, whoever saved it:
//!   with a watcher in each of several sessions, or reads started from Rex's picker, the host still reads about once
//!   an interval. It is `grove inbox --no-wait --json`, as a child in a process group of its own. `--no-wait` and
//!   `inbox.lock` mean it never stacks on a read already running, here or elsewhere: it then prints the saved inbox
//!   (`cached`) and ends at once. A read still running when the next is due is waited for, not doubled. A read of its
//!   own that ends well but leaves no newer saved inbox (`saved::save` is best effort) counts as failed.
//! - About every 30 s, and when its read ends, it looks at the saved inbox (`inbox::saved`, as `--cached` does, with
//!   hidden items left out as they are now), so reads started elsewhere (Rex's picker) show up between its own.
//! - From that it reports one OSC 7501 record (`status`): `blocked` while an item of the needs-you tier is visible,
//!   `idle` when none is. Housekeeping alone is `idle`, as it is exit 0 for `grove inbox`. When some source could
//!   not be read (partial) and nothing visible needs you, it keeps the state of the last complete read, and says so,
//!   while that read is younger than twice the interval; otherwise it reports `error`. When its full read fails, it
//!   reports `error` until an inbox saved after that failure appears.
//! - Between those it sleeps: until the next look or read is due, or for a second at a time while a read runs.
//! - It ends on SIGINT, SIGTERM or SIGHUP (`children`'s handler): the read it started gets SIGTERM, so that it kills
//!   the tools it started, as `grove inbox` does when told to stop, and the record is cleared (`state=clear`).
//! - `--session ID` makes it one per ID on this host (an exclusive `flock` on `watch-ID.lock` in grove's state):
//!   a second ends at once, exit 0. Rex's start helper passes the Rex session's id.

use std::fmt::Write;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use crate::children;
use crate::context::Context;
use crate::error::{Error, Result};
use crate::exit::Exit;
use crate::inbox::{self, Inbox};
use crate::output;
use crate::status::{self, State};

/// How often the saved inbox is looked at between full reads (at most; never more seldom than the interval).
const LOOK: Duration = Duration::from_secs(30);
/// How long one full read may take before it is killed and counted as failed.
const READ_LIMIT: Duration = Duration::from_secs(600);
/// How long the loop sleeps at a time while a read runs, before it looks whether the read has ended.
const POLL: Duration = Duration::from_secs(1);
/// A partial inbox keeps the last complete read's state while that read is younger than this many intervals.
const KEEP_INTERVALS: u32 = 2;

/// The process group of the read running now (its leader's pid), 0 when none: for the signal hook. The leader is not
/// reaped while it is here, so the id cannot name another process's group.
static READ: std::sync::Mutex<i32> = std::sync::Mutex::new(0);

fn read_group() -> std::sync::MutexGuard<'static, i32> {
    READ.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Tell the running read's group to stop (SIGTERM): `grove inbox` then kills its tools' groups and ends.
fn stop_read() {
    let group = read_group();
    if let Some(pid) = rustix::process::Pid::from_raw(*group) {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::TERM);
    }
}

pub struct Args<'a> {
    /// One full read, one report, then exit with the inbox's exit code.
    pub once: bool,
    /// Seconds between full reads, overriding `watch.interval`.
    pub interval: Option<u64>,
    /// Run only if no other `grove watch --session ID` runs on this host.
    pub session: Option<&'a str>,
}

pub fn run(ctx: &Context, args: &Args) -> Result<Exit> {
    if std::env::var_os("POT_POLICY").is_some() {
        return Err(Error::new(
            "grove is inside a pot run (POT_POLICY is set): grove watch runs on the host, not in a run",
        )
        .try_("grove inbox"));
    }
    let interval = match args.interval {
        Some(secs) if crate::config::WATCH_INTERVAL_RANGE.contains(&secs) => Duration::from_secs(secs),
        Some(_) => {
            return Err(
                Error::new("--interval must be a number of seconds from 5 to 86400")
                    .try_("grove watch --help"),
            );
        }
        // A config that cannot be read is not the watcher's to report: its full read fails on it, and says so.
        None => crate::config::Config::load(&ctx.home)
            .map_or(crate::config::DEFAULT_WATCH_INTERVAL, |c| c.watch_interval),
    };
    let mut _session = None;
    if let Some(id) = args.session {
        let Some(lock) = session_lock(ctx, id)? else {
            already_running(ctx, id);
            return Ok(Exit::Ok);
        };
        _session = Some(lock);
    }
    let mut watch = Watch {
        writer: status::Writer::from_env(),
        terminal: std::io::IsTerminal::is_terminal(&std::io::stdout()),
        interval,
        ..Watch::default()
    };
    children::at_signal(stop_read);
    children::at_signal(status::clear);
    if args.once {
        return Ok(watch.once(ctx));
    }
    watch.forever(ctx)
}

/// `grove watch --session ID` when another holds ID.
fn already_running(ctx: &Context, id: &str) {
    if ctx.json {
        output::print_json(
            "watch",
            serde_json::json!({"host": ctx.host, "session": id, "already_running": true}),
        );
    } else {
        crate::outln!("grove watch is already running for session {id} on {}", ctx.host);
    }
}

/// The lock that makes `--session ID` one per host: held, or none when another process holds it.
fn session_lock(ctx: &Context, id: &str) -> Result<Option<std::fs::File>> {
    let dir = ctx.state_dir();
    let name: String = id
        .chars()
        .take(96)
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let path = dir.join(format!("watch-{name}.lock"));
    let cannot = |e: std::io::Error| {
        Error::new(format!("cannot lock {}: {e}", ctx.tilde(&path)))
            .try_(format!("ls -ld {}", ctx.tilde(&dir)))
    };
    std::fs::create_dir_all(&dir).map_err(cannot)?;
    let file = crate::forge::cache::private_file_keep(&path).map_err(cannot)?;
    match rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(Some(file)),
        Err(e) if e == rustix::io::Errno::WOULDBLOCK => Ok(None),
        Err(e) => Err(cannot(e.into())),
    }
}

/// A full read the watcher started.
struct Reading {
    child: Child,
    stdout: std::thread::JoinHandle<String>,
    stderr: std::thread::JoinHandle<String>,
    started: Instant,
}

#[derive(Default)]
struct Watch {
    writer: status::Writer,
    terminal: bool,
    interval: Duration,
    reading: Option<Reading>,
    /// The state the last complete (not partial) saved inbox gave, blocked or idle, and when that inbox was read.
    settled: Option<(State, SystemTime)>,
    /// The last full read's failure, and when: it stands until an inbox saved after it.
    failure: Option<(SystemTime, String)>,
    /// What the last printed line said, less its age, for output that is not a terminal.
    printed: Option<String>,
}

/// What one look found.
struct Report {
    state: State,
    /// `needs_you`, `clear`, `partial`, `failed` or `reading`.
    inbox: &'static str,
    /// Whether `state` was kept from an earlier look (a partial inbox with nothing visible that needs you).
    kept: bool,
    needs_you: usize,
    housekeeping: usize,
    unread: Vec<&'static str>,
    observed_at: Option<SystemTime>,
    error: Option<String>,
    title: String,
    summary: String,
    exit: Exit,
}

impl Watch {
    fn once(&mut self, ctx: &Context) -> Exit {
        self.start(ctx);
        // Block until the read ends: nothing else to do meanwhile.
        while self.reading.is_some() {
            self.finish(ctx, true);
        }
        let report = self.look(ctx);
        self.show(ctx, &report);
        report.exit
    }

    fn forever(&mut self, ctx: &Context) -> Result<Exit> {
        let look_every = LOOK.min(self.interval);
        let mut next_read = Instant::now();
        let mut next_look = Instant::now();
        loop {
            let now = Instant::now();
            if self.finish(ctx, false) {
                next_look = now;
            }
            if self.reading.is_none() && now >= next_read {
                // Due `interval` after the last saved read, whoever made it: N watchers make one read an interval.
                if let Some(later) = self.next_read_after(ctx, now) {
                    next_read = later;
                } else {
                    self.start(ctx);
                    next_read = now + self.interval;
                }
            }
            if now >= next_look {
                let report = self.look(ctx);
                self.show(ctx, &report);
                next_look = now + look_every;
            }
            let wake = if self.reading.is_some() {
                next_look.min(now + POLL)
            } else {
                next_look.min(next_read)
            };
            std::thread::sleep(wake.saturating_duration_since(Instant::now()));
        }
    }

    /// When a full read is due, if not now: `interval` after the saved inbox's `observed_at`, if that is later.
    fn next_read_after(&self, ctx: &Context, now: Instant) -> Option<Instant> {
        let saved = inbox::saved::load(ctx)?;
        let age = SystemTime::now()
            .duration_since(saved.observed_at.0)
            .unwrap_or(Duration::ZERO);
        self.interval
            .checked_sub(age)
            .filter(|left| !left.is_zero())
            .map(|left| now + left)
    }

    /// Start a full read: `grove inbox --no-wait` (this binary), its stderr kept for a failure's message.
    fn start(&mut self, ctx: &Context) {
        let exe = match std::env::current_exe() {
            Ok(exe) => exe,
            Err(e) => {
                self.failure = Some((SystemTime::now(), format!("cannot find grove's own binary: {e}")));
                return;
            }
        };
        let mut cmd = Command::new(exe);
        // `--json`, to tell its own read (which must have saved) from a busy `--no-wait` (`cached`: another read runs).
        cmd.args(["inbox", "--no-wait", "--json"])
            .current_dir(&ctx.home)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let spawned = {
            use std::os::unix::process::CommandExt;
            let mut group = read_group();
            cmd.process_group(0).spawn().inspect(|child| {
                *group = i32::try_from(child.id()).expect("a pid fits in i32");
            })
        };
        match spawned {
            Ok(mut child) => {
                let stdout = drain(child.stdout.take());
                let stderr = drain(child.stderr.take());
                self.reading = Some(Reading {
                    child,
                    stdout,
                    stderr,
                    started: Instant::now(),
                });
            }
            Err(e) => self.failure = Some((SystemTime::now(), format!("grove inbox could not start: {e}"))),
        }
    }

    /// If the running read has ended (or overran `READ_LIMIT`, and is killed), reap it and keep its outcome. True
    /// when one ended. `block` waits for it to end (`--once`, which has no limit but the signal).
    fn finish(&mut self, ctx: &Context, block: bool) -> bool {
        use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};
        let Some(reading) = &self.reading else {
            return false;
        };
        // Leave it a zombie (NOWAIT) until its group is no longer kept, so its pid, the group's id, is not reused.
        let pid = Pid::from_child(&reading.child);
        let mut how = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
        if !block {
            how |= WaitIdOptions::NOHANG;
        }
        let ended = matches!(waitid(WaitId::Pid(pid), how), Ok(Some(_)) | Err(_));
        let overran = !ended && reading.started.elapsed() > READ_LIMIT;
        if !ended && !overran {
            return false;
        }
        let Reading {
            mut child,
            stdout,
            stderr,
            ..
        } = self.reading.take().expect("a read is running");
        if overran {
            stop_read();
        }
        *read_group() = 0;
        if overran {
            // Reaped on a thread of its own: it ends when its tools are killed.
            std::thread::spawn(move || child.wait());
            self.failure = Some((
                SystemTime::now(),
                format!("grove inbox did not finish in {}m", READ_LIMIT.as_secs() / 60),
            ));
            return true;
        }
        let status = child.wait();
        let stdout = stdout.join().unwrap_or_default();
        let stderr = stderr.join().unwrap_or_default();
        let failed = match status {
            Ok(s) if matches!(s.code(), Some(0 | 3 | 10)) => match unsaved(ctx, &stdout) {
                // Another read was running (`--no-wait` printed the saved inbox): what that read saves is looked at.
                Saved::Busy => return true,
                Saved::Yes => None,
                Saved::No(why) => Some(why),
            },
            Ok(s) => Some(error_message(&stdout, &stderr).unwrap_or_else(|| match s.code() {
                Some(code) => format!("grove inbox exited with status {code}"),
                None => "grove inbox was killed".to_string(),
            })),
            Err(e) => Some(format!("grove inbox could not be waited for: {e}")),
        };
        match failed {
            Some(why) => self.failure = Some((SystemTime::now(), why)),
            None => self.failure = None,
        }
        true
    }

    /// The saved inbox, as it is now, and what to report from it.
    fn look(&mut self, ctx: &Context) -> Report {
        let ctx = Context {
            now: SystemTime::now(),
            ..ctx.clone()
        };
        let saved = inbox::saved::load(&ctx).map(|mut inbox| {
            inbox.drop_hidden();
            inbox
        });
        // A failure stands until an inbox saved after it (a read started elsewhere) shows the read works again.
        if let (Some((at, _)), Some(inbox)) = (&self.failure, &saved) {
            if inbox.observed_at.0 > *at {
                self.failure = None;
            }
        }
        if let Some((_, why)) = &self.failure {
            return Report {
                error: Some(why.clone()),
                title: "grove: the inbox could not be read".into(),
                summary: format!("the inbox could not be read: {why}"),
                ..Report::empty(State::Error, "failed", Exit::Error)
            };
        }
        let Some(inbox) = saved else {
            return if self.reading.is_some() {
                Report {
                    title: "grove: reading the inbox".into(),
                    summary: "reading the inbox (nothing saved yet)".into(),
                    ..Report::empty(State::Working, "reading", Exit::Ok)
                }
            } else {
                let why = "no saved inbox after a full read (is grove's state directory writable?)";
                Report {
                    error: Some(why.into()),
                    title: "grove: the inbox could not be read".into(),
                    summary: why.into(),
                    ..Report::empty(State::Error, "failed", Exit::Error)
                }
            };
        };
        self.judge(&inbox, ctx.now)
    }

    /// The report for a saved inbox (hidden items left out): `grove inbox`'s exit says which tier holds what.
    fn judge(&mut self, inbox: &Inbox, now: SystemTime) -> Report {
        let exit = super::inbox::exit(inbox);
        let needs_you = inbox.visible_needs_you();
        let unread = inbox.sources.failed();
        // Only a complete read settles a state; a partial one is kept from it while it is young enough.
        let keep_for = self.interval * KEEP_INTERVALS;
        let (state, what, kept) = match exit {
            Exit::NeedsYou => (State::Blocked, "needs_you", false),
            Exit::Partial if needs_you > 0 => (State::Blocked, "partial", false),
            Exit::Partial => match self.settled {
                Some((last, at)) if age_at(now, at) < keep_for => (last, "partial", true),
                _ => (State::Error, "partial", false),
            },
            _ => (State::Idle, "clear", false),
        };
        if matches!(exit, Exit::NeedsYou | Exit::Ok) {
            self.settled = Some((state, inbox.observed_at.0));
        }
        let mut summary = super::inbox::summary(inbox);
        if !unread.is_empty() {
            summary = format!("{summary} · unread: {}", unread.join(", "));
            match (kept, self.settled) {
                (true, Some((_, at))) => {
                    let _ = write!(
                        summary,
                        " (kept {} from the complete read {})",
                        state.name(),
                        output::age(now, at)
                    );
                }
                (false, Some((_, at))) if state == State::Error => {
                    let _ = write!(
                        summary,
                        " (the last complete read, {}, is too old to keep)",
                        output::age(now, at)
                    );
                }
                _ if state == State::Error => summary.push_str(" (no complete read yet)"),
                _ => {}
            }
        }
        let title = match (state, needs_you) {
            (State::Blocked, 1) => "grove: 1 needs you".to_string(),
            (State::Blocked, 0) => "grove: something needs you".to_string(),
            (State::Blocked, n) => format!("grove: {n} need you"),
            (State::Error, _) => "grove: the inbox is partial".to_string(),
            _ => "grove: nothing needs you".to_string(),
        };
        Report {
            kept,
            needs_you,
            housekeeping: inbox.summary.housekeeping,
            unread,
            observed_at: Some(inbox.observed_at.0),
            title,
            summary,
            ..Report::empty(state, what, exit)
        }
    }

    /// Report: the status record, then the line (redrawn at a terminal; printed when it changes otherwise).
    fn show(&mut self, ctx: &Context, report: &Report) {
        let now = SystemTime::now();
        let mut msg = report.summary.clone();
        if let Some(at) = report.observed_at {
            let _ = write!(msg, " · read {}", output::age(now, at));
        }
        self.writer.report(report.state, Some(&report.title), Some(&msg));
        let reading = self.reading.is_some();
        let key = format!(
            "{}|{}|{}|{:?}|{reading}",
            report.state.name(),
            report.inbox,
            report.summary,
            report.observed_at
        );
        if ctx.json {
            if self.printed.as_deref() != Some(key.as_str()) {
                print_json_line(ctx, report, reading);
                self.printed = Some(key);
            }
            return;
        }
        let mut line = format!("{} · {msg}", report.state.name());
        if reading {
            line.push_str(" · reading");
        }
        if self.terminal {
            // Home, clear to the end, the line: a redraw that a wrapped line cannot smear.
            crate::out!("\x1b[H\x1b[J{line}");
        } else if self.printed.as_deref() != Some(key.as_str()) {
            crate::outln!("{line}");
            self.printed = Some(key);
        }
    }
}

impl Report {
    fn empty(state: State, inbox: &'static str, exit: Exit) -> Report {
        Report {
            state,
            inbox,
            kept: false,
            needs_you: 0,
            housekeeping: 0,
            unread: Vec::new(),
            observed_at: None,
            error: None,
            title: String::new(),
            summary: String::new(),
            exit,
        }
    }
}

/// One report as a `grove/1` document on one line (JSON Lines: one per change).
fn print_json_line(ctx: &Context, report: &Report, reading: bool) {
    #[derive(serde::Serialize)]
    struct Doc<'a> {
        schema: &'static str,
        command: &'static str,
        host: &'a str,
        state: &'static str,
        inbox: &'static str,
        kept: bool,
        needs_you: usize,
        housekeeping: usize,
        unread: &'a [&'static str],
        observed_at: Option<String>,
        reading: bool,
        title: &'a str,
        summary: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<Error>,
    }
    let doc = Doc {
        schema: output::SCHEMA,
        command: "watch",
        host: &ctx.host,
        state: report.state.name(),
        inbox: report.inbox,
        kept: report.kept,
        needs_you: report.needs_you,
        housekeeping: report.housekeeping,
        unread: &report.unread,
        observed_at: report.observed_at.map(output::timestamp),
        reading,
        title: &report.title,
        summary: &report.summary,
        error: report
            .error
            .as_ref()
            .map(|e| Error::new(e.clone()).try_("grove inbox")),
    };
    crate::outln!("{}", serde_json::to_string(&doc).expect("the report serializes"));
}

/// A pipe read to its end on a thread of its own, so that a child never blocks writing to it.
fn drain(pipe: Option<impl std::io::Read + Send + 'static>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_string(&mut text);
        }
        text
    })
}

/// Whether a read that ended well saved what it read.
enum Saved {
    Yes,
    /// It was `--no-wait` finding another read running: it read nothing and printed the saved inbox.
    Busy,
    No(String),
}

/// From what the read printed (`grove inbox --json`) and the saved inbox now: `cached` means another read was running;
/// otherwise the saved inbox must be the one it read, or newer.
fn unsaved(ctx: &Context, stdout: &str) -> Saved {
    let printed: serde_json::Value = serde_json::from_str(stdout).unwrap_or_default();
    if printed["cached"] == true {
        return Saved::Busy;
    }
    let read_at = printed["observed_at"].as_str().and_then(output::parse_timestamp);
    let saved_at = inbox::saved::load(ctx).map(|inbox| inbox.observed_at.0);
    match (read_at, saved_at) {
        (Some(read), Some(saved)) if saved >= read => Saved::Yes,
        _ => Saved::No(format!(
            "grove inbox read the inbox but could not save it in {}",
            ctx.tilde(&inbox::saved::path(&ctx.state_dir()))
        )),
    }
}

/// How long before `now` a read at `at` was (zero for one in the future).
fn age_at(now: SystemTime, at: SystemTime) -> Duration {
    now.duration_since(at).unwrap_or(Duration::ZERO)
}

/// grove's error message from a failed `grove inbox --json`: its JSON error on stdout, or else the first line of
/// stderr that is not blank (`fix:` and `try:` follow it), for an error that came before grove could print JSON.
fn error_message(stdout: &str, stderr: &str) -> Option<String> {
    let printed: serde_json::Value = serde_json::from_str(stdout).unwrap_or_default();
    if let Some(message) = printed["error"]["message"].as_str() {
        return Some(message.to_string());
    }
    stderr
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.strip_prefix("grove: ").unwrap_or(l).to_string())
}
