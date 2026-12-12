//! The dashboard's screen (`docs/concepts/inbox.md` §8), drawn from the app's state alone: no reads, no clock (the
//! caller passes `now`), so a test can draw it into ratatui's `TestBackend` and compare the text.
//!
//! ```text
//! grove · HOST · N need you · A for agents · E elsewhere · M housekeeping (H hidden) · read 3s ago · forge 4m ago
//! ┌ inbox ─────────────────────────────────────┐┌ VERB SHORT ───────────────┐
//! │ GROUP                                      ││ what `grove show` prints  │
//! │ ▸ Word  ● repo  #ref  ✓ title …     class  ││                           │
//! │ for agents                                 ││                           │
//! │ + repo  1 red CI · 1 pull request          ││                           │
//! │ elsewhere                                  ││                           │
//! │ + host  1 switch · 3 doctor                ││                           │
//! │ housekeeping                               ││                           │
//! │ + repo  2 behind · 1 dirty                 ││                           │
//! └────────────────────────────────────────────┘└───────────────────────────┘
//! history: the newest actions from the log, on one line (`h`: a pane, as `grove log`)
//! the selected row's full title, uncut
//! keys, or what just happened
//! ```
//!
//! The list's rows are columns (§16): the verb's short form, whose a pull request is, the repository, the
//! reference, the CI mark, the title (cut with `…`) and the class tag. `z` shares the main area 60/40, 75/25 or
//! gives it all to the detail pane; below `NARROW` columns the detail pane goes under the list, and a narrow list
//! drops the class tag, then the whose column, then the reference, to keep `MIN_TITLE` characters of the title.
//!
//! Colors by role (§15): the theme's paints (`[theme]`, by default the terminal's 16 ANSI colors). With color off
//! (`NO_COLOR`) the plain look draws only bold, reverse and dim, and the text is the same, so it reads in any
//! terminal.

use std::fmt::Write;
use std::time::SystemTime;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

use super::app::{App, Mode, Row, Split};
use crate::context::Context;
use crate::inbox::row::{self as cells, Cells, Who};
use crate::inbox::{self, AGENTS, ELSEWHERE, HOUSEKEEPING, Item, Line as TierLine, NEEDS_YOU, State};
use crate::log::Action;
use crate::step::Class;
use crate::theme::{self, Paint, Theme};

const KEYS: &str = "⏎ run  . more  i details  m mark  → ← open  c copy  s snooze  S snooze for  d dismiss  u unhide  a hidden  / filter  R release  h history  z layout  r refresh  ? help  q quit";

const HELP: &[&str] = &[
    "j k ↑ ↓ g G   move",
    "⏎             run: read and local at once; push, sign, merge and host",
    "              open a dialog that repeats host, class, steps and signs,",
    "              where only y runs (as grove do at a terminal)",
    ".             more: the item's other actions, from its tool's commands",
    "              (grove do ITEM --alt KEY); ⏎ or 1-9 chooses",
    "i             details: ids, revs, digests and facts (grove show)",
    "m             mark a pull request to land or merge; ⏎ runs the marked ones",
    "              after one y, one push or merge each (grove do A B)",
    "→ ← space     open / close a folded line: for agents, elsewhere or",
    "              housekeeping (⏎ too)",
    "c             copy the steps as a shell line (OSC 52); the only action",
    "              on another host's or a manual item",
    "s / S         snooze 1d / for a duration you type (Nh, Nd, Nw)",
    "d / u         dismiss / unhide (grove dismiss, grove unhide)",
    "a             show hidden items too (grove inbox --all)",
    "/             filter by text; ⏎ keeps it, Esc clears it",
    "R             only the release group",
    "h             the history as a pane (grove log)",
    "z             layout: list 60/40, list 75/25, the detail pane alone",
    "              (below 120 columns the detail pane is under the list)",
    "r             refresh now, the forges too (else every 10s, forges every 5m)",
    "q, Ctrl-C     quit",
    "",
    "",
    "rows          Word  whose  repo  ref  CI  title  class; whose is ● yours,",
    "              ◆ an agent's, ! asks your review; CI is ✓ ✗ • (pending) or ·.",
    "              The line above the keys (▸) is the selected row, uncut.",
    "",
    "mouse         click selects (a line opens or closes); double click is ⏎;",
    "              the wheel scrolls the pane under it; a key bar key is that",
    "              key. A click never answers a dialog. Option- or Shift-drag",
    "              selects text.",
    "",
    "Every action is a grove command: grove do, snooze, dismiss, unhide.",
];

/// The styles the screen draws with, by role: the theme's paints, or with color off the plain look (bold, dim,
/// reverse, whatever `[theme]` says).
pub struct Look {
    pub failure: Style,
    pub warning: Style,
    pub ok: Style,
    pub dim: Style,
    pub accent: Style,
    pub selection: Style,
    /// A key in the key bar.
    pub key: Style,
    theme: Option<Theme>,
}

impl Look {
    pub fn of(app: &App) -> Look {
        if !app.color {
            return Look {
                failure: Style::default(),
                warning: Style::default(),
                ok: Style::default(),
                dim: dim(),
                accent: bold(),
                selection: Style::default().add_modifier(Modifier::REVERSED),
                key: dim(),
                theme: None,
            };
        }
        let theme = app
            .snapshot
            .as_ref()
            .map(|s| s.inbox.theme.clone())
            .unwrap_or_default();
        let role = |name: &str| style(theme.paint(name));
        Look {
            failure: role("failure"),
            warning: role("warning"),
            ok: role("ok"),
            dim: role("dim"),
            accent: role("accent"),
            selection: role("selection"),
            key: role("accent"),
            theme: Some(theme),
        }
    }

    /// A class's tag: its `class.NAME` paint; `none` is dim.
    pub fn class(&self, class: Class) -> Style {
        match (&self.theme, class) {
            (_, Class::None) => self.dim,
            (Some(theme), class) => style(theme.class(class)),
            (None, _) => Style::default(),
        }
    }
}

/// A paint as a ratatui style.
fn style(paint: Paint) -> Style {
    let mut style = Style::default();
    if let Some(fg) = paint.fg {
        style = style.fg(color(fg));
    }
    if let Some(bg) = paint.bg {
        style = style.bg(color(bg));
    }
    for (on, modifier) in [
        (paint.bold, Modifier::BOLD),
        (paint.dim, Modifier::DIM),
        (paint.italic, Modifier::ITALIC),
        (paint.underline, Modifier::UNDERLINED),
        (paint.reverse, Modifier::REVERSED),
    ] {
        if on {
            style = style.add_modifier(modifier);
        }
    }
    style
}

