//! Keys -> intents (`docs/concepts/inbox.md` §8). A key changes the app's state (selection, mode, filter) or
//! returns an `Intent` for the event loop; what may run, and whether it needs a `y`, is `act`'s to say.
//!
//! | key | does |
//! |---|---|
//! | `j` `k`, arrows, `g` `G`, PgUp PgDn | move |
//! | Enter | run: `read`/`local` at once; a confirm class opens a dialog where only `y` runs; on a folded line (for agents, elsewhere, housekeeping), open or close it |
//! | `.` | the item's menu: Enter's action and its alternatives (`grove do ITEM --alt KEY`); Enter or 1-9 chooses |
//! | `i` | the details in the detail pane: ids, revs, digests and facts |
//! | `m` | mark a pull request to land or merge; Enter with marks runs them all after one `y` (one push or merge each) |
//! | space, → / ← | open / close a folded line: a repository's for agents or housekeeping, a host's elsewhere |
//! | `c` | copy the steps as a shell line (OSC 52); the only action on another host's or a manual item |
//! | `s`, `S` | snooze 1d; snooze for a duration you type |
//! | `d`, `u` | dismiss; unhide |
//! | `a` | show hidden items too |
//! | `/` | filter by text (Enter keeps it, Esc clears it) |
//! | `R` | only the release group |
//! | `h` | the history as a pane |
//! | `z` | the layout: list 60/40, list 75/25, detail only |
//! | `r` | refresh everything now, the forges too |
//! | `?` | help |
//! | `q`, Ctrl-C | quit |

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use super::app::{App, Intent, Mode, Row};
use crate::act::{self, Policy};
use crate::log::Confirmed;
use crate::step::Step;

/// `s` snoozes for a day, as `grove snooze ITEM` does.
pub const SNOOZE: Duration = Duration::from_secs(86_400);

/// Handle one key.
pub fn handle(app: &mut App, key: KeyEvent) -> Option<Intent> {
    if key.kind == KeyEventKind::Release {
        return None;
    }
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        return Some(Intent::Quit);
    }
    app.message = None;
    match std::mem::replace(&mut app.mode, Mode::List) {
        Mode::List => list(app, key),
        Mode::Confirm(item) => {
            // Only a fresh `y` runs; any other key declines. A dialog that could not show every line offers no `y`.
            let hidden = app.hidden_lines.replace(0);
            if hidden > 0 {
                app.message = Some(format!(
                    "not run: {hidden} lines of the dialog were hidden; make the terminal larger, or run grove do {} \
                     in a terminal",
                    item.short
                ));
                return None;
            }
            if key.code == KeyCode::Char('y') && key.modifiers.difference(KeyModifiers::SHIFT).is_empty() {
                Some(Intent::Run {
                    item,
                    confirmed: Confirmed::Answer,
                })
            } else {
                app.message = Some(format!("not run: declined ({} {})", item.kind, item.short));
                None
            }
        }
        Mode::Menu { item, cursor } => menu(app, *item, cursor, key),
        Mode::ConfirmMany(items) => {
            let hidden = app.hidden_lines.replace(0);
            if hidden > 0 {
                app.message = Some(format!(
                    "not run: {hidden} lines of the dialog were hidden; make the terminal larger"
                ));
                return None;
            }
            if key.code == KeyCode::Char('y') && key.modifiers.difference(KeyModifiers::SHIFT).is_empty() {
                app.marked.clear();
                Some(Intent::RunMany { items })
            } else {
                let what = if items.iter().any(|i| i.merges.is_some()) {
                    "to land or merge"
                } else {
                    "to land"
                };
                app.message = Some(format!("not run: declined ({} {what})", items.len()));
                None
            }
        }
        Mode::Help => None,
        Mode::Filter => {
            match key.code {
                KeyCode::Enter => {}
                KeyCode::Esc => app.filter.clear(),
                KeyCode::Backspace => {
                    app.filter.pop();
                    app.mode = Mode::Filter;
                }
                KeyCode::Char(c) => {
                    app.filter.push(c);
                    app.mode = Mode::Filter;
                }
                _ => app.mode = Mode::Filter,
            }
            app.reselect();
            None
        }
        Mode::Duration(mut text) => match key.code {
            KeyCode::Enter => {
                let item = app.current()?;
                if let Some(duration) = crate::output::parse_duration(&text) {
                    Some(Intent::Snooze {
                        id: item.id.clone(),
                        rev: item.rev.clone(),
                        duration,
                    })
                } else {
                    app.message = Some(format!("a duration is Nh, Nd or Nw (such as 1d), not {text}"));
                    None
                }
            }
            KeyCode::Esc => None,
            KeyCode::Backspace => {
                text.pop();
                app.mode = Mode::Duration(text);
                None
            }
            KeyCode::Char(c) => {
                text.push(c);
                app.mode = Mode::Duration(text);
                None
            }
            _ => {
                app.mode = Mode::Duration(text);
                None
            }
        },
    }
}

