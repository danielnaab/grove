//! The dashboard's state: the latest snapshot, the selection, and the mode (a list, a confirm dialog, a prompt).
//! It decides nothing about items: what may run, and whether it needs a `y`, come from `act`.

use std::time::SystemTime;

use crate::context::Context;
use crate::inbox::{Inbox, Item};
use crate::log::{Action, Confirmed};

/// What the dashboard draws from: one derivation of the inbox and the action log, and the context it was made
/// with (its `now` is when).
pub struct Snapshot {
    pub ctx: Context,
    pub inbox: Inbox,
    /// The action log, newest first (`grove log`).
    pub actions: Vec<Action>,
}

/// What the person asked for, for the event loop to do: each is one library call (`act`, `hide`, a refresh).
#[derive(Debug, Clone)]
pub enum Intent {
    Quit,
    /// Re-read everything now, the forges too.
    Refresh,
    /// Run the item's steps, as shown, confirmed so.
    Run {
        item: Box<Item>,
        confirmed: Confirmed,
    },
    /// Hide the item, at the rev shown, for this long.
    Snooze {
        id: String,
        rev: String,
        duration: std::time::Duration,
    },
    Dismiss {
        id: String,
        rev: String,
    },
    Unhide {
        id: String,
    },
    /// Put this shell line on the terminal's clipboard (OSC 52).
    Copy(String),
}

/// What the keys go to.
#[derive(Debug, Clone)]
pub enum Mode {
    List,
    /// A confirm class's dialog for this item, as shown: only `y` runs it.
    Confirm(Box<Item>),
    /// Typing a filter (`/`).
    Filter,
    /// Typing a snooze duration (`S`).
    Duration(String),
    Help,
}

#[allow(clippy::struct_excessive_bools)] // independent toggles the title and keys show
pub struct App {
    pub host: String,
    pub snapshot: Option<Snapshot>,
    /// Why the last refresh failed (grove.toml unreadable, say); the snapshot before it stays on screen.
    pub error: Option<String>,
    /// The selected item's id, kept across refreshes.
    pub selected: Option<String>,
    /// The selection's row among the visible items, for when its item leaves.
    pub cursor: usize,
    pub mode: Mode,
    /// Show hidden items too (`a`).
    pub show_hidden: bool,
    /// Only items whose text contains this (`/`).
    pub filter: String,
    /// Only the release group (`R`).
    pub release_only: bool,
    /// The history as a pane, not a line (`h`).
    pub history_open: bool,
    /// One line for the person, until the next key: what happened, or why not.
    pub message: Option<String>,
    pub refreshing: bool,
    pub forge_refreshing: bool,
}

impl App {
    pub fn new(host: &str) -> App {
        App {
            host: host.to_string(),
            snapshot: None,
            error: None,
            selected: None,
            cursor: 0,
            mode: Mode::List,
            show_hidden: false,
            filter: String::new(),
            release_only: false,
            history_open: false,
            message: None,
            refreshing: true,
            forge_refreshing: false,
        }
    }

    /// Take a new snapshot (or a refresh's error), keeping the selection on the same item when it is still listed.
    pub fn apply(&mut self, result: Result<Snapshot, String>) {
        self.refreshing = false;
        match result {
            Ok(snapshot) => {
                self.snapshot = Some(snapshot);
                self.error = None;
            }
            Err(why) => self.error = Some(why),
        }
        self.reselect();
    }

    /// The items listed, in the inbox's order: hidden ones only with `a`, and narrowed by `/` and `R`.
    pub fn visible(&self) -> Vec<&Item> {
        let Some(snapshot) = &self.snapshot else {
            return Vec::new();
        };
        let filter = self.filter.to_lowercase();
        snapshot
            .inbox
            .items
            .iter()
            .filter(|i| self.show_hidden || i.hidden.is_none())
            .filter(|i| !self.release_only || i.group == "release")
            .filter(|i| filter.is_empty() || text_of(i).contains(&filter))
            .collect()
    }

    /// The selected item, when anything is listed.
    pub fn current(&self) -> Option<&Item> {
        let visible = self.visible();
        let index = self.index_in(&visible)?;
        visible.get(index).copied()
    }

    fn index_in(&self, visible: &[&Item]) -> Option<usize> {
        if visible.is_empty() {
            return None;
        }
        let by_id = self
            .selected
            .as_ref()
            .and_then(|id| visible.iter().position(|i| &i.id == id));
        Some(by_id.unwrap_or(self.cursor.min(visible.len() - 1)))
    }

    /// Point the selection at a listed item: the same one when it is still listed, else the same row.
    pub fn reselect(&mut self) {
        let visible = self.visible();
        let index = self.index_in(&visible);
        let id = index.map(|n| visible[n].id.clone());
        if let Some(n) = index {
            self.cursor = n;
        }
        self.selected = id;
    }

    /// Move the selection by `delta` rows, within the list.
    pub fn step(&mut self, delta: isize) {
        let visible = self.visible();
        let Some(index) = self.index_in(&visible) else {
            return;
        };
        let last = visible.len() - 1;
        let to = index.saturating_add_signed(delta).min(last);
        let id = visible[to].id.clone();
        self.cursor = to;
        self.selected = Some(id);
    }

    /// Move to the first (`false`) or last (`true`) row.
    pub fn jump(&mut self, last: bool) {
        let visible = self.visible();
        if visible.is_empty() {
            return;
        }
        let to = if last { visible.len() - 1 } else { 0 };
        let id = visible[to].id.clone();
        self.cursor = to;
        self.selected = Some(id);
    }

    /// The context items are shown with: the snapshot's (for `~` and ages).
    pub fn ctx(&self) -> Option<&Context> {
        self.snapshot.as_ref().map(|s| &s.ctx)
    }

    /// How the title says the snapshot's age: `read 3s ago`, `reading…`.
    pub fn read_age(&self, now: SystemTime) -> String {
        match (&self.snapshot, self.refreshing) {
            (None, _) => "reading…".into(),
            (Some(_), true) => "refreshing…".into(),
            (Some(s), false) => format!("read {}", crate::output::age(now, s.ctx.now)),
        }
    }
}

/// What `/` matches: the handle, kind, title, id, class and where, lowercased.
fn text_of(item: &Item) -> String {
    format!(
        "{} {} {} {} {} {}",
        item.short,
        item.kind,
        item.title,
        item.id,
        item.class.name(),
        item.where_
    )
    .to_lowercase()
}