/// The terminal's 16 colors are indexed ones, which the terminal's theme defines; `#rrggbb` is sent as truecolor.
fn color(color: theme::Color) -> Color {
    const ANSI: [Color; 16] = [
        Color::Black,
        Color::Red,
        Color::Green,
        Color::Yellow,
        Color::Blue,
        Color::Magenta,
        Color::Cyan,
        Color::Gray,
        Color::DarkGray,
        Color::LightRed,
        Color::LightGreen,
        Color::LightYellow,
        Color::LightBlue,
        Color::LightMagenta,
        Color::LightCyan,
        Color::White,
    ];
    match color {
        theme::Color::Default => Color::Reset,
        theme::Color::Ansi(n) => ANSI[usize::from(n) % 16],
        theme::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

/// Where each part of the screen is, for drawing and for the mouse.
pub struct Areas {
    pub title: Rect,
    /// Empty when the detail pane has the main area alone (`z`).
    pub list: Rect,
    pub detail: Rect,
    pub history: Rect,
    /// The selected row's full title.
    pub status: Rect,
    pub footer: Rect,
}

/// Below this many columns the detail pane goes under the list, not beside it.
pub const NARROW: u16 = 120;

/// The fewest characters of a title a row keeps before it drops columns (§16).
pub const MIN_TITLE: usize = 20;

impl Areas {
    pub fn of(app: &App, screen: Rect) -> Areas {
        let history_rows = if app.history_open { 10 } else { 1 };
        let [title, main, history, status, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(3),
            Constraint::Length(history_rows),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(screen);
        let (list, detail) = if app.split == Split::Detail {
            (
                Rect {
                    width: 0,
                    height: 0,
                    ..main
                },
                main,
            )
        } else {
            let share = [
                Constraint::Percentage(app.split.list_percent()),
                Constraint::Fill(1),
            ];
            let [list, detail] = if screen.width < NARROW {
                Layout::vertical(share).areas(main)
            } else {
                Layout::horizontal(share).areas(main)
            };
            (list, detail)
        };
        Areas {
            title,
            list,
            detail,
            history,
            status,
            footer,
        }
    }
}

/// Draw the whole screen.
pub fn draw(frame: &mut Frame, app: &App, now: SystemTime) {
    let look = Look::of(app);
    let areas = Areas::of(app, frame.area());
    frame.render_widget(Paragraph::new(title_line(app, &look, now)), areas.title);
    if !areas.list.is_empty() {
        draw_list(frame, app, &look, areas.list);
    }
    draw_detail(frame, app, &look, areas.detail);
    draw_history(frame, app, &look, areas.history);
    frame.render_widget(
        Paragraph::new(status_line(app, &look, areas.status.width)),
        areas.status,
    );
    frame.render_widget(Paragraph::new(footer_line(app, &look)), areas.footer);
    match &app.mode {
        Mode::Confirm(item) => draw_confirm(frame, app, &look, item),
        Mode::Menu { item, cursor } => draw_menu(frame, app, &look, item, *cursor),
        Mode::ConfirmMany(items) => draw_confirm_many(frame, app, &look, items),
        Mode::Help => draw_help(frame),
        _ => {}
    }
}

/// `grove · HOST · 9 need you · 3 for agents · 4 elsewhere · 40 housekeeping (3 hidden) · read 3s ago · forge 4m
/// ago` (a folded tier with nothing is left out), and what narrows the
/// list: the name in the accent, the ages dim, the rest bold.
fn title_line(app: &App, look: &Look, now: SystemTime) -> Line<'static> {
    let mut spans = vec![
        Span::styled("grove", look.accent),
        Span::styled(format!(" · {}", app.host), bold()),
    ];
    for (part, dimmed) in title_parts(app, now) {
        let style = if dimmed { look.dim } else { bold() };
        spans.push(Span::styled(" · ", bold()));
        spans.push(Span::styled(part, style));
    }
    Line::from(spans)
}

/// The title's parts after the host, each with whether it is an age (dim).
fn title_parts(app: &App, now: SystemTime) -> Vec<(String, bool)> {
    let mut parts: Vec<(String, bool)> = Vec::new();
    if let Some(snapshot) = &app.snapshot {
        let inbox = &snapshot.inbox;
        let shown = |tier: &str| {
            inbox
                .items
                .iter()
                .filter(|i| i.tier == tier && i.hidden.is_none() && i.folded_into.is_none())
                .count()
        };
        let needs = shown(NEEDS_YOU);
        let mut counts = vec![format!(
            "{needs} {} you",
            if needs == 1 { "needs" } else { "need" }
        )];
        for (tier, words) in [
            (AGENTS, "for agents"),
            (ELSEWHERE, "elsewhere"),
            (HOUSEKEEPING, "housekeeping"),
        ] {
            let n = shown(tier);
            if n > 0 {
                counts.push(format!("{n} {words}"));
            }
        }
        // Hidden items are counted after housekeeping, or after the need-you count when there is none.
        let hidden = inbox.hidden.total();
        if hidden > 0 {
            let at = if shown(HOUSEKEEPING) > 0 {
                counts.len() - 1
            } else {
                0
            };
            let _ = write!(counts[at], " ({hidden} hidden)");
        }
        parts.extend(counts.into_iter().map(|c| (c, false)));
    }
    parts.push((app.read_age(now), true));
    if let Some(forge) = forge_age(app, now) {
        parts.push((forge, true));
    }
    if app.split != Split::Balanced {
        parts.push((format!("{} (z)", app.split.name()), false));
    }
    if app.show_hidden {
        parts.push(("showing hidden".into(), false));
    }
    if app.release_only {
        parts.push(("release only".into(), false));
    }
    if !app.marked.is_empty() {
        let what = if app.marked_items().iter().any(|i| i.is_merge()) {
            "to land or merge"
        } else {
            "to land"
        };
        parts.push((format!("{} marked {what} (⏎)", app.marked.len()), false));
    }
    if !app.filter.is_empty() {
        parts.push((format!("filter: {}", app.filter), false));
    }
    parts
}

/// `forge 4m ago`, `forge refreshing…`, `forge ?`; nothing without `[forges]`.
fn forge_age(app: &App, now: SystemTime) -> Option<String> {
    let snapshot = app.snapshot.as_ref()?;
    let inbox = &snapshot.inbox;
    if matches!(&inbox.sources.forge, State::Absent(why) if why.starts_with("no [forges]")) {
        return None;
    }
    if app.forge_refreshing {
        return Some("forge refreshing…".into());
    }
    Some(match inbox.forge_at {
        Some(at) => format!("forge {}", crate::output::age(now, at)),
        None => "forge ?".into(),
    })
}

fn draw_list(frame: &mut Frame, app: &App, look: &Look, area: Rect) {
    let block = Block::bordered().title(" inbox ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let list = List::of(app, look, inner);
    frame.render_widget(Paragraph::new(list.lines).scroll((list.offset, 0)), inner);
}

/// The list as drawn in its pane: its lines, the row each line shows (`None` for a heading or a note), and how far
/// it is scrolled to keep the selection in view.
pub struct List {
    pub lines: Vec<Line<'static>>,
    pub keys: Vec<Option<String>>,
    pub offset: u16,
}

impl List {
    pub fn of(app: &App, look: &Look, inner: Rect) -> List {
        let (lines, keys, selected) = list_lines(app, look, usize::from(inner.width));
        let height = usize::from(inner.height.max(1));
        let offset = selected.map_or(0, |row| row.saturating_sub(height - 1));
        List {
            lines,
            keys,
            offset: u16::try_from(offset).unwrap_or(u16::MAX),
        }
    }

    /// The row shown on screen row `y` of the pane's inside.
    pub fn row_at(&self, y: u16) -> Option<&str> {
        let n = usize::from(self.offset) + usize::from(y);
        self.keys.get(n)?.as_deref()
    }
}

/// The inbox's rows (group headings, items, the folded tiers' headings and lines, the sources that could not be
/// read), the row key
/// of each line, and the selected line.
fn list_lines(
    app: &App,
    look: &Look,
    width: usize,
) -> (Vec<Line<'static>>, Vec<Option<String>>, Option<usize>) {
    let mut lines = Vec::new();
    let mut keys = Vec::new();
    let Some(snapshot) = &app.snapshot else {
        let text = app.error.clone().unwrap_or_else(|| "reading the estate…".into());
        return (vec![Line::from(text)], vec![None], None);
    };
    let ctx = &snapshot.ctx;
    let rows = app.rows();
    let listed: Vec<(&Item, Cells, bool)> = rows
        .iter()
        .filter_map(|r| match r {
            Row::Item { item, under } => Some((*item, cells::cells(ctx, item), under.is_some())),
            Row::Group { .. } => None,
        })
        .collect();
    let columns = Columns::of(&listed, width);
    let mut listed = listed.into_iter();
    let current = app.current_row().map(|r| r.key());
    let mut selected = None;
    let mut group = None;
    for row in &rows {
        let heading = match row {
            Row::Item { item, under: None } => item.group,
            Row::Item { item, .. } => inbox::tier::heading(item.tier).unwrap_or(HOUSEKEEPING),
            Row::Group { tier, .. } => inbox::tier::heading(tier).unwrap_or(HOUSEKEEPING),
        };
        if group != Some(heading) {
            lines.push(Line::styled(heading.to_string(), look.accent));
            keys.push(None);
            group = Some(heading);
        }
        let key = row.key();
        let chosen = current.as_deref() == Some(key.as_str());
        if chosen {
            selected = Some(lines.len());
        }
        let line = match row {
            Row::Item { item, under } => {
                let shape = Shape {
                    chosen,
                    marked: app.marked.contains(&item.id),
                    under: under.is_some(),
                    width,
                };
                let cells = listed
                    .next()
                    .map_or_else(|| cells::cells(ctx, item), |(_, c, _)| c);
                let line = item_row(ctx, look, item, &cells, &columns, &shape);
                if chosen {
                    selected_line(line, look)
                } else if item.hidden.is_some() {
                    line.style(look.dim)
                } else {
                    line
                }
            }
            Row::Group { line, open, .. } => {
                let text = group_row(ctx, line, *open, chosen, width);
                Line::styled(text, if chosen { look.selection } else { look.dim })
            }
        };
        lines.push(line);
        keys.push(Some(key));
    }
    if rows.is_empty() {
        let inbox = &snapshot.inbox;
        let narrowed = app.release_only || !app.filter.is_empty();
        lines.push(Line::from(if narrowed {
            "nothing matches".to_string()
        } else if inbox.hidden.total() > 0 && !app.show_hidden {
            format!(
                "nothing needs you ({} hidden: a shows them)",
                inbox.hidden.total()
            )
        } else {
            "nothing needs you".to_string()
        }));
    }
    let notes = snapshot.inbox.source_notes();
    if !notes.is_empty() || app.error.is_some() {
        lines.push(Line::from(""));
    }
    if let Some(error) = &app.error {
        lines.push(Line::styled(format!("? refresh: {error}"), look.failure));
    }
    for note in notes {
        lines.push(Line::styled(note, look.warning));
    }
    keys.resize(lines.len(), None);
    (lines, keys, selected)
}

/// How an item's row is placed.
struct Shape {
    chosen: bool,
    marked: bool,
    under: bool,
    width: usize,
}

/// The widest a repository's name is shown, and a reference; longer ones are cut with `…`.
const REPO: usize = 16;
const REFERENCE: usize = 10;

/// The list's columns, as wide as their widest cell (up to `REPO` and `REFERENCE`), and which are shown: a column
/// no row fills is left out, and a narrow pane drops the class tag, then the whose column, then the reference (then
/// cuts the repository to 8) to keep `MIN_TITLE` characters for the title.
struct Columns {
    word: usize,
    who: bool,
    repo: usize,
    reference: usize,
    ci: bool,
    /// The class tag at the right edge (6 wide); 0 when dropped. A row's `elsewhere` and `hidden` take from its
    /// own title.
    right: usize,
}

impl Columns {
    fn of(rows: &[(&Item, Cells, bool)], width: usize) -> Columns {
        let widest = |f: &dyn Fn(&Cells) -> usize| rows.iter().map(|(_, c, _)| f(c)).max().unwrap_or(0);
        let mut columns = Columns {
            word: widest(&|c| c.word.chars().count()),
            who: rows.iter().any(|(_, c, _)| c.who.is_some()),
            repo: widest(&|c| c.repo.chars().count()).min(REPO),
            reference: widest(&|c| c.reference.chars().count()).min(REFERENCE),
            ci: rows.iter().any(|(_, c, _)| c.ci.is_some()),
            right: 6,
        };
        let indent = if rows.iter().any(|(_, _, under)| *under) {
            4
        } else {
            0
        };
        while columns.fixed(indent) + MIN_TITLE > width {
            if columns.right > 0 {
                columns.right = 0;
            } else if columns.who {
                columns.who = false;
            } else if columns.reference > 0 {
                columns.reference = 0;
            } else if columns.repo > 8 {
                columns.repo = 8;
            } else {
                break;
            }
        }
        columns
    }

    /// The width of everything but the title, for a row indented `indent`.
    fn fixed(&self, indent: usize) -> usize {
        let some = |w: usize, gap: usize| if w > 0 { w + gap } else { 0 };
        2 + indent
            + self.word
            + if self.who { 3 } else { 2 }
            + some(self.repo, 2)
            + some(self.reference, 2)
            + if self.ci { 2 } else { 0 }
            + some(self.right, 2)
    }
}

/// The right edge of an item's row: `elsewhere` (unless its reference names the host), `hidden`, `confirming` (a
/// step ran on it after its facts were read), and the class as a short tag.
fn right_text(ctx: &Context, item: &Item, cells: &Cells) -> String {
    let mut right = String::new();
    if item.where_ != ctx.host && cells.reference != item.where_ {
        right.push_str("elsewhere  ");
    }
    if item.hidden.is_some() {
        right.push_str("hidden  ");
    }
    if item.acted.is_some() {
        right.push_str("confirming  ");
    }
    let _ = write!(right, "{:>6}", item.class.name());
    right
}

/// `text` in `width` characters: cut with `…` when longer, padded with spaces when shorter.
fn cell(text: &str, width: usize) -> String {
    let cut = cut(text, width);
    let pad = width.saturating_sub(cut.chars().count());
    format!("{cut}{}", " ".repeat(pad))
}

/// `text`, cut with `…` to at most `width` characters.
fn cut(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    if width == 0 {
        return String::new();
    }
    let mut cut: String = text.chars().take(width - 1).collect();
    cut.push('…');
    cut
}

/// `▸ Open    ◆ alpha  #4  ✓ an agent's change …  push`: the columns (§16), indented under a housekeeping line (a
/// row with no repository, reference or CI mark has its title start in the repository's column);
/// the title takes what is left and is cut with `…`; the class tag at the right edge in its class's color; the
/// whose mark in the accent, the reference dim, the CI mark in its role.
/// The selected row in the selection's style. A reversed selection (the default) would swap each colored span's
/// color into its background, leaving colored blocks inside the bar; so on a reversed selection the spans lose their
/// colors and the bar is one solid strip. A selection painted with a background (`[theme] selection = "on COLOR"`)
/// keeps the spans' colors, which read fine on it.
fn selected_line<'a>(line: Line<'a>, look: &Look) -> Line<'a> {
    let reversed = look.selection.add_modifier.contains(Modifier::REVERSED);
    let line = if reversed {
        Line {
            spans: line
                .spans
                .into_iter()
                .map(|mut span| {
                    span.style.fg = None;
                    span.style.bg = None;
                    span
                })
                .collect(),
            ..line
        }
    } else {
        line
    };
    line.style(look.selection)
}

fn item_row(
    ctx: &Context,
    look: &Look,
    item: &Item,
    cells: &Cells,
    columns: &Columns,
    shape: &Shape,
) -> Line<'static> {
    let pointer = match (shape.chosen, shape.marked) {
        (true, true) => "▸*",
        (true, false) => "▸ ",
        (false, true) => " *",
        (false, false) => "  ",
    };
    let indent = if shape.under { "    " } else { "" };
    let mut spans = vec![Span::raw(format!(
        "{pointer}{indent}{} ",
        cell(cells.word, columns.word)
    ))];
    if columns.who {
        spans.push(Span::styled(cells.who.map_or(" ", Who::glyph), look.accent));
    }
    spans.push(Span::raw(" "));
    // A row about no repository and no reference (a plan, say) has its title span both columns.
    let spans_both = cells.repo.is_empty() && cells.reference.is_empty() && cells.ci.is_none();
    if columns.repo > 0 && !spans_both {
        spans.push(Span::raw(format!("{}  ", cell(&cells.repo, columns.repo))));
    }
    if columns.reference > 0 && !spans_both {
        spans.push(Span::styled(cell(&cells.reference, columns.reference), look.dim));
        spans.push(Span::raw("  "));
    }
    if columns.ci && !spans_both {
        match cells.ci {
            Some(mark) => spans.push(Span::styled(mark.glyph(), ci_style(look, mark))),
            None => spans.push(Span::raw(" ")),
        }
        spans.push(Span::raw(" "));
    }
    let used: usize = spans.iter().map(|s| s.content.chars().count()).sum();
    let right = if columns.right > 0 {
        right_text(ctx, item, cells)
    } else {
        String::new()
    };
    let gap = if right.is_empty() { 0 } else { 2 };
    let room = shape.width.saturating_sub(used + gap + right.chars().count());
    let title = cut(&cells.title, room);
    let pad = shape
        .width
        .saturating_sub(used + title.chars().count() + right.chars().count());
    spans.extend(highlight(&title, &ci_marks(look)));
    spans.push(Span::raw(" ".repeat(pad)));
    if !right.is_empty() {
        let class = item.class.name();
        let flags = &right[..right.len() - class.len()];
        spans.push(Span::raw(flags.to_string()));
        spans.push(Span::styled(class.to_string(), look.class(item.class)));
    }
    Line::from(spans)
}