fn list(app: &mut App, key: KeyEvent) -> Option<Intent> {
    match key.code {
        KeyCode::Char('q') => return Some(Intent::Quit),
        KeyCode::Char('j') | KeyCode::Down => app.step(1),
        KeyCode::Char('k') | KeyCode::Up => app.step(-1),
        KeyCode::PageDown => app.step(10),
        KeyCode::PageUp => app.step(-10),
        KeyCode::Char('g') | KeyCode::Home => app.jump(false),
        KeyCode::Char('G') | KeyCode::End => app.jump(true),
        KeyCode::Char('z') => app.split = app.split.next(),
        KeyCode::Enter if !app.marked.is_empty() => return land_marked(app),
        KeyCode::Enter => {
            let line = match app.current_row() {
                Some(Row::Group { open, .. }) => Some(open),
                _ => None,
            };
            if let Some(open) = line {
                app.open(!open);
                return None;
            }
            return enter(app);
        }
        KeyCode::Char(' ') | KeyCode::Right => {
            app.open(true);
        }
        KeyCode::Left => {
            app.open(false);
        }
        KeyCode::Char('c' | 's' | 'S' | 'd' | 'u' | '.') if on_line(app) => {}
        KeyCode::Char('.') => {
            let item = app.current()?.clone();
            app.mode = Mode::Menu {
                item: Box::new(item),
                cursor: 0,
            };
        }
        KeyCode::Char('i') => app.details = !app.details,
        KeyCode::Char('m') => mark(app),
        KeyCode::Char('c') => return copy(app),
        KeyCode::Char('s') => {
            let item = app.current()?;
            return Some(Intent::Snooze {
                id: item.id.clone(),
                rev: item.rev.clone(),
                duration: SNOOZE,
            });
        }
        KeyCode::Char('S') => {
            app.current()?;
            app.mode = Mode::Duration(String::new());
        }
        KeyCode::Char('d') => {
            let item = app.current()?;
            return Some(Intent::Dismiss {
                id: item.id.clone(),
                rev: item.rev.clone(),
            });
        }
        KeyCode::Char('u') => {
            let item = app.current()?;
            if item.hidden.is_none() {
                app.message = Some(format!("{} {} is not hidden", item.kind, item.short));
                return None;
            }
            if item
                .hidden
                .as_ref()
                .is_some_and(|h| h.how == crate::hide::SCRATCH)
            {
                app.message = Some(format!(
                    "{} {} is a run in a scratch workspace, hidden by default (a shows it)",
                    item.kind, item.short
                ));
                return None;
            }
            return Some(Intent::Unhide { id: item.id.clone() });
        }
        KeyCode::Char('a') => {
            app.show_hidden = !app.show_hidden;
            app.reselect();
        }
        KeyCode::Char('/') => app.mode = Mode::Filter,
        KeyCode::Esc => {
            app.filter.clear();
            app.marked.clear();
            app.reselect();
        }
        KeyCode::Char('R') => {
            app.release_only = !app.release_only;
            app.reselect();
        }
        KeyCode::Char('h') => app.history_open = !app.history_open,
        KeyCode::Char('r') => return Some(Intent::Refresh),
        KeyCode::Char('?') => app.mode = Mode::Help,
        _ => {}
    }
    None
}

/// Whether a folded tier's line is selected; if so, say what it takes (item keys act on items).
fn on_line(app: &mut App) -> bool {
    let (name, tier) = match app.current_row() {
        Some(Row::Group { line, tier, .. }) => (line.name, tier),
        _ => return false,
    };
    let what = match tier {
        crate::inbox::AGENTS => "a repository's items for agents",
        crate::inbox::ELSEWHERE => "a host's items, shown here and run there",
        _ => "a repository's housekeeping",
    };
    app.message = Some(format!("{name}: {what} (⏎ or → opens it)"));
    true
}

