//! Terminal status: OSC 7501 program-status records (Rex's Program Status Protocol), written by the dashboard and by
//! `grove watch` so that every Rex app shows that something needs you (`docs/reference/cli/watch.md`,
//! `docs/reference/cli/dashboard.md`).
//!
//! The record is pot's (`core/status.py` in pot, its "Terminal status" section): `ESC ] 7501 ; KEY=VALUE:… ESC \`
//! with `state`, `id` and `app`, then `title` and `msg` base64-encoded, each one line without control characters and
//! at most 192 and 2,048 bytes. grove's records are `app=grove` with `id=grove-watch` (`WATCH_ID`) or
//! `id=grove-dashboard` (`DASHBOARD_ID`), so they never replace pot's (`pot`), and each report replaces that
//! writer's last one in the pane. `clear` removes it.
//!
//! What to report is `Judge`'s: `blocked` while an item of the needs-you tier is visible, `idle` when none is (with
//! the agents tier's count in the title when it has items: `docs/concepts/tiers.md` §7.3), and for a partial inbox
//! the last complete read's state while that read is young enough, `error` after.
//!
//! Where: `GROVE_STATUS=auto` (the default) writes it on stdout when stdout is a terminal inside Rex (`REX_BLOCK`
//! set) and outside tmux, which drops an OSC it does not know. `GROVE_STATUS=on` writes it on stdout always (a
//! terminal that does not know it ignores it), `off` never.

use std::fmt::Write as _;
use std::io::Write;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use crate::exit::Exit;
use crate::inbox::Inbox;

/// `grove watch`'s record.
pub const WATCH_ID: &str = "grove-watch";
/// The dashboard's record.
pub const DASHBOARD_ID: &str = "grove-dashboard";
pub const APP: &str = "grove";
const TITLE_MAX: usize = 192;
const MSG_MAX: usize = 2048;

/// The states grove reports (of the protocol's `idle`, `working`, `done`, `blocked`, `error` and `clear`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Nothing needs you (an agent may have work).
    Idle,
    /// The first read is running and nothing is saved yet.
    Working,
    /// Something in the needs-you tier.
    Blocked,
    /// grove could not tell (`commands::watch` says when).
    Error,
    /// No record: the writer has ended.
    Clear,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::Idle => "idle",
            State::Working => "working",
            State::Blocked => "blocked",
            State::Error => "error",
            State::Clear => "clear",
        }
    }
}

/// One record, the bytes written to the terminal.
pub fn sequence(id: &str, state: State, title: Option<&str>, msg: Option<&str>) -> String {
    let mut pairs = vec![
        format!("state={}", state.name()),
        format!("id={id}"),
        format!("app={APP}"),
    ];
    if let Some(title) = title.filter(|t| !t.is_empty()) {
        pairs.push(format!("title={}", base64(clean(title, TITLE_MAX).as_bytes())));
    }
    if let Some(msg) = msg.filter(|m| !m.is_empty()) {
        pairs.push(format!("msg={}", base64(clean(msg, MSG_MAX).as_bytes())));
    }
    format!("\x1b]7501;{}\x1b\\", pairs.join(":"))
}

/// One line, no control characters (the protocol refuses a record with any), at most `limit` UTF-8 bytes, cut at a
/// character boundary.
fn clean(text: &str, limit: usize) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let c = if matches!(c, '\n' | '\t' | '\r') { ' ' } else { c };
        if c.is_control() {
            continue;
        }
        if out.len() + c.len_utf8() > limit {
            break;
        }
        out.push(c);
    }
    out
}

/// Standard base64 with padding (RFC 4648 §4); std has none, and this is all grove needs of it.
fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ABC[(n >> (18 - 6 * i)) as usize & 63]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Whether to write records, from `GROVE_STATUS`, `REX_BLOCK`, `TMUX` and whether stdout is a terminal.
pub fn enabled(var: impl Fn(&str) -> Option<String>, stdout_is_terminal: bool) -> bool {
    match var("GROVE_STATUS")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "on" | "1" | "yes" => true,
        "off" | "0" | "no" => false,
        _ => {
            stdout_is_terminal
                && var("REX_BLOCK").is_some_and(|v| !v.is_empty())
                && var("TMUX").is_none_or(|v| v.is_empty())
        }
    }
}

/// Whether this process writes records (set once by `Writer::from_env`), for the signal hook's `clear`.
static ON: AtomicBool = AtomicBool::new(false);
/// The id of this process's records (its one writer's, set by `Writer::from_env`), for `clear`.
static ID: OnceLock<&'static str> = OnceLock::new();

/// Writes records on stdout when they are enabled, and only when one differs from the last.
#[derive(Debug, Default)]
pub struct Writer {
    last: Option<String>,
}

impl Writer {
    /// The writer of this process's records, `id` (`WATCH_ID` or `DASHBOARD_ID`).
    pub fn from_env(id: &'static str) -> Writer {
        use std::io::IsTerminal;
        let on = enabled(|k| std::env::var(k).ok(), std::io::stdout().is_terminal());
        let _ = ID.set(id);
        ON.store(on, Ordering::SeqCst);
        Writer::default()
    }

    pub fn on() -> bool {
        ON.load(Ordering::SeqCst)
    }

    /// Report `state`; nothing when it is the record last written, or records are off.
    pub fn report(&mut self, state: State, title: Option<&str>, msg: Option<&str>) {
        let record = sequence(id(), state, title, msg);
        if !Writer::on() || self.last.as_deref() == Some(record.as_str()) {
            return;
        }
        write_record(&record);
        self.last = Some(record);
    }
}