/// A CI mark's role.
fn ci_style(look: &Look, mark: inbox::CiMark) -> Style {
    match mark {
        inbox::CiMark::Success => look.ok,
        inbox::CiMark::Failure => look.failure,
        inbox::CiMark::Pending => look.warning,
        inbox::CiMark::Unknown => look.dim,
    }
}

/// The line above the key bar, the selected row in full: `▸ homelab #25 · docs(monarch): … (yours, CI success)`,
/// its repository and reference in the selection's style, then the title uncut by the list's columns (cut only by
/// the screen's edge); a folded tier's line's repository (or host), summary and identity.
fn status_line(app: &App, look: &Look, width: u16) -> Line<'static> {
    let width = usize::from(width);
    let (head, rest, highlighted) = match (app.current_row(), app.ctx()) {
        (Some(Row::Item { item, .. }), Some(ctx)) => {
            let cells = cells::cells(ctx, item);
            let named: Vec<&str> = [cells.repo.as_str(), cells.reference.as_str()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect();
            // A pull request's title keeps its words for whose it is and its CI; others say the cells' title.
            let title = if item.kind == "forge.pr" {
                let full = inbox::tilde_text(ctx, &item.title);
                full.split_once(": ").map_or(full.clone(), |(_, r)| r.to_string())
            } else {
                cells.title
            };
            if named.is_empty() {
                ("▸".to_string(), format!(" {title}"), true)
            } else {
                (format!("▸ {}", named.join(" ")), format!(" · {title}"), true)
            }
        }
        (Some(Row::Group { line, .. }), Some(ctx)) => {
            let mut rest = format!(" · {}", line.summary);
            if let Some(repo) = line.repo() {
                let _ = write!(rest, "  ({})", inbox::tilde_text(ctx, repo));
            }
            (format!("▸ {}", inbox::tilde_text(ctx, &line.name)), rest, false)
        }
        _ => return Line::default(),
    };
    let head = cut(&head, width);
    let rest = cut(&rest, width.saturating_sub(head.chars().count()));
    let mut spans = vec![Span::styled(head, look.selection.add_modifier(Modifier::BOLD))];
    if highlighted {
        spans.extend(highlight(&rest, &ci_marks(look)));
    } else {
        spans.push(Span::styled(rest, look.dim));
    }
    Line::from(spans)
}

