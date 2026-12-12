//! The mouse (`docs/concepts/inbox.md` §15): a click is a key, never a `y`. Rows are found in the areas the screen is
//! drawn in (`view::Areas`), so a click finds its row in every layout `z` gives and at every width (§16).
//!
//! | event | does |
//! |---|---|
//! | click on an item's row | select it; a second click on it soon after (a double click) is Enter |
//! | click on a folded line (for agents, elsewhere, housekeeping) | select it and open or close it (Enter, space, → and ←) |
//! | click on a key in the key bar | that key: `⏎ run` is Enter, `i details` is `i`, `q quit` is `q` |
//! | wheel over the list | move the selection |
//! | wheel over the detail pane | scroll its text |
//!
//! While a dialog, a menu, a prompt or the help is open the mouse does nothing (a click closes the help): only keys
//! answer them, so a click can never be the `y` a confirm class needs.

use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use super::app::{App, Intent, Mode, Row};
use super::keys;
use super::view::{self, Areas, List, Look};

/// Two clicks on the same row within this long are a double click.
pub const DOUBLE_CLICK: Duration = Duration::from_millis(400);
/// Rows the detail pane scrolls per notch of the wheel.
const DETAIL_ROWS: i32 = 3;

/// Handle one mouse event on a screen of `screen`'s size, at `at` (for double clicks).
pub fn handle(app: &mut App, event: MouseEvent, screen: Rect, at: Instant) -> Option<Intent> {
    let down = matches!(event.kind, MouseEventKind::Down(MouseButton::Left));
    match app.mode {
        Mode::List => {}
        Mode::Help if down => {
            app.mode = Mode::List;
            return None;
        }
        _ => return None,
    }
    let areas = Areas::of(app, screen);
    let point = Position::new(event.column, event.row);
    let list = inner(areas.list);
    match event.kind {
        MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
            let forward = event.kind == MouseEventKind::ScrollDown;
            if areas.list.contains(point) {
                app.step(if forward { 1 } else { -1 });
            } else if areas.detail.contains(point) {
                view::scroll_detail(app, screen, if forward { DETAIL_ROWS } else { -DETAIL_ROWS });
            }
            None
        }
        MouseEventKind::Down(MouseButton::Left) => {
            app.message = None;
            if list.contains(point) {
                return click_row(app, list, event.row - list.y, at);
            }
            if areas.footer.contains(point) {
                return key_bar(app, areas.footer, event.column);
            }
            None
        }
        _ => None,
    }
}

/// The inside of a bordered pane.
fn inner(area: Rect) -> Rect {
    ratatui::widgets::Block::bordered().inner(area)
}

/// A click on screen row `y` of the list's inside.
fn click_row(app: &mut App, list: Rect, y: u16, at: Instant) -> Option<Intent> {
    let look = Look::of(app);
    let key = List::of(app, &look, list).row_at(y)?.to_string();
    let double = app
        .last_click
        .take()
        .is_some_and(|(then, last)| last == key && at.saturating_duration_since(then) <= DOUBLE_CLICK);
    app.select(&key);
    match app.current_row() {
        Some(Row::Group { open, .. }) => {
            app.open(!open);
            None
        }
        Some(Row::Item { .. }) if double => keys::handle(app, press(KeyCode::Enter)),
        Some(Row::Item { .. }) => {
            app.last_click = Some((at, key));
            None
        }
        None => None,
    }
}

/// A click on the key bar: the key under it, as if typed.
fn key_bar(app: &mut App, footer: Rect, x: u16) -> Option<Intent> {
    let code = match view::key_bar_at(app, footer, x)? {
        "⏎" => KeyCode::Enter,
        // One entry for both: open what is closed, close what is open.
        "→ ←" => match app.current_row() {
            Some(Row::Group { open: false, .. }) => KeyCode::Right,
            _ => KeyCode::Left,
        },
        key => KeyCode::Char(key.chars().next()?),
    };
    keys::handle(app, press(code))
}

fn press(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}