fn id() -> &'static str {
    ID.get().copied().unwrap_or(WATCH_ID)
}

/// Remove grove's record (`state=clear`), when records are on: when the writer ends, and from the signal hook.
pub fn clear() {
    if Writer::on() {
        write_record(&sequence(id(), State::Clear, None, None));
    }
}

/// What a judged inbox says.
#[derive(Debug, Clone)]
pub struct Verdict {
    pub state: State,
    /// `needs_you`, `agents`, `clear` or `partial`.
    pub inbox: &'static str,
    /// Whether `state` was kept from an earlier complete read (a partial inbox with nothing visible that needs you).
    pub kept: bool,
    pub needs_you: usize,
    /// Visible items in the agents tier.
    pub agents: usize,
    pub unread: Vec<&'static str>,
    pub title: String,
    pub summary: String,
    pub exit: Exit,
}

/// Turns inboxes into states, one after another: only a complete read settles a state, and a partial inbox with
/// nothing visible that needs you keeps it while that read is younger than `keep_for`.
#[derive(Debug, Default)]
pub struct Judge {
    keep_for: Duration,
    /// The state the last complete (not partial) inbox gave, blocked or idle, and when that inbox was read.
    settled: Option<(State, SystemTime)>,
}

impl Judge {
    pub fn new(keep_for: Duration) -> Judge {
        Judge {
            keep_for,
            settled: None,
        }
    }

    /// The verdict on `inbox`, with its hidden items left out (`Inbox::drop_hidden`): `grove inbox`'s exit says which
    /// tier holds what.
    pub fn judge(&mut self, inbox: &Inbox, now: SystemTime) -> Verdict {
        use crate::commands::inbox as cli;
        let exit = cli::exit(inbox);
        let needs_you = inbox.visible_needs_you();
        let agents = inbox.visible_in(crate::inbox::AGENTS);
        let unread = inbox.sources.failed();
        let (state, what, kept) = match exit {
            Exit::NeedsYou => (State::Blocked, "needs_you", false),
            Exit::Partial if needs_you > 0 => (State::Blocked, "partial", false),
            Exit::Partial => match self.settled {
                Some((last, at)) if age_at(now, at) < self.keep_for => (last, "partial", true),
                _ => (State::Error, "partial", false),
            },
            Exit::ForAgents => (State::Idle, "agents", false),
            _ => (State::Idle, "clear", false),
        };
        if matches!(exit, Exit::NeedsYou | Exit::ForAgents | Exit::Ok) {
            self.settled = Some((state, inbox.observed_at.0));
        }
        let mut summary = cli::summary(inbox);
        if !unread.is_empty() {
            summary = format!("{summary} · unread: {}", unread.join(", "));
            match (kept, self.settled) {
                (true, Some((_, at))) => {
                    let _ = write!(
                        summary,
                        " (kept {} from the complete read {})",
                        state.name(),
                        crate::output::age(now, at)
                    );
                }
                (false, Some((_, at))) if state == State::Error => {
                    let _ = write!(
                        summary,
                        " (the last complete read, {}, is too old to keep)",
                        crate::output::age(now, at)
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
            _ if agents > 0 => format!("grove: nothing needs you · {agents} for agents"),
            _ => "grove: nothing needs you".to_string(),
        };
        Verdict {
            state,
            inbox: what,
            kept,
            needs_you,
            agents,
            unread,
            title,
            summary,
            exit,
        }
    }
}

/// How long ago `at` was, zero when it is in the future.
pub fn age_at(now: SystemTime, at: SystemTime) -> Duration {
    now.duration_since(at).unwrap_or(Duration::ZERO)
}

fn write_record(record: &str) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(record.as_bytes());
    let _ = out.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc_4648_vectors() {
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(plain.as_bytes()), encoded, "{plain:?}");
        }
    }

    #[test]
    fn a_record_is_pots_format_with_groves_id() {
        assert_eq!(
            sequence(WATCH_ID, State::Blocked, Some("grove: 2 need you"), Some("a\nb")),
            "\x1b]7501;state=blocked:id=grove-watch:app=grove:title=Z3JvdmU6IDIgbmVlZCB5b3U=:msg=YSBi\x1b\\"
        );
        assert_eq!(
            sequence(WATCH_ID, State::Clear, None, None),
            "\x1b]7501;state=clear:id=grove-watch:app=grove\x1b\\"
        );
        assert_eq!(
            sequence(DASHBOARD_ID, State::Idle, None, None),
            "\x1b]7501;state=idle:id=grove-dashboard:app=grove\x1b\\"
        );
    }

    #[test]
    fn clean_drops_control_characters_and_cuts_at_a_character() {
        assert_eq!(clean("a\x1b[1mb\x07c\td", 100), "a[1mbc d");
        assert_eq!(clean("ééé", 5), "éé");
    }

    #[test]
    fn auto_means_rex_outside_tmux_on_a_terminal() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| (*v).to_string())
        };
        assert!(enabled(env(&[("REX_BLOCK", "block:1")]), true));
        assert!(!enabled(env(&[("REX_BLOCK", "block:1")]), false));
        assert!(!enabled(
            env(&[("REX_BLOCK", "block:1"), ("TMUX", "/tmp/t,1,0")]),
            true
        ));
        assert!(!enabled(env(&[]), true));
        assert!(enabled(env(&[("GROVE_STATUS", "on")]), false));
        assert!(!enabled(
            env(&[("GROVE_STATUS", "off"), ("REX_BLOCK", "block:1")]),
            true
        ));
    }
}