/// The CI states a title can say, and their roles.
fn ci_marks(look: &Look) -> [(&'static str, Style); 3] {
    [
        ("CI failure", look.failure),
        ("CI success", look.ok),
        ("CI pending", look.warning),
    ]
}

/// `text` as spans, with each mark it contains in the mark's style.
fn highlight(text: &str, marks: &[(&str, Style)]) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut rest = text;
    while let Some((at, mark, style)) = marks
        .iter()
        .filter_map(|(m, s)| rest.find(m).map(|at| (at, *m, *s)))
        .min_by_key(|(at, _, _)| *at)
    {
        if at > 0 {
            spans.push(Span::raw(rest[..at].to_string()));
        }
        spans.push(Span::styled(mark.to_string(), style));
        rest = &rest[at + mark.len()..];
    }
    if !rest.is_empty() {
        spans.push(Span::raw(rest.to_string()));
    }
    spans
}

/// `▸ + assistant  14 old worktrees · 3 pins behind · 1 unpushed` (`-` when open), fitted to `width`.
fn group_row(ctx: &Context, line: &TierLine, open: bool, chosen: bool, width: usize) -> String {
    let marker = if chosen { "▸" } else { " " };
    let sign = if open { "-" } else { "+" };
    let left = format!(
        "{marker} {sign} {}  {}",
        inbox::tilde_text(ctx, &line.name),
        line.summary
    );
    fit(&left, "", width)
}

