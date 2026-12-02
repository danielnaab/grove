//! The terminal: raw mode, the alternate screen and mouse capture while the dashboard is up, the normal screen while a step runs,
//! and the terminal given back on every way out (a return, an error, a panic).
//!
//! `Screen` restores the terminal when dropped. A panic hook restores it before the panic message is printed, so
//! the message lands on the normal screen and the shell is usable after it. SIGTERM, SIGHUP and SIGINT (which only
//! arrives outside raw mode, while a step runs) restore it too, then grove dies of the signal as it would have
//! (its shell sees 128 + N). Restoring twice is harmless.

use std::io::{Stdout, Write};
use std::sync::Once;

use crossterm::cursor::{Hide, Show};
use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event};
use crossterm::execute;
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

pub type Backend = CrosstermBackend<Stdout>;

/// The dashboard's screen. Dropping it gives the terminal back.
pub struct Screen {
    pub terminal: Terminal<Backend>,
}

impl Screen {
    pub fn enter() -> std::io::Result<Screen> {
        install_panic_hook();
        install_signal_handler()?;
        enter()?;
        match Terminal::new(CrosstermBackend::new(std::io::stdout())) {
            Ok(terminal) => Ok(Screen { terminal }),
            Err(e) => {
                restore();
                Err(e)
            }
        }
    }

    /// Give the terminal back for a step: the normal screen, cooked mode, no mouse capture, the cursor shown.
    pub fn suspend(&mut self) {
        restore();
    }

    /// Take the terminal again after a step, drop the keys typed meanwhile (a stray `y` or Enter must not act),
    /// and redraw everything.
    pub fn resume(&mut self) -> std::io::Result<()> {
        enter()?;
        discard_input();
        // A new terminal draws every cell on its first frame. (`Terminal::clear` asks the terminal for the cursor's
        // position, which a terminal may not answer.)
        execute!(std::io::stdout(), terminal::Clear(terminal::ClearType::All))?;
        self.terminal = Terminal::new(CrosstermBackend::new(std::io::stdout()))?;
        Ok(())
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        restore();
    }
}

fn enter() -> std::io::Result<()> {
    terminal::enable_raw_mode()?;
    if let Err(e) = execute!(std::io::stdout(), EnterAlternateScreen, EnableMouseCapture, Hide) {
        restore();
        return Err(e);
    }
    Ok(())
}

/// Leave raw mode, mouse capture and the alternate screen, and show the cursor. Best effort: it runs on the way out
/// of errors, panics and signals, and while a step runs (so the terminal selects text again).
pub fn restore() {
    let _ = terminal::disable_raw_mode();
    let _ = execute!(std::io::stdout(), DisableMouseCapture, LeaveAlternateScreen, Show);
    let _ = std::io::stdout().flush();
}

/// Restore the terminal before any panic's message, once per process.
fn install_panic_hook() {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore();
            previous(info);
        }));
    });
}

/// On SIGTERM, SIGHUP or SIGINT: restore the terminal, then take the signal's default action (die of it). A thread
/// waits for the signals, so nothing runs in the signal handler itself but signal-hook's self-pipe write.
fn install_signal_handler() -> std::io::Result<()> {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    static HANDLER: Once = Once::new();
    let mut result = Ok(());
    HANDLER.call_once(
        || match signal_hook::iterator::Signals::new([SIGTERM, SIGHUP, SIGINT]) {
            Ok(mut signals) => {
                std::thread::spawn(move || {
                    if let Some(signal) = signals.forever().next() {
                        restore();
                        let _ = signal_hook::low_level::emulate_default_handler(signal);
                        // Not reached for these signals; exit as a shell would report them, in case.
                        std::process::exit(128 + signal);
                    }
                });
            }
            Err(e) => result = Err(e),
        },
    );
    result
}

/// Drop every pending input event.
pub fn discard_input() {
    while event::poll(std::time::Duration::ZERO).unwrap_or(false) {
        if event::read().is_err() {
            break;
        }
    }
}

/// After a step: wait for one key press on the normal screen (raw mode only while waiting).
pub fn wait_for_key() {
    if terminal::enable_raw_mode().is_err() {
        return;
    }
    discard_input();
    loop {
        match event::read() {
            Ok(Event::Key(key)) if key.kind != event::KeyEventKind::Release => break,
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let _ = terminal::disable_raw_mode();
}

/// Put `text` on the terminal's clipboard with OSC 52, which works over ssh and, with `set-clipboard`, in tmux.
pub fn copy(text: &str) {
    let mut out = std::io::stdout();
    let _ = write!(out, "\x1b]52;c;{}\x07", base64(text.as_bytes()));
    let _ = out.flush();
}

/// Standard base64 with padding (RFC 4648), for OSC 52; std has none, and it is not worth a dependency.
pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_rfc_4648() {
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(super::base64(plain.as_bytes()), encoded);
        }
    }
}
