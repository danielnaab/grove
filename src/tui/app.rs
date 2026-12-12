//! The dashboard's state: the latest snapshot, the selection, and the mode (a list, a confirm dialog, a prompt).
//! It decides nothing about items: what may run, and whether it needs a `y`, come from `act`.

use std::time::SystemTime;

use crate::context::Context;
use std::collections::BTreeSet;

use crate::inbox::{self, AGENTS, ELSEWHERE, HOUSEKEEPING, Inbox, Item, Line, NEEDS_YOU};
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
    /// Land or merge these pull requests, one after another, under the one `y` given.
    RunMany {
        items: Vec<Item>,
    },
}

/// What the keys go to.
#[derive(Debug, Clone)]
pub enum Mode {
    List,
    /// A confirm class's dialog for this item, as shown: only `y` runs it.
    Confirm(Box<Item>),
    /// The marked pull requests' Lands and Merges, as shown: one `y` runs them all, one push or merge each.
    ConfirmMany(Vec<Item>),
    /// The item's menu (`.`): entry 0 is its `next`, then its alternatives; `cursor` is the entry selected.
    Menu {
        item: Box<Item>,
        cursor: usize,
    },
    /// Typing a filter (`/`).
    Filter,
    /// Typing a snooze duration (`S`).
    Duration(String),
    Help,
}

/// How the main area is shared between the list and the detail pane (`z` cycles them, §16). Below
/// `view::NARROW` columns the detail pane is under the list, in the same proportions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Split {
    /// 60/40, the list wider.
    #[default]
    Balanced,
    /// 75/25: more of each title.
    Wide,
    /// The detail pane alone; the list is hidden (the keys still move its selection).
    Detail,
}

impl Split {
    /// The next one `z` gives: balanced, list-wide, detail only, balanced again.
    #[must_use]
    pub fn next(self) -> Split {
        match self {
            Split::Balanced => Split::Wide,
            Split::Wide => Split::Detail,
            Split::Detail => Split::Balanced,
        }
    }

    /// How the title says it: `list 60/40`, `list 75/25`, `detail only`.
    pub fn name(self) -> &'static str {
        match self {
            Split::Balanced => "list 60/40",
            Split::Wide => "list 75/25",
            Split::Detail => "detail only",
        }
    }

    /// The list's share of the main area, in percent.
    pub fn list_percent(self) -> u16 {
        match self {
            Split::Balanced => 60,
            Split::Wide => 75,
            Split::Detail => 0,
        }
    }
}

#[allow(clippy::struct_excessive_bools)] // independent toggles the title and keys show
pub struct App {
    pub host: String,
    pub snapshot: Option<Snapshot>,
    /// Why the last refresh failed (grove.toml unreadable, say); the snapshot before it stays on screen.
    pub error: Option<String>,
    /// The selected row's key (an item's id, or a folded tier's line's), kept across refreshes.
    pub selected: Option<String>,
    /// The selection's row among the rows, for when its item leaves.
    pub cursor: usize,
    /// The folded tiers' lines opened (Enter, space or →), by key.
    pub expanded: BTreeSet<String>,
    pub mode: Mode,
    /// Show hidden items too (`a`).
    pub show_hidden: bool,
    /// Only items whose text contains this (`/`).
    pub filter: String,
    /// Only the release group (`R`).
    pub release_only: bool,
    /// The history as a pane, not a line (`h`).
    pub history_open: bool,
    /// The detail pane shows the details too: ids, revs, digests and facts (`i`).
    pub details: bool,
    /// Pull requests marked to land or merge together (`m`), by id.
    pub marked: BTreeSet<String>,
    /// One line for the person, until the next key: what happened, or why not.
    pub message: Option<String>,
    pub refreshing: bool,
    pub forge_refreshing: bool,
    /// Draw colors (`[theme]`); off with `NO_COLOR`, when only bold, dim and reverse are drawn.
    pub color: bool,
    /// How far the detail pane is scrolled (the wheel), for the row `detail_for`; another row starts at the top.
    pub detail_scroll: u16,
    pub detail_for: Option<String>,
    /// The last click on a row, and when: a second one on the same row soon after is a double click.
    pub last_click: Option<(std::time::Instant, String)>,
    /// How the list and the detail pane share the screen (`z`).
    pub split: Split,
    /// How many lines the open confirm dialog could not show at the last draw. While any are hidden, `y` runs
    /// nothing: a person confirms only what was on screen.
    pub hidden_lines: std::cell::Cell<usize>,
}