/// `left`, cut with `…` to leave room, then `right` flush with the right edge.
fn fit(left: &str, right: &str, width: usize) -> String {
    let right_len = right.chars().count();
    let room = width.saturating_sub(right_len + 1);
    let left_len = left.chars().count();
    let left: String = if left_len > room {
        let mut cut: String = left.chars().take(room.saturating_sub(1)).collect();
        cut.push('…');
        cut
    } else {
        left.to_string()
    };
    let pad = width.saturating_sub(left.chars().count() + right_len);
    format!("{left}{}{right}", " ".repeat(pad))
}

fn draw_detail(frame: &mut Frame, app: &App, look: &Look, area: Rect) {
    let (title, lines) = detail_lines(app, look, area);
    let scroll = app.detail_offset().min(detail_max_scroll(&lines, area));
    let block = Block::bordered().title(title);
    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0)),
        area,
    );
}

/// The detail pane's title and lines, for the selected row.
fn detail_lines(app: &App, look: &Look, area: Rect) -> (String, Vec<Line<'static>>) {
    let width = usize::from(area.width.saturating_sub(2));
    match (app.current_row(), app.ctx()) {
        (Some(Row::Item { item, .. }), Some(ctx)) => (
            format!(" {} {} ", item.verb, item.short),
            item_detail(ctx, look, item, app.details, width),
        ),
        (
            Some(Row::Group {
                tier,
                line,
                items,
                open,
                ..
            }),
            Some(ctx),
        ) => (
            format!(
                " {} {} ",
                inbox::tier::heading(tier).unwrap_or(HOUSEKEEPING),
                line.name
            ),
            plain(&group_detail(ctx, &line, &items, open)),
        ),
        _ => (" detail ".to_string(), Vec::new()),
    }
}

/// How far the detail pane can scroll: until its last line is at the bottom.
fn detail_max_scroll(lines: &[Line], area: Rect) -> u16 {
    let width = usize::from(area.width.saturating_sub(2).max(1));
    let rows: usize = lines.iter().map(|l| wrapped_rows(l, width)).sum();
    let height = usize::from(area.height.saturating_sub(2));
    u16::try_from(rows.saturating_sub(height)).unwrap_or(u16::MAX)
}

/// How many rows a line takes when wrapped between words at `width` (as the pane wraps it, closely enough to stop
/// scrolling at the end).
fn wrapped_rows(line: &Line, width: usize) -> usize {
    let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
    let mut rows = 1;
    let mut used = 0;
    for word in text.split_inclusive(' ') {
        let len = word.chars().count();
        if used + len.min(width) > width && used > 0 {
            rows += 1;
            used = 0;
        }
        used += len;
        while used > width {
            rows += 1;
            used -= width;
        }
    }
    rows
}

/// The mouse's wheel over the detail pane: scroll it by `delta` rows, within its text.
pub fn scroll_detail(app: &mut App, screen: Rect, delta: i32) {
    let area = Areas::of(app, screen).detail;
    let look = Look::of(app);
    let (_, lines) = detail_lines(app, &look, area);
    let max = detail_max_scroll(&lines, area);
    let from = i32::from(app.detail_offset().min(max));
    let to = (from + delta).clamp(0, i32::from(max));
    app.detail_scroll = u16::try_from(to).unwrap_or(0);
    app.detail_for = app.current_row().map(|r| r.key());
}

fn plain(text: &str) -> Vec<Line<'static>> {
    text.lines().map(|l| Line::from(l.to_string())).collect()
}

