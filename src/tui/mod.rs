//! The dashboard: `grove` with no command at a terminal (`docs/concepts/inbox.md` §8). A thin view over the
//! library: the inbox pane is `grove inbox --all`'s items, the detail pane is `grove show`, the history is
//! `grove log`, Enter is `grove do` (through `act`'s policy, header and question), and `s`, `d`, `u` are `grove
//! snooze`, `dismiss` and `unhide`. It decides nothing the CLI does not.
//!
//! - `app`: the snapshot, the selection and the mode. `keys`: key -> state change or `Intent`. `mouse`: a click
//!   or the wheel -> the same (a click is a key, never a `y`). `view`: a pure render of the app, in the theme's
//!   colors (none with `NO_COLOR`). `term`: raw mode, the alternate screen, mouse capture, and restoring the
//!   terminal on every way out.
//! - **Refresh:** a thread re-derives the inbox (forges from the cache alone) on start, after every action, on
//!   `r` and every 10 s; another refreshes the forges' cache on start when it is stale, on `r` (now), and every
//!   5 minutes (forge decision 5). Keys never wait for either: the screen draws the latest snapshot, with its age.
//!   A forge item a step ran on since the cache was refreshed is marked `confirming` (`inbox::overlay`).
//! - **Running:** the dashboard leaves the alternate screen, re-derives the item and runs it only if it is still
//!   what was shown (`act::prepare`), prints what `grove do` prints, runs the steps with the terminal attached,
//!   waits for a key and comes back to a fresh refresh. Inside a pot run nothing runs.
//! - **Status:** after each refresh the dashboard reports the inbox as the terminal's program status (OSC 7501,
//!   `id=grove-dashboard`; `status`): `blocked` while an item of the needs-you tier is visible, `idle` when none is,
//!   `error` when the inbox could not be read, or was partial for longer than `KEEP_FOR` with nothing visible that
//!   needs you. So a dashboard left open in a Rex tab marks that tab and its session when something needs you. The
//!   record is cleared when the dashboard ends, however it ends.

pub mod app;
pub mod keys;
pub mod mouse;
pub mod term;
pub mod view;

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

use crossterm::event::{self, Event};

use crate::context::Context;
use crate::error::{Error, Result};
use crate::exit::Exit;
use crate::inbox::{self, ForgeMode};
use crate::log::Confirmed;
use crate::status::{self, State};
use app::{App, Intent, Snapshot};

/// How often local facts are re-read while the screen is open.
pub const LOCAL_EVERY: Duration = Duration::from_secs(10);
/// How often the forges are refreshed while the screen is open: their cache's TTL (forge decision 5).
pub const FORGE_EVERY: Duration = Duration::from_secs(300);
/// How long quitting waits for a forge refresh in flight, so its cache lock is released.
const QUIT_WAIT: Duration = Duration::from_secs(3);
/// How long a partial inbox with nothing visible that needs you keeps the last complete read's state: two forge
/// refreshes, as `grove watch` keeps it for two intervals.
pub const KEEP_FOR: Duration = Duration::from_secs(600);

/// Clears the dashboard's status record when dropped: on `q`, an error, or a panic's unwinding.
struct ClearStatus;

impl Drop for ClearStatus {
    fn drop(&mut self) {
        status::clear();
    }
}

/// The status a refresh gives: its state, title and message.
pub fn status_of(
    judge: &mut status::Judge,
    result: &std::result::Result<Snapshot, String>,
    now: SystemTime,
) -> (State, String, String) {
    match result {
        Ok(snapshot) => {
            let mut inbox = snapshot.inbox.clone();
            inbox.drop_hidden();
            let v = judge.judge(&inbox, now);
            (v.state, v.title, v.summary)
        }
        Err(why) => (
            State::Error,
            "grove: the inbox could not be read".to_string(),
            format!("the inbox could not be read: {why}"),
        ),
    }
}

/// What the background threads report.
enum Done {
    Local(Box<std::result::Result<Snapshot, String>>),
    Forge,
}