impl App {
    pub fn new(host: &str) -> App {
        App {
            host: host.to_string(),
            snapshot: None,
            error: None,
            selected: None,
            cursor: 0,
            expanded: BTreeSet::new(),
            mode: Mode::List,
            show_hidden: false,
            filter: String::new(),
            release_only: false,
            history_open: false,
            details: false,
            marked: BTreeSet::new(),
            message: None,
            refreshing: true,
            forge_refreshing: false,
            color: true,
            detail_scroll: 0,
            detail_for: None,
            last_click: None,
            split: Split::default(),
            hidden_lines: std::cell::Cell::new(0),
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

    /// The items the view lets through, in the inbox's order (both tiers, folded items too): hidden ones only with
    /// `a`, and narrowed by `/` and `R`. What `grove inbox --json` lists (`--all` with `a`).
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

    /// The list's rows: what needs you, item by item; then the folded tiers (for agents, elsewhere, housekeeping),
    /// one line per repository or host, with its items under it when it is open (always while a filter is typed).
    pub fn rows(&self) -> Vec<Row<'_>> {
        let visible = self.visible();
        let mut rows: Vec<Row> = visible
            .iter()
            .filter(|i| i.tier == NEEDS_YOU)
            .map(|&item| Row::Item { item, under: None })
            .collect();
        for tier in [AGENTS, ELSEWHERE, HOUSEKEEPING] {
            for (line, items) in inbox::lines(tier, visible.iter().copied()) {
                let key = group_key(tier, &line);
                let open = !self.filter.is_empty() || self.expanded.contains(&key);
                let under = open.then(|| key.clone());
                rows.push(Row::Group {
                    key,
                    tier,
                    line,
                    items: items.clone(),
                    open,
                });
                if let Some(under) = under {
                    rows.extend(items.into_iter().map(|item| Row::Item {
                        item,
                        under: Some(under.clone()),
                    }));
                }
            }
        }
        rows
    }

    /// The selected item, when an item's row is selected.
    pub fn current(&self) -> Option<&Item> {
        match self.current_row()? {
            Row::Item { item, .. } => Some(item),
            Row::Group { .. } => None,
        }
    }

    /// The selected row.
    pub fn current_row(&self) -> Option<Row<'_>> {
        let rows = self.rows();
        let index = self.index_in(&rows)?;
        rows.into_iter().nth(index)
    }

    fn index_in(&self, rows: &[Row]) -> Option<usize> {
        if rows.is_empty() {
            return None;
        }
        let by_key = self
            .selected
            .as_ref()
            .and_then(|key| rows.iter().position(|r| r.key() == *key));
        Some(by_key.unwrap_or(self.cursor.min(rows.len() - 1)))
    }

    /// Point the selection at a row: the same one when it is still listed, else the same row number.
    pub fn reselect(&mut self) {
        let rows = self.rows();
        let index = self.index_in(&rows);
        let key = index.map(|n| rows[n].key());
        if let Some(n) = index {
            self.cursor = n;
        }
        self.selected = key;
    }

    /// Select the row with this key, when it is listed.
    pub fn select(&mut self, key: &str) {
        let rows = self.rows();
        if let Some(n) = rows.iter().position(|r| r.key() == key) {
            self.cursor = n;
            self.selected = Some(key.to_string());
        }
    }

    /// How far the detail pane is scrolled for the selected row: 0 unless the wheel scrolled this row's detail.
    pub fn detail_offset(&self) -> u16 {
        let current = self.current_row().map(|r| r.key());
        if current.is_some() && current == self.detail_for {
            self.detail_scroll
        } else {
            0
        }
    }

    /// Move the selection by `delta` rows, within the list.
    pub fn step(&mut self, delta: isize) {
        let rows = self.rows();
        let Some(index) = self.index_in(&rows) else {
            return;
        };
        let last = rows.len() - 1;
        let to = index.saturating_add_signed(delta).min(last);
        let key = rows[to].key();
        self.cursor = to;
        self.selected = Some(key);
    }

    /// Move to the first (`false`) or last (`true`) row.
    pub fn jump(&mut self, last: bool) {
        let rows = self.rows();
        if rows.is_empty() {
            return;
        }
        let to = if last { rows.len() - 1 } else { 0 };
        let key = rows[to].key();
        self.cursor = to;
        self.selected = Some(key);
    }

    /// Open (`true`) or close a folded tier's line: the selected one, or the one the selected item is under (which
    /// is then selected). Whether anything changed.
    pub fn open(&mut self, open: bool) -> bool {
        let Some(row) = self.current_row() else {
            return false;
        };
        let key = match row {
            Row::Group { key, .. } => key,
            Row::Item { under: Some(key), .. } if !open => key,
            Row::Item { .. } => return false,
        };
        let changed = if open {
            self.expanded.insert(key.clone())
        } else {
            self.expanded.remove(&key)
        };
        self.selected = Some(key);
        self.reselect();
        changed
    }

    /// The marked items still listed, in the list's order.
    pub fn marked_items(&self) -> Vec<&Item> {
        let Some(snapshot) = &self.snapshot else {
            return Vec::new();
        };
        snapshot
            .inbox
            .items
            .iter()
            .filter(|i| self.marked.contains(&i.id))
            .collect()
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

/// A row of the list.
#[derive(Debug, Clone)]
pub enum Row<'a> {
    /// An item; `under` is the folded tier's line it is listed under, when it is.
    Item { item: &'a Item, under: Option<String> },
    /// One line of a folded tier (a repository's, or a host's for `elsewhere`), and its items.
    Group {
        key: String,
        /// `agents`, `elsewhere` or `housekeeping`.
        tier: &'static str,
        line: Line,
        items: Vec<&'a Item>,
        open: bool,
    },
}

impl Row<'_> {
    /// What keeps the selection on this row across refreshes.
    pub fn key(&self) -> String {
        match self {
            Row::Item { item, .. } => item.id.clone(),
            Row::Group { key, .. } => key.clone(),
        }
    }
}

/// A folded tier's line's key: the tier, `:`, and the repository's identity (or name) or the host.
fn group_key(tier: &str, line: &Line) -> String {
    format!("{tier}:{}", line.key())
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