/// An item's detail (§13): the verb and title, the plain sentence, the command as one bold block (`cd DIR` on its
/// own line, a long argv broken between words with ` \`), its class, where it runs and when it ends, dimmed; the
/// alternatives (`.`); and with `i`, the details: ids, revs, digests and the facts.
fn item_detail(ctx: &Context, look: &Look, item: &Item, details: bool, width: usize) -> Vec<Line<'static>> {
    let lead = inbox::lead(ctx, item);
    let steps = lead.iter().filter(|l| matches!(l, inbox::Lead::Step(_))).count();
    let mut lines = Vec::new();
    let mut n = 0;
    let class = format!("{},", item.class.name());
    for line in lead {
        match line {
            inbox::Lead::Heading(text) => {
                lines.push(Line::from(highlight(&text, &ci_marks(look))).style(bold()));
            }
            inbox::Lead::Text(text) => lines.push(Line::from(text)),
            // `push, runs here (testhost)`: the class in its color.
            inbox::Lead::Note(text) if text.starts_with(&class) => {
                let rest = text[class.len() - 1..].to_string();
                lines.push(Line::from(vec![
                    Span::styled(item.class.name(), look.class(item.class)),
                    Span::styled(rest, look.dim),
                ]));
            }
            inbox::Lead::Note(text) => lines.push(Line::styled(text, look.dim)),
            inbox::Lead::Blank => lines.push(Line::from("")),
            inbox::Lead::Step(step) => {
                n += 1;
                for (i, text) in step.iter().enumerate() {
                    let number = if steps < 2 {
                        "  ".to_string()
                    } else if i == 0 {
                        format!("  {n}  ")
                    } else {
                        "     ".into()
                    };
                    let parts = wrap_command(text, width.saturating_sub(number.len()));
                    for (j, part) in parts.into_iter().enumerate() {
                        let lead = if j == 0 {
                            number.clone()
                        } else {
                            " ".repeat(number.len())
                        };
                        lines.push(Line::styled(format!("{lead}{part}"), bold()));
                    }
                }
            }
        }
    }
    if !item.alternatives.is_empty() {
        let verbs: Vec<&str> = item.alternatives.iter().map(|a| a.verb).collect();
        lines.push(Line::styled(format!("also (.): {}", verbs.join(" · ")), look.dim));
    }
    lines.push(Line::from(""));
    if details {
        lines.push(Line::styled("details (i hides them)", bold()));
        lines.extend(plain(&inbox::details(ctx, item)));
    } else {
        lines.push(Line::styled("i: details (ids, revs, facts)", look.dim));
    }
    lines
}

/// A command line broken between words to fit `width`: each line but the last ends with ` \`, and the lines after
/// the first are indented two spaces. A space inside single quotes is not a break, so the lines still paste as one
/// command. A word longer than the width is left whole (the pane wraps it).
fn wrap_command(text: &str, width: usize) -> Vec<String> {
    if text.chars().count() <= width || width < 8 {
        return vec![text.to_string()];
    }
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut escaped = false;
    for c in text.chars() {
        if escaped {
            escaped = false;
        } else if c == '\\' && !quoted {
            escaped = true;
        } else if c == '\'' {
            quoted = !quoted;
        }
        if c == ' ' && !quoted && !escaped {
            words.push(std::mem::take(&mut word));
        } else {
            word.push(c);
        }
    }
    words.push(word);
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in words {
        let indent = if lines.is_empty() { "" } else { "  " };
        let room = width.saturating_sub(2); // for ` \`
        if !line.is_empty() && indent.len() + line.chars().count() + 1 + word.chars().count() > room {
            lines.push(format!("{indent}{line} \\"));
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&word);
    }
    let indent = if lines.is_empty() { "" } else { "  " };
    lines.push(format!("{indent}{line}"));
    lines
}

/// A folded tier's line in full: the repository (or host), then its items as `grove inbox --tier TIER` lists them.
fn group_detail(ctx: &Context, line: &TierLine, items: &[&Item], open: bool) -> String {
    let mut out = format!("{}  {}\n", inbox::tilde_text(ctx, &line.name), line.summary);
    if let Some(repo) = line.repo() {
        let _ = writeln!(out, "  repo  {}", inbox::tilde_text(ctx, repo));
    }
    out.push('\n');
    let mut table = crate::output::Table::default();
    for item in items {
        table.row([
            item.short.clone(),
            item.verb.to_string(),
            inbox::tilde_text(ctx, &item.title),
            item.class.name().to_string(),
        ]);
    }
    out.push_str(&table.render("  "));
    out.push('\n');
    out.push_str(if open {
        "← closes it; its items are listed under it"
    } else {
        "⏎ or → opens it, to act on each item"
    });
    out.push('\n');
    out
}