/// Open the dashboard and run it until `q`.
#[allow(clippy::too_many_lines)] // the event loop: draw, take results, refresh, handle one key
pub fn run(ctx: &Context) -> Result<Exit> {
    let (done_tx, done) = mpsc::channel();
    let local = spawn_local(ctx, done_tx.clone());
    let forge = spawn_forge(ctx, done_tx);
    let mut screen = term::Screen::enter()
        .map_err(|e| Error::new(format!("cannot open the dashboard: {e}")).try_("grove inbox"))?;
    let mut app = App::new(&ctx.host);
    app.color = crate::theme::color_from_env();
    let mut writer = status::Writer::from_env(status::DASHBOARD_ID);
    crate::children::at_signal(status::clear);
    let _clear = ClearStatus;
    let mut judge = status::Judge::new(KEEP_FOR);
    writer.report(State::Working, Some("grove: reading the inbox"), None);
    let _ = local.send(());
    let _ = forge.send(ForgeMode::Auto); // refresh on start when stale
    app.forge_refreshing = true;
    let mut last_local = Instant::now();
    let mut last_forge = Instant::now();
    let mut counter = crate::act::Counter::default();

    loop {
        screen
            .terminal
            .draw(|frame| view::draw(frame, &app, SystemTime::now()))
            .map_err(|e| Error::new(format!("cannot draw the dashboard: {e}")))?;

        // What the threads finished.
        loop {
            match done.try_recv() {
                Ok(Done::Local(result)) => {
                    let (state, title, msg) = status_of(&mut judge, &result, SystemTime::now());
                    writer.report(state, Some(&title), Some(&msg));
                    app.apply(*result);
                    last_local = Instant::now();
                }
                Ok(Done::Forge) => {
                    app.forge_refreshing = false;
                    app.refreshing = true;
                    let _ = local.send(());
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    return Err(Error::new("the dashboard's refresh threads stopped").try_("grove inbox"));
                }
            }
        }
        if !app.refreshing && last_local.elapsed() >= LOCAL_EVERY {
            app.refreshing = true;
            let _ = local.send(());
        }
        if !app.forge_refreshing && last_forge.elapsed() >= FORGE_EVERY {
            app.forge_refreshing = true;
            last_forge = Instant::now();
            let _ = forge.send(ForgeMode::Auto);
        }

        if !event::poll(Duration::from_millis(250)).unwrap_or(false) {
            continue;
        }
        let intent = match event::read() {
            Ok(Event::Key(key)) => keys::handle(&mut app, key),
            Ok(Event::Mouse(mouse)) => {
                let size = screen
                    .terminal
                    .size()
                    .map_err(|e| Error::new(format!("cannot read the terminal's size: {e}")))?;
                let area = ratatui::layout::Rect::new(0, 0, size.width, size.height);
                mouse::handle(&mut app, mouse, area, Instant::now())
            }
            _ => None, // a resize redraws on the next pass
        };
        let Some(intent) = intent else {
            continue;
        };
        match intent {
            Intent::Quit => break,
            Intent::Refresh => {
                app.refreshing = true;
                app.forge_refreshing = true;
                last_forge = Instant::now();
                let _ = forge.send(ForgeMode::Refresh);
                let _ = local.send(());
            }
            Intent::Run { item, confirmed } => {
                screen.suspend();
                run_item(ctx, &item, confirmed, &mut counter);
                term::wait_for_key();
                screen
                    .resume()
                    .map_err(|e| Error::new(format!("cannot reopen the dashboard: {e}")))?;
                app.refreshing = true;
                let _ = local.send(());
            }
            Intent::RunMany { items } => {
                screen.suspend();
                for item in &items {
                    run_one(ctx, item, Confirmed::Answer, &mut counter);
                }
                println!("press a key to return to grove");
                term::wait_for_key();
                screen
                    .resume()
                    .map_err(|e| Error::new(format!("cannot reopen the dashboard: {e}")))?;
                app.refreshing = true;
                let _ = local.send(());
            }
            Intent::Copy(line) => {
                term::copy(&line);
                app.message = Some(format!("copied: {line}"));
            }
            hiding => hide(&mut app, ctx, &local, hiding),
        }
    }

    // Let a forge refresh in flight finish (briefly), so its cache lock is not left behind.
    if app.forge_refreshing {
        let until = Instant::now() + QUIT_WAIT;
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            match done.recv_timeout(left) {
                Ok(Done::Forge) | Err(RecvTimeoutError::Disconnected | RecvTimeoutError::Timeout) => break,
                Ok(Done::Local(_)) => {}
            }
        }
    }
    drop(screen);
    Ok(Exit::Ok)
}