/// A key in an item's menu: move, choose (Enter, or the entry's number), or close (anything else). Choosing does
/// what Enter does with that entry: entry 0 is the item's `next`, the others its alternatives.
fn menu(app: &mut App, item: crate::inbox::Item, cursor: usize, key: KeyEvent) -> Option<Intent> {
    let entries = 1 + item.alternatives.len();
    let chosen = match key.code {
        KeyCode::Char('j') | KeyCode::Down => {
            app.mode = Mode::Menu {
                item: Box::new(item),
                cursor: (cursor + 1).min(entries - 1),
            };
            return None;
        }
        KeyCode::Char('k') | KeyCode::Up => {
            app.mode = Mode::Menu {
                item: Box::new(item),
                cursor: cursor.saturating_sub(1),
            };
            return None;
        }
        KeyCode::Enter => cursor,
        KeyCode::Char(c @ '1'..='9') => {
            let n = c as usize - '1' as usize;
            if n >= entries {
                app.mode = Mode::Menu {
                    item: Box::new(item),
                    cursor,
                };
                return None;
            }
            n
        }
        _ => return None,
    };
    let item = if chosen == 0 {
        item
    } else {
        let key = item.alternatives[chosen - 1].key;
        item.choose(key)?
    };
    act_on(app, item)
}

/// `m`: mark (or unmark) the selected pull request to land or merge; anything else says it is none.
fn mark(app: &mut App) {
    let Some(item) = app.current() else {
        return;
    };
    if item.land_or_merge().is_none() {
        app.message = Some(format!(
            "{} {}: m marks pull requests to land or merge; this is none",
            item.kind, item.short
        ));
        return;
    }
    let id = item.id.clone();
    if !app.marked.remove(&id) {
        app.marked.insert(id);
    }
}

/// Enter with marks: land or merge every marked pull request, after one `y` (as `grove do A B`): Enter's Merge or
/// Land, else its Land. Each must still be one grove can land or merge, and may run here; each is re-derived just
/// before its steps, and one that changed is skipped and reported (reserved-steps note §1.4).
fn land_marked(app: &mut App) -> Option<Intent> {
    let marked: Vec<crate::inbox::Item> = app.marked_items().into_iter().cloned().collect();
    if marked.is_empty() {
        app.marked.clear();
        app.message = Some("the marked pull requests are no longer listed".into());
        return None;
    }
    let mut lands = Vec::new();
    for item in &marked {
        let Some(land) = item.land_or_merge() else {
            app.message = Some(format!(
                "{} {}: no longer one grove can land or merge",
                item.kind, item.short
            ));
            return None;
        };
        if let Err((why, _)) = act::may_run(&land, None)
            .and_then(|()| act::confirm(&land, true, false, app.ctx().and_then(|c| c.agent)).map(|_| ()))
        {
            app.message = Some(format!("not run: {} {}: {why}", land.kind, land.short));
            return None;
        }
        lands.push(land);
    }
    app.mode = Mode::ConfirmMany(lands);
    None
}

/// Enter: what `grove do` would do with this item at a terminal, from `act`: run at once, ask for a `y`, or say
/// why not.
fn enter(app: &mut App) -> Option<Intent> {
    let item = app.current()?.clone();
    act_on(app, item)
}

/// What `grove do` would do with this item (or one of its alternatives) at a terminal.
fn act_on(app: &mut App, item: crate::inbox::Item) -> Option<Intent> {
    if item.next.is_empty() {
        let more = if item.alternatives.is_empty() {
            ""
        } else {
            " (. shows more)"
        };
        app.message = Some(format!("{} {}: nothing to run{more}", item.kind, item.short));
        return None;
    }
    let agent = app.ctx().and_then(|c| c.agent);
    let refused = act::may_run(&item, None).and_then(|()| act::confirm(&item, true, false, agent));
    match refused {
        Ok(Policy::Run(confirmed)) => Some(Intent::Run {
            item: Box::new(item),
            confirmed,
        }),
        Ok(Policy::Ask) => {
            app.mode = Mode::Confirm(Box::new(item));
            None
        }
        Ok(Policy::NeedsYou(why)) | Err((why, _)) => {
            app.message = Some(format!("not run: {why} (c copies its steps)"));
            None
        }
    }
}

/// `c`: the steps as one shell line.
fn copy(app: &mut App) -> Option<Intent> {
    let ctx = app.ctx()?;
    let item = app.current()?;
    if item.next.is_empty() {
        app.message = Some(format!("{} {}: no steps to copy", item.kind, item.short));
        return None;
    }
    Some(Intent::Copy(shell_line(ctx, &item.id, &item.next)))
}

/// Steps as one line for a shell: each as `grove show` prints it, joined by `&&`, with a manual step as a comment
/// at the end (it is for a person to do, not to paste).
pub fn shell_line(ctx: &crate::context::Context, id: &str, steps: &[Step]) -> String {
    let mut runs = Vec::new();
    let mut manual = Vec::new();
    for step in steps {
        match step {
            Step::Run { .. } => runs.push(crate::inbox::shown_step_of(ctx, id, step)),
            Step::Manual { manual: text } => manual.push(text.clone()),
        }
    }
    let mut line = runs.join(" && ");
    if !manual.is_empty() {
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str("# ");
        line.push_str(&manual.join("; "));
    }
    line
}
