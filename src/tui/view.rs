//! The dashboard's screen (`docs/concepts/inbox.md` §8), drawn from the app's state alone: no reads, no clock (the
//! caller passes `now`), so a test can draw it into ratatui's `TestBackend` and compare the text.
//!
//! ```text
//! grove · HOST · N need you · M housekeeping (H hidden) · read 3s ago · forge 4m ago
//! ┌ inbox ───────────────────────────┐┌ KIND SHORT ─────────────────────────┐
//! │ GROUP                            ││ what `grove show` prints            │
//! │ ▸ kind  title          …  class  ││                                     │
//! │ housekeeping                     ││                                     │
//! │ + repo  2 behind · 1 dirty       ││                                     │
//! └──────────────────────────────────┘└─────────────────────────────────────┘
//! history: the newest actions from the log, on one line (`h`: a pane, as `grove log`)
//! keys, or what just happened
//! ```
//!
//! No colors: only bold, reverse and dim, so `NO_COLOR` holds and any palette reads.

use std::fmt::Write;
use std::time::SystemTime;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

use super::app::{App, Mode, Row};
use crate::context::Context;
use crate::inbox::{self, HOUSEKEEPING, Housekeeping, Item, NEEDS_YOU, State};
use crate::log::Action;

const KEYS: &str = "⏎ run  → ← open  c copy  s snooze  S snooze for  d dismiss  u unhide  a hidden  / filter  R release  h history  r refresh  ? help  q quit";

const HELP: &[&str] = &[
    "j k ↑ ↓ g G   move",
    "⏎             run: read and local at once; push, sign, merge and host",
    "              open a dialog that repeats host, class, steps and signs,",
    "              where only y runs (as grove do at a terminal)",
    "→ ← space     open / close a repository's housekeeping line (⏎ too)",
    "c             copy the steps as a shell line (OSC 52); the only action",
    "              on another host's or a manual item",
    "s / S         snooze 1d / for a duration you type (Nh, Nd, Nw)",
    "d / u         dismiss / unhide (grove dismiss, grove unhide)",
    "a             show hidden items too (grove inbox --all)",
    "/             filter by text; ⏎ keeps it, Esc clears it",
    "R             only the release group",
    "h             the history as a pane (grove log)",
    "r             refresh now, the forges too (else every 10s, forges every 5m)",
    "q, Ctrl-C     quit",
    "",
    "Every action is a grove command: grove do, snooze, dismiss, unhide.",
];