/// `s`, `S`, `d`, `u`: `grove snooze`, `dismiss` and `unhide`, at the rev shown. Say what happened, and refresh.
fn hide(app: &mut App, ctx: &Context, local: &Sender<()>, intent: Intent) {
    let dir = ctx.state_dir();
    let now = SystemTime::now();
    let done = match intent {
        Intent::Snooze { id, rev, duration } => {
            let entry = crate::hide::snooze(&rev, now, duration);
            crate::hide::set(&dir, &id, &entry).map(|()| entry.display())
        }
        Intent::Dismiss { id, rev } => {
            let entry = crate::hide::dismiss(&rev, now);
            crate::hide::set(&dir, &id, &entry).map(|()| entry.display())
        }
        Intent::Unhide { id } => crate::hide::remove(&dir, &id).map(|_| "unhidden".to_string()),
        _ => return,
    };
    app.message = Some(match done {
        Ok(what) => what,
        Err(e) => format!("grove: {}", e.message),
    });
    app.refreshing = true;
    let _ = local.send(());
}

/// The thread that re-derives the inbox and reads the log, one request at a time (requests made meanwhile are one).
fn spawn_local(ctx: &Context, done: Sender<Done>) -> Sender<()> {
    let (tx, rx) = mpsc::channel::<()>();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        while rx.recv().is_ok() {
            while rx.try_recv().is_ok() {}
            if done.send(Done::Local(Box::new(snapshot(&ctx)))).is_err() {
                break;
            }
        }
    });
    tx
}

/// The thread that refreshes the forges' cache. `Refresh` wins over `Auto` among requests made meanwhile.
fn spawn_forge(ctx: &Context, done: Sender<Done>) -> Sender<ForgeMode> {
    let (tx, rx): (Sender<ForgeMode>, Receiver<ForgeMode>) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        while let Ok(mut mode) = rx.recv() {
            while let Ok(more) = rx.try_recv() {
                if more == ForgeMode::Refresh {
                    mode = more;
                }
            }
            let now = Context {
                now: SystemTime::now(),
                ..ctx.clone()
            };
            let _ = inbox::refresh_forges(&now, mode);
            if done.send(Done::Forge).is_err() {
                break;
            }
        }
    });
    tx
}

/// One snapshot, as of now: the inbox with hidden items (forges from the cache) and the action log.
pub fn snapshot(base: &Context) -> std::result::Result<Snapshot, String> {
    let ctx = Context {
        now: SystemTime::now(),
        ..base.clone()
    };
    let mut inbox = inbox::derive(&ctx, ForgeMode::Cached).map_err(|e| e.message)?;
    let actions = crate::log::read(&ctx.state_dir())
        .map(|(a, _)| a)
        .unwrap_or_default();
    // Local facts are read now; a forge item's are as old as the cache: a step on it since then is "confirming".
    let at = inbox.observed_at.0;
    inbox::overlay(&mut inbox.items, &actions, |_| at);
    Ok(Snapshot { ctx, inbox, actions })
}

/// Run an item as `grove do` would at a terminal, on the normal screen: re-derive it, check it is what was shown,
/// print the header, run, and say how it ended.
fn run_item(
    base: &Context,
    shown: &crate::inbox::Item,
    confirmed: Confirmed,
    counter: &mut crate::act::Counter,
) {
    run_one(base, shown, confirmed, counter);
    println!("press a key to return to grove");
}

/// One item's run, as `run_item`, without waiting.
fn run_one(
    base: &Context,
    shown: &crate::inbox::Item,
    confirmed: Confirmed,
    counter: &mut crate::act::Counter,
) {
    let ctx = Context {
        now: SystemTime::now(),
        ..base.clone()
    };
    println!();
    let item = match crate::act::prepare(&ctx, shown) {
        Ok(item) => item,
        Err((why, try_)) => {
            for line in crate::act::header(&ctx, shown) {
                println!("{line}");
            }
            println!("not run: {why}");
            if let Some(try_) = try_ {
                println!("  try: {try_}");
            }
            println!();
            return;
        }
    };
    for line in crate::act::header(&ctx, &item) {
        println!("{line}");
    }
    match crate::act::run(&ctx, &item, confirmed, crate::act::Via::Tui, counter, false) {
        Ok(_) => match crate::act::read_again_loaded(&ctx, &[&item], ForgeMode::Cached) {
            Some(after) if after.items.iter().all(|i| i.id != item.id) => {
                println!("ended: {} {} is no longer in the inbox", item.kind, item.short);
            }
            Some(_) => println!("still in the inbox: grove show {}", item.short),
            None => println!("? the inbox could not be read again: grove inbox"),
        },
        Err(e) => eprintln!("{e}"),
    }
    println!();
}