fn draw_history(frame: &mut Frame, app: &App, look: &Look, area: Rect) {
    let (actions, ctx) = match &app.snapshot {
        Some(s) => (s.actions.as_slice(), Some(&s.ctx)),
        None => (&[][..], None),
    };
    if !app.history_open {
        let mut spans = vec![Span::styled("history ", bold())];
        if actions.is_empty() {
            spans.push(Span::raw("nothing run yet (grove log)"));
        }
        for (n, action) in actions.iter().take(6).enumerate() {
            if n > 0 {
                spans.push(Span::raw("   "));
            }
            let (at, mark, rest) = history_entry(ctx, action);
            let style = if mark == "✓" { look.ok } else { look.failure };
            spans.push(Span::raw(format!("{at} ")));
            spans.push(Span::styled(mark, style));
            spans.push(Span::raw(format!(" {rest}")));
        }
        frame.render_widget(Paragraph::new(Line::from(spans)), area);
        return;
    }
    let block = Block::bordered().title(" history (grove log) ");
    let mut table = crate::output::Table::new(["WHEN", "ITEM", "CLASS", "CONFIRMED", "EXIT", "STEP"]);
    for a in actions {
        table.row([
            a.at.clone(),
            a.short.clone(),
            a.class.clone().unwrap_or_else(|| "?".into()),
            a.confirmed.clone().unwrap_or_else(|| "?".into()),
            a.outcome(),
            ctx.map_or_else(
                || inbox::plain(&a.argv.join(" ")),
                |ctx| inbox::shown_step_of(ctx, &a.item, &a.step()),
            ),
        ]);
    }
    let text = if actions.is_empty() {
        "no actions".to_string()
    } else {
        table.render("")
    };
    // The header, then one line per action: a failed one in the failure role.
    let failed: Vec<bool> = actions.iter().map(|a| a.outcome() != "0").collect();
    let lines: Vec<Line> = text
        .lines()
        .enumerate()
        .map(|(n, l)| {
            let failed = n.checked_sub(1).is_some_and(|i| failed.get(i) == Some(&true));
            Line::styled(
                l.to_string(),
                if failed { look.failure } else { Style::default() },
            )
        })
        .collect();
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// `16:06 ✓ ssh-keygen -Y sign … (sign)`, `15:12 ✗ exit 1 …`: the time (UTC, as logged), the outcome, and the step
/// with its class.
fn history_entry(ctx: Option<&Context>, action: &Action) -> (String, String, String) {
    let at = action.at.get(11..16).unwrap_or(&action.at);
    let outcome = action.outcome();
    let mark = match outcome.parse::<i64>() {
        Ok(0) => "✓".to_string(),
        Ok(code) => format!("✗ exit {code}"),
        Err(_) => format!("✗ {outcome}"),
    };
    let step = ctx.map_or_else(
        || inbox::plain(&action.argv.join(" ")),
        |ctx| {
            let shown = inbox::shown_step_of(ctx, &action.item, &action.step());
            shown
                .split_once(" && ")
                .filter(|(cd, _)| cd.starts_with("cd "))
                .map_or(shown.clone(), |(_, rest)| rest.to_string())
        },
    );
    let step: String = if step.chars().count() > 40 {
        step.chars().take(39).chain(['…']).collect()
    } else {
        step
    };
    let class = action.class.as_deref().unwrap_or("?");
    (at.to_string(), mark, format!("{step} ({class})"))
}

fn footer_line(app: &App, look: &Look) -> Line<'static> {
    match &app.mode {
        Mode::Filter => Line::from(format!("/{}▏  ⏎ keep  Esc clear", app.filter)),
        Mode::Duration(text) => Line::from(format!(
            "snooze for (Nh, Nd or Nw): {text}▏  ⏎ snooze  Esc cancel"
        )),
        Mode::Confirm(_) => Line::from("y runs it; any other key cancels"),
        Mode::Menu { .. } => Line::from("⏎ or 1-9 chooses  j k move  Esc closes"),
        Mode::ConfirmMany(items) => Line::from(many_answer(items)),
        Mode::Help => Line::from("any key closes help"),
        Mode::List => match &app.message {
            Some(message) if message.starts_with("not run") || message.starts_with("grove:") => {
                Line::styled(message.clone(), look.warning.add_modifier(Modifier::BOLD))
            }
            Some(message) => Line::styled(message.clone(), bold()),
            None => key_bar(look),
        },
    }
}

/// The key bar: each key in the accent, its word dim, two spaces between.
fn key_bar(look: &Look) -> Line<'static> {
    let mut spans = Vec::new();
    for (n, (key, word)) in key_bar_keys().into_iter().enumerate() {
        if n > 0 {
            spans.push(Span::styled("  ", look.dim));
        }
        spans.push(Span::styled(key, look.key));
        spans.push(Span::styled(format!(" {word}"), look.dim));
    }
    Line::from(spans)
}

/// The key bar's entries: (key, word): `("⏎", "run")`, `("→ ←", "open")`.
fn key_bar_keys() -> Vec<(&'static str, &'static str)> {
    KEYS.split("  ")
        .map(|entry| {
            // The key is everything before the last word but one for `→ ← open`; else the first word.
            let (key, word) = if let Some(word) = entry.strip_prefix("→ ← ") {
                ("→ ←", word)
            } else {
                entry.split_once(' ').unwrap_or((entry, ""))
            };
            (key, word)
        })
        .collect()
}

/// The key bar's key under column `x` of the footer, when the footer shows the key bar: the key as the bar spells
/// it (`⏎`, `i`, `→ ←`, `q`). A click on the key's word counts.
pub fn key_bar_at(app: &App, footer: Rect, x: u16) -> Option<&'static str> {
    if !matches!(app.mode, Mode::List) || app.message.is_some() || x < footer.x {
        return None;
    }
    let x = usize::from(x - footer.x);
    let mut at = 0;
    for (key, word) in key_bar_keys() {
        let width = Span::raw(key).width() + 1 + Span::raw(word).width();
        if x >= at && x < at + width {
            return Some(key);
        }
        at += width + 2;
    }
    None
}

/// The confirm dialog: what `grove do` prints before it asks (host, class, steps, what is signed), then its
/// question. Only `y` runs.
fn draw_confirm(frame: &mut Frame, app: &App, look: &Look, item: &Item) {
    let Some(ctx) = app.ctx() else {
        return;
    };
    let mut lines: Vec<Line> = crate::act::header(ctx, item)
        .into_iter()
        .map(Line::from)
        .collect();
    lines.push(Line::from(""));
    lines.push(Line::from(crate::act::question(ctx, item)));
    lines.push(Line::from(""));
    lines.push(Line::styled("y runs it; any other key cancels", bold()));
    let lines = fit_confirm(frame, app, lines, 100);
    let title = format!(" {}: needs a fresh y ", item.class.name());
    overlay_rows(frame, title, look.class(item.class), lines, 100);
}