/// Draw the whole screen.
pub fn draw(frame: &mut Frame, app: &App, now: SystemTime) {
    let history_rows = if app.history_open { 10 } else { 1 };
    let [title, main, history, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(history_rows),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    frame.render_widget(Paragraph::new(title_line(app, now)).style(bold()), title);
    let [list, detail] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(main);
    draw_list(frame, app, list);
    draw_detail(frame, app, detail);
    draw_history(frame, app, history);
    frame.render_widget(Paragraph::new(footer_line(app)), footer);
    match &app.mode {
        Mode::Confirm(item) => draw_confirm(frame, app, item),
        Mode::Help => draw_help(frame),
        _ => {}
    }
}

/// `grove · HOST · 9 need you · 40 housekeeping (3 hidden) · read 3s ago · forge 4m ago`, and what narrows the
/// list.
fn title_line(app: &App, now: SystemTime) -> String {
    let mut parts = vec!["grove".to_string(), app.host.clone()];
    if let Some(snapshot) = &app.snapshot {
        let inbox = &snapshot.inbox;
        let shown = |i: &&Item| i.hidden.is_none() && i.folded_into.is_none();
        let needs = inbox
            .items
            .iter()
            .filter(|i| i.tier == NEEDS_YOU)
            .filter(shown)
            .count();
        let chores = inbox
            .items
            .iter()
            .filter(|i| i.tier == HOUSEKEEPING)
            .filter(shown)
            .count();
        parts.push(format!(
            "{needs} {} you",
            if needs == 1 { "needs" } else { "need" }
        ));
        let mut items = format!("{chores} housekeeping");
        let hidden = inbox.hidden.total();
        if hidden > 0 {
            let _ = write!(items, " ({hidden} hidden)");
        }
        parts.push(items);
    }
    parts.push(app.read_age(now));
    if let Some(forge) = forge_age(app, now) {
        parts.push(forge);
    }
    if app.show_hidden {
        parts.push("showing hidden".into());
    }
    if app.release_only {
        parts.push("release only".into());
    }
    if !app.filter.is_empty() {
        parts.push(format!("filter: {}", app.filter));
    }
    parts.join(" · ")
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

fn draw_list(frame: &mut Frame, app: &App, area: Rect) {
    let block = Block::bordered().title(" inbox ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let (lines, selected) = list_lines(app, usize::from(inner.width));
    // Keep the selected row in view.
    let height = usize::from(inner.height.max(1));
    let offset = selected.map_or(0, |row| row.saturating_sub(height - 1));
    let offset = u16::try_from(offset).unwrap_or(u16::MAX);
    frame.render_widget(Paragraph::new(lines).scroll((offset, 0)), inner);
}

/// The inbox's rows (group headings, items, housekeeping lines, the sources that could not be read), and the
/// selected row.
fn list_lines(app: &App, width: usize) -> (Vec<Line<'static>>, Option<usize>) {
    let mut lines = Vec::new();
    let Some(snapshot) = &app.snapshot else {
        let text = app.error.clone().unwrap_or_else(|| "reading the estate…".into());
        return (vec![Line::from(text)], None);
    };
    let ctx = &snapshot.ctx;
    let rows = app.rows();
    let current = app.current_row().map(|r| r.key());
    let mut selected = None;
    let mut group = None;
    for row in &rows {
        let heading = match row {
            Row::Item { item, under: None } => item.group,
            _ => HOUSEKEEPING,
        };
        if group != Some(heading) {
            lines.push(Line::styled(heading.to_string(), bold()));
            group = Some(heading);
        }
        let chosen = current.as_deref() == Some(row.key().as_str());
        if chosen {
            selected = Some(lines.len());
        }
        let mut style = Style::default();
        if chosen {
            style = style.add_modifier(Modifier::REVERSED);
        }
        let text = match row {
            Row::Item { item, under } => {
                if item.hidden.is_some() {
                    style = style.add_modifier(Modifier::DIM);
                }
                item_row(ctx, item, chosen, under.is_some(), width)
            }
            Row::Group { line, open, .. } => group_row(ctx, line, *open, chosen, width),
        };
        lines.push(Line::styled(text, style));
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
        lines.push(Line::from(format!("? refresh: {error}")));
    }
    for note in notes {
        lines.push(Line::from(note));
    }
    (lines, selected)
}

/// `▸ kind     title …            elsewhere  class`, fitted to `width`; indented under a housekeeping line.
fn item_row(ctx: &Context, item: &Item, chosen: bool, under: bool, width: usize) -> String {
    let marker = if chosen { "▸" } else { " " };
    let indent = if under { "    " } else { "" };
    let kind = kind_label(item);
    let mut right = String::new();
    if item.where_ != ctx.host {
        right.push_str("elsewhere  ");
    }
    if item.hidden.is_some() {
        right.push_str("hidden  ");
    }
    let _ = write!(right, "{:>6}", item.class.name());
    let left = format!(
        "{marker} {indent}{kind:<8} {}",
        inbox::tilde_text(ctx, &item.title)
    );
    fit(&left, &right, width)
}

/// `▸ + assistant  14 old worktrees · 3 pins behind · 1 unpushed` (`-` when open), fitted to `width`.
fn group_row(ctx: &Context, line: &Housekeeping, open: bool, chosen: bool, width: usize) -> String {
    let marker = if chosen { "▸" } else { " " };
    let sign = if open { "-" } else { "+" };
    let left = format!(
        "{marker} {sign} {}  {}",
        inbox::tilde_text(ctx, &line.name),
        line.summary
    );
    fit(&left, "", width)
}

/// A short kind for the list: the id's first part, without `git.` (`dirty`, `run`, `stop`, `plan`, `pr`).
fn kind_label(item: &Item) -> &str {
    let first = item.id.split(':').next().unwrap_or(item.kind);
    first.strip_prefix("git.").unwrap_or(first)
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

fn draw_detail(frame: &mut Frame, app: &App, area: Rect) {
    let (title, text) = match (app.current_row(), app.ctx()) {
        (Some(Row::Item { item, .. }), Some(ctx)) => (
            format!(" {} {} ", item.kind, item.short),
            inbox::detail(ctx, item),
        ),
        (
            Some(Row::Group {
                line, items, open, ..
            }),
            Some(ctx),
        ) => (
            format!(" housekeeping {} ", line.name),
            group_detail(ctx, &line, &items, open),
        ),
        _ => (" detail ".to_string(), String::new()),
    };
    let lines: Vec<Line> = text.lines().map(|l| Line::from(l.to_string())).collect();
    let block = Block::bordered().title(title);
    frame.render_widget(
        Paragraph::new(lines).block(block).wrap(Wrap { trim: false }),
        area,
    );
}

/// A housekeeping line in full: the repository, then its items as `grove inbox --housekeeping` lists them.
fn group_detail(ctx: &Context, line: &Housekeeping, items: &[&Item], open: bool) -> String {
    let mut out = format!("{}  {}\n", inbox::tilde_text(ctx, &line.name), line.summary);
    if let Some(repo) = &line.repo {
        let _ = writeln!(out, "  repo  {}", inbox::tilde_text(ctx, repo));
    }
    out.push('\n');
    let mut table = crate::output::Table::default();
    for item in items {
        table.row([
            item.short.clone(),
            item.kind.to_string(),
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

fn draw_history(frame: &mut Frame, app: &App, area: Rect) {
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
            spans.push(Span::raw(history_entry(ctx, action)));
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
            ctx.map_or_else(|| a.argv.join(" "), |ctx| inbox::shown_step(ctx, &a.step())),
        ]);
    }
    let text = if actions.is_empty() {
        "no actions".to_string()
    } else {
        table.render("")
    };
    let lines: Vec<Line> = text.lines().map(|l| Line::from(l.to_string())).collect();
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// `16:06 ✓ ssh-keygen -Y sign … (sign)`, `15:12 ✗ exit 1 …`: the time (UTC, as logged), the outcome, the step.
fn history_entry(ctx: Option<&Context>, action: &Action) -> String {
    let at = action.at.get(11..16).unwrap_or(&action.at);
    let outcome = action.outcome();
    let mark = match outcome.parse::<i64>() {
        Ok(0) => "✓".to_string(),
        Ok(code) => format!("✗ exit {code}"),
        Err(_) => format!("✗ {outcome}"),
    };
    let step = ctx.map_or_else(
        || action.argv.join(" "),
        |ctx| {
            let shown = inbox::shown_step(ctx, &action.step());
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
    format!("{at} {mark} {step} ({class})")
}

fn footer_line(app: &App) -> Line<'static> {
    match &app.mode {
        Mode::Filter => Line::from(format!("/{}▏  ⏎ keep  Esc clear", app.filter)),
        Mode::Duration(text) => Line::from(format!(
            "snooze for (Nh, Nd or Nw): {text}▏  ⏎ snooze  Esc cancel"
        )),
        Mode::Confirm(_) => Line::from("y runs it; any other key cancels"),
        Mode::Help => Line::from("any key closes help"),
        Mode::List => match &app.message {
            Some(message) => Line::styled(message.clone(), bold()),
            None => Line::styled(KEYS, Style::default().add_modifier(Modifier::DIM)),
        },
    }
}

/// The confirm dialog: what `grove do` prints before it asks (host, class, steps, what is signed), then its
/// question. Only `y` runs.
fn draw_confirm(frame: &mut Frame, app: &App, item: &Item) {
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
    let title = format!(" {}: needs a fresh y ", item.class.name());
    overlay(frame, title, lines, 100);
}

fn draw_help(frame: &mut Frame) {
    let lines: Vec<Line> = HELP.iter().map(|l| Line::from(*l)).collect();
    overlay(frame, " keys ".into(), lines, 80);
}

/// A bordered box over the middle of the screen, as tall as its wrapped text (and no taller than the screen).
fn overlay(frame: &mut Frame, title: String, lines: Vec<Line>, max_width: u16) {
    let screen = frame.area();
    let width = screen.width.saturating_sub(4).min(max_width).max(10);
    let inner = usize::from(width.saturating_sub(2).max(1));
    let rows: usize = lines
        .iter()
        .map(|l| {
            let width = l.width().max(1);
            // Word wrapping can take a row more than the characters alone.
            width.div_ceil(inner) + usize::from(width > inner)
        })
        .sum();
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
            .block(Block::bordered().title(title))
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn bold() -> Style {
    Style::default().add_modifier(Modifier::BOLD)
}