/// The dialog's lines, wrapped by hand to the dialog's width so each is exactly one row, when they fit the screen.
/// When they do not, as many rows as fit, then how many are hidden and that `y` is not offered: never a clipped
/// dialog whose `y` would confirm lines the person did not see. Records the count in `app.hidden_lines`, which the
/// keys read. The result is drawn without wrapping (`overlay_rows`), so what is counted is what is drawn.
fn fit_confirm(frame: &Frame, app: &App, lines: Vec<Line<'static>>, max_width: u16) -> Vec<Line<'static>> {
    let screen = frame.area();
    let available = usize::from(screen.height.saturating_sub(2));
    let mut rows = hard_wrap(lines, inner_width(screen.width, max_width));
    if rows.len() <= available {
        app.hidden_lines.set(0);
        return rows;
    }
    let note = |hidden: usize| {
        Line::styled(
            format!("{hidden} lines hidden: the screen is too small to show every step, so y is not offered"),
            bold(),
        )
    };
    let total = rows.len();
    // The note itself may wrap: keep as many rows as leave room for it.
    let mut kept = available.saturating_sub(1);
    loop {
        let note_rows = hard_wrap(vec![note(total - kept)], inner_width(screen.width, max_width));
        if kept + note_rows.len() <= available || kept == 0 {
            rows.truncate(kept);
            rows.extend(note_rows);
            rows.truncate(available.max(1));
            break;
        }
        kept -= 1;
    }
    app.hidden_lines.set(total - kept);
    rows
}

/// The columns inside an overlay on a screen `screen_width` wide (its border taken off).
fn inner_width(screen_width: u16, max_width: u16) -> usize {
    let width = screen_width
        .saturating_sub(4)
        .min(max_width)
        .max(10)
        .min(screen_width);
    usize::from(width.saturating_sub(2).max(1))
}

/// Each line cut into rows of at most `inner` columns, character by character, keeping each span's style.
fn hard_wrap(lines: Vec<Line<'static>>, inner: usize) -> Vec<Line<'static>> {
    let mut rows = Vec::new();
    for line in lines {
        let mut row: Vec<Span<'static>> = Vec::new();
        let mut used = 0;
        for span in line.spans {
            let mut text = String::new();
            for c in span.content.chars() {
                let width = Span::raw(c.to_string()).width();
                if used + width > inner && used > 0 {
                    if !text.is_empty() {
                        row.push(Span::styled(std::mem::take(&mut text), span.style));
                    }
                    rows.push(Line::from(std::mem::take(&mut row)).style(line.style));
                    used = 0;
                }
                text.push(c);
                used += width;
            }
            if !text.is_empty() {
                row.push(Span::styled(text, span.style));
            }
        }
        rows.push(Line::from(row).style(line.style));
    }
    rows
}

/// The rows `lines` take in an overlay on a screen `screen_width` wide, wrapped as `overlay` wraps them.
fn rows_of(lines: &[Line], screen_width: u16, max_width: u16) -> usize {
    let width = screen_width.saturating_sub(4).min(max_width).max(10);
    let inner = usize::from(width.saturating_sub(2).max(1));
    lines
        .iter()
        .map(|l| {
            let width = l.width().max(1);
            // Word wrapping can take a row more than the characters alone.
            width.div_ceil(inner) + usize::from(width > inner)
        })
        .sum()
}

/// The item's menu (`.`): what Enter does, then its alternatives, each with its verb, class and command. Choosing
/// one does what Enter does with it (`act`'s policy: at once, or a dialog where only `y` runs).
fn draw_menu(frame: &mut Frame, app: &App, look: &Look, item: &Item, cursor: usize) {
    let Some(ctx) = app.ctx() else {
        return;
    };
    let mut entries = vec![(item.verb, item.class, item.next.clone())];
    entries.extend(
        item.alternatives
            .iter()
            .map(|a| (a.verb, a.class, a.next.clone())),
    );
    let verbs = entries.iter().map(|e| e.0.chars().count()).max().unwrap_or(0);
    let mut lines = Vec::new();
    for (n, (verb, class, next)) in entries.iter().enumerate() {
        let marker = if n == cursor { "▸" } else { " " };
        let command = next
            .iter()
            .map(|s| inbox::shown_step(ctx, s))
            .collect::<Vec<_>>()
            .join(" && ");
        let command = if command.is_empty() {
            "nothing to run".to_string()
        } else {
            command
        };
        let line = Line::from(vec![
            Span::raw(format!("{marker} {} {verb:<verbs$}  ", n + 1)),
            Span::styled(format!("{:>6}", class.name()), look.class(*class)),
            Span::raw(format!("  {command}")),
        ]);
        lines.push(if n == cursor {
            selected_line(line, look)
        } else {
            line
        });
    }
    lines.push(Line::from(""));
    lines.push(Line::styled(
        "⏎ or a number chooses: read and local run at once; others ask for a y",
        look.dim,
    ));
    let title = format!(" {} {}: what to do ", item.kind, item.short);
    overlay(frame, title, Style::default(), lines, 110);
}

/// What `y` does with several marked pull requests: lands them, or runs their Lands and Merges.
fn many_answer(items: &[Item]) -> &'static str {
    if items.iter().any(|i| i.merges.is_some()) {
        "y runs them all; any other key cancels"
    } else {
        "y lands them all; any other key cancels"
    }
}

/// The dialog for several Lands and Merges: what `grove do` prints for each, then the one question. Only `y` runs
/// them.
fn draw_confirm_many(frame: &mut Frame, app: &App, look: &Look, items: &[Item]) {
    let Some(ctx) = app.ctx() else {
        return;
    };
    let mut lines = Vec::new();
    for item in items {
        lines.extend(crate::act::header(ctx, item).into_iter().map(Line::from));
    }
    lines.push(Line::from(""));
    let refs: Vec<&Item> = items.iter().collect();
    lines.push(Line::from(crate::act::question_many(ctx, &refs)));
    lines.push(Line::from(""));
    lines.push(Line::styled(many_answer(items), bold()));
    let lines = fit_confirm(frame, app, lines, 110);
    let class = items.iter().map(|i| i.class).max().unwrap_or(Class::Push);
    let title = format!(" {}: {} pull requests, one fresh y ", class.name(), items.len());
    overlay_rows(frame, title, look.class(class), lines, 110);
}

fn draw_help(frame: &mut Frame) {
    let lines: Vec<Line> = HELP.iter().map(|l| Line::from(*l)).collect();
    overlay(frame, " keys ".into(), Style::default(), lines, 80);
}

/// A bordered box over the middle of the screen, as tall as its wrapped text (and no taller than the screen); its
/// border and title in `border` (a confirm dialog's class).
/// An overlay of rows already cut to its width (`fit_confirm`): one row per line, drawn without wrapping.
fn overlay_rows(frame: &mut Frame, title: String, border: Style, rows: Vec<Line>, max_width: u16) {
    let screen = frame.area();
    let width = screen
        .width
        .saturating_sub(4)
        .min(max_width)
        .max(10)
        .min(screen.width);
    let height = u16::try_from(rows.len() + 2)
        .unwrap_or(u16::MAX)
        .min(screen.height);
    let area = Rect {
        x: screen.x + (screen.width.saturating_sub(width)) / 2,
        y: screen.y + (screen.height.saturating_sub(height)) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(rows).block(Block::bordered().border_style(border).title(title)),
        area,
    );
}

fn overlay(frame: &mut Frame, title: String, border: Style, lines: Vec<Line>, max_width: u16) {
    let screen = frame.area();
    let width = screen.width.saturating_sub(4).min(max_width).max(10);
    let rows = rows_of(&lines, screen.width, max_width);
    let height = u16::try_from(rows + 2).unwrap_or(u16::MAX).min(screen.height);
    let area = Rect {
        x: screen.x + (screen.width.saturating_sub(width)) / 2,
        y: screen.y + (screen.height.saturating_sub(height)) / 2,
        width: width.min(screen.width),
        height,
    };
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(lines)
            .block(Block::bordered().border_style(border).title(title))
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn bold() -> Style {
    Style::default().add_modifier(Modifier::BOLD)
}

fn dim() -> Style {
    Style::default().add_modifier(Modifier::DIM)
}
