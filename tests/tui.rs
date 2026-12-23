//! The dashboard (`docs/concepts/inbox.md` §8, §9, §10): what it draws, what each key does, that it shows the
//! CLI's items, and that it uses only the library's front-end modules.
//!
//! - **Render snapshots:** ratatui's `TestBackend` draws the screen for a fixed inbox at a fixed time, and the
//!   buffer's text is compared with `tests/snapshots/tui/NAME.txt`. `GROVE_SNAPSHOTS=overwrite cargo test` rewrites
//!   them; review that diff like a transcript's.
//! - **Keys:** a table of key -> state change or intent, on the app alone.
//! - **Parity:** in the estate, the dashboard's items and detail are `grove inbox`'s and `grove show`'s. The
//!   dashboard's side runs in a child process of this test binary, with the estate's environment, so the library
//!   reads the fixture world and never the real one.
#![cfg(feature = "tui")]

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use grove::context::Context;
use grove::fact::Fact;
use grove::inbox::{Alt, Inbox, Item, Signs, Sources, State};
use grove::log::{Action, Confirmed, Outcome};
use grove::step::{Class, Step};
use grove::tui::app::{App, Intent, Mode, Snapshot};
use grove::tui::keys;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use serde_json::json;

/// 2026-12-01T16:00:00Z.
fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_796_140_800)
}

fn ctx() -> Context {
    Context {
        home: "/home/u".into(),
        host: "testhost".into(),
        now: now(),
        json: false,
        agent: None,
    }
}

fn item(id: &str, kind: &'static str, group: &'static str, title: &str, next: Vec<Step>) -> Item {
    let class = grove::step::class_of(&next);
    let short = grove::inbox::digest(id.as_bytes())[..6].to_string();
    let mut facts = BTreeMap::new();
    facts.insert("state".to_string(), Fact::known(json!(title), "fixture", now()));
    Item {
        id: id.into(),
        short,
        rev: "0123456789ab".into(),
        kind,
        verb: grove::inbox::words::verb(kind),
        group,
        // `Inbox::new` decides it again from the item as the test leaves it.
        tier: grove::inbox::NEEDS_YOU,
        title: title.into(),
        sentence: grove::inbox::words::sentence(kind, title, &facts),
        repo: None,
        at: None,
        facts,
        class,
        where_: "testhost".into(),
        runs_here: true,
        why_not: None,
        next,
        alternatives: Vec::new(),
        signs: None,
        signer: None,
        merges: None,
        hidden: None,
        ends_when: "the fixture changes",
        folded_into: None,
        repo_name: None,
        chosen: None,
        acted: None,
    }
}

/// The item with these facts too, its sentence said again from them.
fn with_facts(mut item: Item, pairs: &[(&str, serde_json::Value)]) -> Item {
    for (name, value) in pairs {
        item.facts
            .insert((*name).to_string(), Fact::known(value.clone(), "fixture", now()));
    }
    item.sentence = grove::inbox::words::sentence(item.kind, &item.title, &item.facts);
    item
}

#[allow(clippy::too_many_lines)] // the fixture items, written out
/// One item of each kind of action: sign (with what it signs), read, push, nothing to run (hidden), and another
/// host's.
fn items() -> Vec<Item> {
    let landing = Path::new("/home/u/records/landing/2026-12");
    let mut plan = item(
        "plan:2026-12-01-tool-0.3.0",
        "plan.sign",
        "release",
        "plan 2026-12-01-tool-0.3.0: unsigned, expires 2099-01-01",
        vec![
            Step::run(
                [
                    "ssh-keygen",
                    "-Y",
                    "sign",
                    "-f",
                    "/home/u/keys/person.pub",
                    "-n",
                    "landing-plan",
                    "2026-12-01-tool-0.3.0.md",
                ],
                landing,
                Class::Sign,
            ),
            Step::run(
                [
                    "asst",
                    "land",
                    "--plan",
                    "2026-12-01-tool-0.3.0.md",
                    "--dry-run",
                    "--sign-tags",
                    "--json",
                ],
                landing,
                Class::Read,
            ),
        ],
    );
    plan.signs = Some(Signs {
        file: landing.join("2026-12-01-tool-0.3.0.md"),
        sha256: "d7264978".repeat(8),
        matches_head: true,
        namespace: "landing-plan",
        key: Some("/home/u/keys/person.pub".into()),
        entries: vec!["merge tool#5 main -> 6847c9b35aff".into()],
        tags: Vec::new(),
    });
    let beta = Path::new("/home/u/src/beta");
    let mut run = with_facts(
        item(
            "run:testhost:a1b2:2026-11-20T09:00:00",
            "run.review",
            "runs",
            "beta: pot run a1b2 in review, 2 commits (1 unsigned)",
            vec![Step::run(["pot", "review", "a1b2", "--fetch"], beta, Class::Read)],
        ),
        &[
            ("run", json!("a1b2")),
            ("commits", json!({"total": 2, "unsigned": 1})),
        ],
    );
    run.alternatives = vec![
        Alt::new(
            "show",
            "Show run",
            vec![Step::run(["pot", "review", "a1b2"], beta, Class::Read)],
        ),
        Alt::new(
            "log",
            "Run log",
            vec![Step::run(["pot", "runs", "a1b2"], beta, Class::Read)],
        ),
        Alt::new(
            "discard",
            "Discard run",
            vec![Step::run(
                ["pot", "review", "a1b2", "--discard"],
                beta,
                Class::Local,
            )],
        ),
    ];
    let mut push = with_facts(
        item(
            "git.unpushed:testhost:/home/u/src/alpha:main",
            "git.unpushed",
            "repos",
            "alpha main: 2 commits not pushed",
            vec![Step::run(
                ["git", "-C", "/home/u/src/alpha", "push"],
                Path::new("/home/u/src/alpha"),
                Class::Push,
            )],
        ),
        &[
            ("branch", json!("main")),
            ("upstream", json!("origin/main")),
            ("ahead", json!(2)),
        ],
    );
    push.repo = Some("git.example.org/daniel/alpha".into());
    push.repo_name = Some("alpha".into());
    let mut dirty = item(
        "git.dirty:testhost:/home/u/src/gamma",
        "git.dirty",
        "repos",
        "gamma: 3 files changed",
        Vec::new(),
    );
    dirty.hidden = Some(grove::hide::dismiss("0123456789ab", now()));
    dirty.repo = Some("git.example.org/daniel/gamma".into());
    dirty.repo_name = Some("gamma".into());
    let mut host = item(
        "host:mac:switch:.workstation",
        "host.step",
        "hosts",
        "mac: ~/.workstation activated 1a2b3c, HEAD 4d5e6f",
        vec![Step::run(
            ["sh", "-c", "home-manager switch"],
            Path::new("/home/u/.workstation"),
            Class::Host,
        )],
    );
    host.where_ = "mac".into();
    host.runs_here = false;
    host.why_not = Some("it runs on mac; grove shows it and never runs it here".into());
    vec![plan, run, push, dirty, host]
}

fn sources() -> Sources {
    Sources {
        git: State::Ok,
        tuteur: State::Ok,
        pot: State::Ok,
        hosts: State::Ok,
        doctor: State::Ok,
        landing: State::Ok,
        forge: State::Ok,
        runner: State::Ok,
        asks: State::Ok,
        facts: State::Ok,
    }
}

fn actions() -> Vec<Action> {
    let action =
        |at: &str, short: &str, class: &str, confirmed: &str, argv: &[&str], cwd: &str, exit: i64| Action {
            action: format!("{}-1-1", at.replace(['-', ':'], "")),
            item: "run:testhost:a1b2:2026-11-20T09:00:00".into(),
            short: short.into(),
            rev: Some("0123456789ab".into()),
            at: at.into(),
            who: Some("u".into()),
            via: Some("tui".into()),
            host: Some("testhost".into()),
            class: Some(class.into()),
            confirmed: Some(confirmed.into()),
            step: Some(1),
            of: Some(1),
            argv: argv.iter().map(ToString::to_string).collect(),
            cwd: Some(cwd.into()),
            signs: None,
            end: Some(Outcome {
                exit: Some(exit),
                signal: None,
                ms: Some(7000),
                error: None,
                ended_at: at.into(),
            }),
        };
    vec![
        action(
            "2026-12-01T15:40:00Z",
            "40c7fd",
            "read",
            "key",
            &["pot", "review", "a1b2", "--fetch"],
            "/home/u/src/beta",
            0,
        ),
        action(
            "2026-12-01T15:12:00Z",
            "9c2d11",
            "push",
            "answer",
            &["git", "-C", "/home/u/src/alpha", "push"],
            "/home/u/src/alpha",
            1,
        ),
    ]
}

/// An app showing the fixture inbox, read 3 seconds before `now`, forges 4 minutes before.
fn app() -> App {
    let mut ctx = ctx();
    ctx.now = now() - Duration::from_secs(3);
    let inbox = Inbox::new(&ctx, items(), sources(), Some(now() - Duration::from_secs(240)));
    let mut app = App::new("testhost");
    app.apply(Ok(Snapshot {
        ctx,
        inbox,
        actions: actions(),
    }));
    app
}

/// The screen as text, one line per row, without trailing spaces.
fn render(app: &App, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
    terminal
        .draw(|frame| grove::tui::view::draw(frame, app, now()))
        .expect("draws");
    let buffer = terminal.backend().buffer();
    let mut text = String::new();
    for y in 0..buffer.area.height {
        let mut line = String::new();
        for x in 0..buffer.area.width {
            line.push_str(buffer[(x, y)].symbol());
        }
        text.push_str(line.trim_end());
        text.push('\n');
    }
    text
}

/// Compare with `tests/snapshots/tui/NAME.txt`, or write it under `GROVE_SNAPSHOTS=overwrite`.
fn snapshot(name: &str, text: &str) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/snapshots/tui/{name}.txt"));
    if std::env::var("GROVE_SNAPSHOTS").as_deref() == Ok("overwrite") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!(
            "no snapshot {}; write it with GROVE_SNAPSHOTS=overwrite cargo test --test tui, then review it:\n{text}",
            path.display()
        )
    });
    assert!(
        expected == text,
        "{name} differs from {}\n--- expected\n{expected}\n--- drawn\n{text}",
        path.display()
    );
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn press(app: &mut App, code: KeyCode) -> Option<Intent> {
    keys::handle(app, key(code))
}

/// Select the first item of `kind`, opening the housekeeping lines on the way.
fn select(app: &mut App, kind: &str) {
    app.jump(false);
    for _ in 0..20 {
        if app.current().is_some_and(|i| i.kind == kind) {
            return;
        }
        app.open(true);
        app.step(1);
    }
    panic!("no visible {kind} item");
}

#[test]
fn draws_the_inbox_detail_and_history_line() {
    snapshot("inbox", &render(&app(), 140, 30));
}

#[test]
fn draws_a_housekeeping_line_open_and_its_detail() {
    let mut app = app();
    press(&mut app, KeyCode::Char('a'));
    press(&mut app, KeyCode::Char('G'));
    press(&mut app, KeyCode::Right);
    snapshot("housekeeping", &render(&app, 140, 20));
}

#[test]
fn draws_a_sign_confirm_dialog_with_what_it_signs() {
    let mut app = app();
    select(&mut app, "plan.sign");
    assert!(press(&mut app, KeyCode::Enter).is_none());
    assert!(matches!(app.mode, Mode::Confirm(_)));
    snapshot("confirm-sign", &render(&app, 140, 30));
}

#[test]
fn draws_the_history_pane_and_hidden_items() {
    let mut app = app();
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Char('a'));
    snapshot("history", &render(&app, 140, 30));
}

#[test]
fn draws_before_the_first_read_and_with_nothing_to_do() {
    let app = App::new("testhost");
    snapshot("reading", &render(&app, 80, 12));

    let mut ctx = ctx();
    ctx.now = now();
    let mut empty = App::new("testhost");
    let mut sources = sources();
    sources.pot = State::Failed("pot runs --json exited 2".into());
    empty.apply(Ok(Snapshot {
        inbox: Inbox::new(&ctx, Vec::new(), sources, None),
        ctx,
        actions: Vec::new(),
    }));
    snapshot("empty", &render(&empty, 100, 12));
}

/// Enter does what `grove do` does at a terminal, by class (`act::policy`): read and local run on the key; push,
/// sign, merge and host open the dialog, where only `y` runs.
#[test]
fn enter_follows_the_confirm_policy_by_class() {
    for (class, asks) in [
        (Class::Read, false),
        (Class::Local, false),
        (Class::Push, true),
        (Class::Sign, true),
        (Class::Merge, true),
        (Class::Host, true),
    ] {
        let one = item(
            "run:testhost:x:2026-11-20T09:00:00",
            "run.review",
            "runs",
            "x",
            vec![Step::run(["true"], Path::new("/home/u/src/x"), class)],
        );
        let mut app = App::new("testhost");
        app.apply(Ok(Snapshot {
            inbox: Inbox::new(&ctx(), vec![one], sources(), None),
            ctx: ctx(),
            actions: Vec::new(),
        }));
        let intent = press(&mut app, KeyCode::Enter);
        if asks {
            assert!(intent.is_none(), "{class:?} ran without a y");
            assert!(matches!(app.mode, Mode::Confirm(_)), "{class:?}");
            let ran = press(&mut app, KeyCode::Char('y'));
            assert!(
                matches!(
                    ran,
                    Some(Intent::Run {
                        confirmed: Confirmed::Answer,
                        ..
                    })
                ),
                "{class:?}: {ran:?}"
            );
        } else {
            assert!(
                matches!(
                    intent,
                    Some(Intent::Run {
                        confirmed: Confirmed::Key,
                        ..
                    })
                ),
                "{class:?}: {intent:?}"
            );
        }
    }
}

#[test]
fn only_a_fresh_y_runs_a_confirm_class() {
    for declined in [
        KeyCode::Char('n'),
        KeyCode::Char('Y'),
        KeyCode::Enter,
        KeyCode::Esc,
        KeyCode::Char('q'),
    ] {
        let mut app = app();
        select(&mut app, "git.unpushed");
        assert!(press(&mut app, KeyCode::Enter).is_none());
        assert!(press(&mut app, declined).is_none(), "{declined:?} ran it");
        assert!(matches!(app.mode, Mode::List));
        assert!(app.message.as_deref().unwrap().starts_with("not run: declined"));
        // The dialog is gone: a y now is just a key.
        assert!(press(&mut app, KeyCode::Char('y')).is_none());
    }
    // Ctrl-C in the dialog quits; it never runs.
    let mut app = app();
    select(&mut app, "git.unpushed");
    press(&mut app, KeyCode::Enter);
    let quit = keys::handle(&mut app, KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
    assert!(matches!(quit, Some(Intent::Quit)));
}

/// The key table (inbox note §8), on the app's state alone.
#[test]
fn keys() {
    let mut app = app();
    assert_eq!(app.current().unwrap().kind, "plan.sign");
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.current().unwrap().kind, "run.review");
    // Another host's item is folded into its host's line, under `elsewhere`.
    press(&mut app, KeyCode::Down);
    assert_eq!(app.current_row().unwrap().key(), "elsewhere:mac");
    press(&mut app, KeyCode::Char('k'));
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Up);
    assert_eq!(app.current().unwrap().kind, "plan.sign");
    press(&mut app, KeyCode::Char('g'));
    assert_eq!(app.current().unwrap().kind, "plan.sign");

    // Another host's item: Enter refuses with act's reason; c copies its steps.
    select(&mut app, "host.step");
    assert!(press(&mut app, KeyCode::Enter).is_none());
    assert_eq!(
        app.message.as_deref(),
        Some("not run: it runs on mac; grove shows it and never runs it here (c copies its steps)")
    );
    match press(&mut app, KeyCode::Char('c')) {
        Some(Intent::Copy(line)) => assert_eq!(line, "cd ~/.workstation && sh -c 'home-manager switch'"),
        other => panic!("{other:?}"),
    }

    // s snoozes a day at the rev shown; S asks a duration; d dismisses.
    select(&mut app, "run.review");
    let id = app.current().unwrap().id.clone();
    match press(&mut app, KeyCode::Char('s')) {
        Some(Intent::Snooze { id: i, rev, duration }) => {
            assert_eq!(
                (i.as_str(), rev.as_str(), duration),
                (id.as_str(), "0123456789ab", keys::SNOOZE)
            );
        }
        other => panic!("{other:?}"),
    }
    press(&mut app, KeyCode::Char('S'));
    press(&mut app, KeyCode::Char('2'));
    press(&mut app, KeyCode::Char('h'));
    assert!(matches!(&app.mode, Mode::Duration(t) if t == "2h"));
    match press(&mut app, KeyCode::Enter) {
        Some(Intent::Snooze { duration, .. }) => assert_eq!(duration, Duration::from_secs(7200)),
        other => panic!("{other:?}"),
    }
    press(&mut app, KeyCode::Char('S'));
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char('m'));
    assert!(press(&mut app, KeyCode::Enter).is_none());
    assert_eq!(
        app.message.as_deref(),
        Some("a duration is Nh, Nd or Nw (such as 1d), not 3m")
    );
    assert!(matches!(press(&mut app, KeyCode::Char('d')), Some(Intent::Dismiss { id: i, .. }) if i == id));

    // u on an item that is not hidden says so; a shows hidden items, and u unhides one.
    assert!(press(&mut app, KeyCode::Char('u')).is_none());
    assert!(app.message.as_deref().unwrap().ends_with("is not hidden"));
    assert!(!app.visible().iter().any(|i| i.kind == "git.dirty"));
    press(&mut app, KeyCode::Char('a'));
    select(&mut app, "git.dirty");
    assert!(matches!(
        press(&mut app, KeyCode::Char('u')),
        Some(Intent::Unhide { .. })
    ));
    // Nothing to run, nothing to copy.
    assert!(press(&mut app, KeyCode::Enter).is_none());
    assert!(app.message.as_deref().unwrap().ends_with("nothing to run"));
    assert!(press(&mut app, KeyCode::Char('c')).is_none());
    press(&mut app, KeyCode::Char('a'));

    // / filters by text; Esc clears it. R shows the release group alone.
    press(&mut app, KeyCode::Char('/'));
    for c in "alpha".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    press(&mut app, KeyCode::Enter);
    let kinds: Vec<&str> = app.visible().iter().map(|i| i.kind).collect();
    assert_eq!(kinds, ["git.unpushed"]);
    assert_eq!(app.current().unwrap().kind, "git.unpushed");
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.visible().len(), 4);
    press(&mut app, KeyCode::Char('R'));
    let kinds: Vec<&str> = app.visible().iter().map(|i| i.kind).collect();
    assert_eq!(kinds, ["plan.sign"]);
    press(&mut app, KeyCode::Char('R'));

    // h, ?, r, q.
    press(&mut app, KeyCode::Char('h'));
    assert!(app.history_open);
    press(&mut app, KeyCode::Char('?'));
    assert!(matches!(app.mode, Mode::Help));
    assert!(
        press(&mut app, KeyCode::Char('q')).is_none(),
        "q closes help, it does not quit"
    );
    assert!(matches!(app.mode, Mode::List));
    assert!(matches!(
        press(&mut app, KeyCode::Char('r')),
        Some(Intent::Refresh)
    ));
    assert!(matches!(press(&mut app, KeyCode::Char('q')), Some(Intent::Quit)));
}

/// `.` opens the item's menu: Enter's action, then the alternatives from its tool's commands (inbox note §13).
/// Choosing one does what Enter does with it: a local alternative runs on the key, as `grove do ITEM --alt KEY`.
#[test]
fn the_menu_offers_the_alternatives() {
    let mut app = app();
    select(&mut app, "run.review");
    assert!(press(&mut app, KeyCode::Char('.')).is_none());
    assert!(matches!(app.mode, Mode::Menu { cursor: 0, .. }));
    snapshot("menu", &render(&app, 140, 30));

    // Esc closes it; Enter on the first entry is Enter on the item.
    press(&mut app, KeyCode::Esc);
    assert!(matches!(app.mode, Mode::List));
    press(&mut app, KeyCode::Char('.'));
    match press(&mut app, KeyCode::Enter) {
        Some(Intent::Run { item, confirmed }) => {
            assert_eq!(item.chosen, None);
            assert_eq!(
                item.next[0].display(|p| p.display().to_string()),
                "cd /home/u/src/beta && pot review a1b2 --fetch"
            );
            assert_eq!(confirmed, Confirmed::Key);
        }
        other => panic!("{other:?}"),
    }

    // A number chooses; j and k move. Discard is local: it runs on the key.
    press(&mut app, KeyCode::Char('.'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('k'));
    assert!(matches!(app.mode, Mode::Menu { cursor: 1, .. }));
    match press(&mut app, KeyCode::Char('4')) {
        Some(Intent::Run { item, confirmed }) => {
            assert_eq!(item.chosen, Some("discard"));
            assert_eq!(item.verb, "Discard run");
            assert_eq!(item.class, Class::Local);
            assert_eq!(
                item.next[0].display(|p| p.display().to_string()),
                "cd /home/u/src/beta && pot review a1b2 --discard"
            );
            assert_eq!(confirmed, Confirmed::Key);
        }
        other => panic!("{other:?}"),
    }
    // A number past the entries does nothing; the menu stays.
    press(&mut app, KeyCode::Char('.'));
    assert!(press(&mut app, KeyCode::Char('9')).is_none());
    assert!(matches!(app.mode, Mode::Menu { .. }));
}

/// A pull request grove can land: Enter opens it; its menu has Land (a push of its head to main).
fn pull(number: u64, sha: &str) -> Item {
    let path = Path::new("/home/u/src/alpha");
    let mut pr = with_facts(
        item(
            &format!("pr:git.example.org/daniel/alpha#{number}"),
            "forge.pr",
            "forge",
            &format!("alpha #{number}: an agent's change (an agent's, CI success)"),
            vec![Step::run(
                ["grove", "open", ".", "--pr", &number.to_string()],
                path,
                Class::Read,
            )],
        ),
        &[
            (
                "pull",
                json!({"number": number, "agent": true, "mine": false, "review_requested": false, "ci": {"state": "success"}}),
            ),
            (
                "land",
                json!({"remote": "origin", "base": "main", "head_sha": sha, "ci": "success", "fast_forward": true,
                       "authority_paths": ["AGENTS.md"], "release": null}),
            ),
        ],
    );
    pr.alternatives = vec![Alt::new(
        "land",
        "Land",
        vec![
            Step::run(
                ["git", "-C", "/home/u/src/alpha", "fetch", "origin"],
                path,
                Class::Local,
            ),
            Step::run(
                [
                    "git".to_string(),
                    "-C".into(),
                    "/home/u/src/alpha".into(),
                    "push".into(),
                    "origin".into(),
                    format!("{sha}:refs/heads/main"),
                ],
                path,
                Class::Push,
            ),
        ],
    )];
    pr
}

/// `m` marks pull requests; Enter lands the marked ones after one `y`, one push each (`grove do A B --alt land`).
#[test]
fn marked_pull_requests_land_together() {
    let mut app = App::new("testhost");
    let mut items = items();
    items.push(pull(4, &"4".repeat(40)));
    items.push(pull(5, &"5".repeat(40)));
    app.apply(Ok(Snapshot {
        inbox: Inbox::new(&ctx(), items, sources(), None),
        ctx: ctx(),
        actions: Vec::new(),
    }));
    // m on anything else says so.
    select(&mut app, "run.review");
    assert!(press(&mut app, KeyCode::Char('m')).is_none());
    assert!(
        app.message
            .as_deref()
            .unwrap()
            .ends_with("m marks pull requests to land or merge; this is none")
    );
    select(&mut app, "forge.pr");
    press(&mut app, KeyCode::Char('m'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('m'));
    assert_eq!(app.marked.len(), 2);
    assert!(press(&mut app, KeyCode::Enter).is_none());
    assert!(matches!(&app.mode, Mode::ConfirmMany(items) if items.len() == 2));
    snapshot("confirm-land", &render(&app, 140, 36));
    match press(&mut app, KeyCode::Char('y')) {
        Some(Intent::RunMany { items }) => {
            assert_eq!(items.len(), 2);
            assert!(
                items
                    .iter()
                    .all(|i| i.chosen == Some("land") && i.class == Class::Push)
            );
        }
        other => panic!("{other:?}"),
    }
    assert!(app.marked.is_empty());
    // Any other key declines; Esc clears the marks.
    press(&mut app, KeyCode::Char('m'));
    press(&mut app, KeyCode::Enter);
    assert!(press(&mut app, KeyCode::Char('n')).is_none());
    assert!(app.message.as_deref().unwrap().starts_with("not run: declined"));
    press(&mut app, KeyCode::Esc);
    assert!(app.marked.is_empty());
}

/// The detail pane leads with the verb, a plain sentence and the command; `i` adds the ids, revs and facts.
#[test]
fn i_shows_the_details() {
    let mut app = app();
    select(&mut app, "run.review");
    press(&mut app, KeyCode::Char('i'));
    assert!(app.details);
    snapshot("details", &render(&app, 140, 30));
    press(&mut app, KeyCode::Char('i'));
    assert!(!app.details);
}

/// A long command breaks between words, with ` \`, never inside a path; `cd DIR` is a line of its own.
#[test]
fn a_long_command_breaks_between_words() {
    let dir = Path::new("/home/u/src/worktrees/knowledge-base-kit/agent-release-notes-and-upgrade-guide");
    let long = item(
        "pin:testhost:/home/u/src/worktrees/knowledge-base-kit/agent-release-notes-and-upgrade-guide:pattern kbk",
        "pin.behind",
        "repos",
        "knowledge-base-kit: pattern notebook-kit v3.1.0, latest v3.2.0",
        vec![
            Step::run(
                [
                    "tuteur",
                    "upgrade",
                    "-C",
                    "/home/u/src/worktrees/knowledge-base-kit/agent-release-notes-and-upgrade-guide",
                    "notebook-kit@v3.2.0",
                ],
                dir,
                Class::Local,
            ),
            Step::run(
                ["sh", "-c", "echo 'a quoted phrase that must stay whole' && true"],
                Path::new("/home/u/src/a"),
                Class::Local,
            ),
        ],
    );
    let mut app = App::new("testhost");
    app.apply(Ok(Snapshot {
        inbox: Inbox::new(&ctx(), vec![long], sources(), None),
        ctx: ctx(),
        actions: Vec::new(),
    }));
    press(&mut app, KeyCode::Char('a'));
    select(&mut app, "pin.behind");
    snapshot("long-command", &render(&app, 120, 24));
}

/// Housekeeping lines (inbox note §12): one per repository, opened and closed by keys; item keys on a line say
/// what it takes.
#[test]
fn housekeeping_lines_open_and_close() {
    let mut app = app();
    // The last row is alpha's housekeeping line: no item is selected, and item keys say what the line takes.
    press(&mut app, KeyCode::Char('G'));
    assert!(app.current().is_none());
    assert_eq!(
        app.current_row().unwrap().key(),
        "housekeeping:git.example.org/daniel/alpha"
    );
    assert!(press(&mut app, KeyCode::Char('s')).is_none());
    assert_eq!(
        app.message.as_deref(),
        Some("alpha: a repository's housekeeping (⏎ or → opens it)")
    );
    // Enter opens it, j reaches its item, ← closes it from there (back on the line), → and space open it.
    assert!(press(&mut app, KeyCode::Enter).is_none());
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.current().unwrap().kind, "git.unpushed");
    press(&mut app, KeyCode::Left);
    assert!(app.current().is_none());
    assert_eq!(app.rows().len(), 4);
    press(&mut app, KeyCode::Right);
    assert_eq!(app.rows().len(), 5);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.rows().len(), 4);
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(app.rows().len(), 5);
}

/// The selection follows its item across refreshes, and falls back to the same row when the item ends.
#[test]
fn the_selection_survives_a_refresh() {
    let mut app = app();
    select(&mut app, "git.unpushed");
    let refreshed = |drop_kind: &str| {
        let ctx = ctx();
        let items = items().into_iter().filter(|i| i.kind != drop_kind).collect();
        Ok(Snapshot {
            inbox: Inbox::new(&ctx, items, sources(), None),
            ctx,
            actions: Vec::new(),
        })
    };
    app.apply(refreshed("run.review"));
    assert_eq!(app.current().unwrap().kind, "git.unpushed");
    // The unpushed item ends (and the run is back): the selection stays on its row, or the last one.
    app.apply(refreshed("git.unpushed"));
    assert_eq!(app.current().unwrap().kind, "host.step");
}

/// Inside a pot run, items carry act's refusal, and Enter says it.
#[test]
fn inside_a_pot_run_enter_refuses() {
    let mut items = items();
    for i in &mut items {
        if !i.next.is_empty() {
            i.runs_here = false;
            i.why_not = Some("grove is inside a pot run (POT_POLICY is set)".into());
        }
    }
    let mut app = App::new("testhost");
    app.apply(Ok(Snapshot {
        inbox: Inbox::new(&ctx(), items, sources(), None),
        ctx: ctx(),
        actions: Vec::new(),
    }));
    for kind in ["plan.sign", "run.review", "git.unpushed"] {
        select(&mut app, kind);
        assert!(press(&mut app, KeyCode::Enter).is_none(), "{kind}");
        assert!(matches!(app.mode, Mode::List));
        assert!(
            app.message.as_deref().unwrap().contains("inside a pot run"),
            "{kind}"
        );
    }
}

/// The dashboard decides nothing (inbox note §9): `src/tui/` uses only the library's front-end modules and plain
/// types, never git, the sources, the forges or the config directly.
#[test]
fn the_dashboard_uses_only_front_end_modules() {
    const ALLOWED: [&str; 12] = [
        "inbox", "act", "hide", "log", "output", // inbox note §9 ("releases" does not exist yet)
        "context", "error", "exit",
        "step",     // types: where it runs, errors, the exit code, a step's class
        "theme",    // plain types: the roles' paints (§15)
        "children", // no facts: restore the terminal on the signal that kills grove's tools
        "status",   // no facts: the inbox's verdict, as the terminal's program status (OSC 7501)
    ];
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tui");
    let mut checked = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        for (n, line) in text.lines().enumerate() {
            for (at, _) in line.match_indices("crate::") {
                let module: String = line[at + 7..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                assert!(
                    ALLOWED.contains(&module.as_str()),
                    "{}:{}: crate::{module} is not a front-end module: {line}",
                    path.display(),
                    n + 1
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 10, "no crate:: paths found under {}", dir.display());
}

/// In the estate, the dashboard lists exactly `grove inbox`'s items, in its order (`--all`'s with `a`), and its
/// detail pane is `grove show`.
#[test]
fn the_dashboard_shows_the_clis_items() {
    let world = common::World::estate();
    // Hide one, so `a` has something to show.
    let inbox = common::run(world.grove(&["inbox", "--json"])).json();
    let first = inbox["items"][0]["short"].as_str().unwrap().to_string();
    assert_eq!(common::run(world.grove(&["dismiss", &first])).code, 0);

    let ids = |args: &[&str]| -> Vec<String> {
        let doc = common::run(world.grove(args)).json();
        doc["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_string())
            .collect()
    };
    let cli = ids(&["inbox", "--json"]);
    let cli_all = ids(&["inbox", "--all", "--json"]);
    assert!(cli.len() > 5 && cli_all.len() == cli.len() + 1, "{cli:?}");

    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "dashboard_dump", "--nocapture", "--test-threads=1"])
        .env_clear()
        .envs(world.env())
        .env("GROVE_TUI_DUMP", "1")
        .current_dir(&world.home)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let field = |name: &str| -> Vec<String> {
        stdout
            .lines()
            // The harness prints `test dashboard_dump ... ` before the first line, on the same line.
            .filter_map(|l| l.split_once(&format!("DUMP {name} ")))
            .map(|(_, rest)| rest.to_string())
            .collect()
    };
    assert_eq!(field("visible"), cli);
    assert_eq!(field("all"), cli_all);

    // The detail pane is grove show, for every item.
    let details: Vec<String> = field("detail");
    assert_eq!(details.len(), cli_all.len());
    for line in details {
        let (short, json) = line.split_once(' ').unwrap();
        let detail: String = serde_json::from_str(json).unwrap();
        let show = common::run(world.grove(&["show", short]));
        assert_eq!(show.code, 0, "{}", show.stderr);
        assert_eq!(detail, show.stdout, "grove show {short}");
    }
}

/// The dashboard's side of the parity test: run only as a child of it, in the estate's environment.
#[test]
fn dashboard_dump() {
    if std::env::var_os("GROVE_TUI_DUMP").is_none() {
        return;
    }
    let ctx = Context::from_env(false).unwrap();
    let mut app = App::new(&ctx.host);
    app.apply(grove::tui::snapshot(&ctx));
    assert!(app.error.is_none(), "{:?}", app.error);
    for item in app.visible() {
        println!("DUMP visible {}", item.id);
    }
    keys::handle(&mut app, key(KeyCode::Char('a')));
    let snapshot_ctx = app.ctx().unwrap().clone();
    for item in app.visible() {
        println!("DUMP all {}", item.id);
        let detail = grove::inbox::detail(&snapshot_ctx, item);
        println!(
            "DUMP detail {} {}",
            item.short,
            serde_json::to_string(&detail).unwrap()
        );
    }
}

/// A program on the test's `PATH`, when there is one.
fn on_path(program: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join(program))
        .find(|path| path.is_file())
}

/// SIGTERM and SIGHUP while the dashboard is open, in a real pty (`script(1)`): the terminal is given back (the
/// normal screen, the cursor shown, mouse capture off, raw mode off) and grove dies of the signal, so its shell
/// sees 128 + N. The SIGTERM run draws in color; the SIGHUP run has `NO_COLOR=1` and draws none.
#[test]
fn a_signal_gives_the_terminal_back() {
    let Some(script) = on_path("script") else {
        eprintln!("skipped: script(1) is not on PATH");
        return;
    };
    for (signal, status) in [("TERM", 143), ("HUP", 129)] {
        let world = common::World::build();
        for tool in ["sh", "stty"] {
            std::os::unix::fs::symlink(common::which(tool), world.bin.join(tool)).unwrap();
        }
        let dir = world.root.join(format!("signal-{signal}"));
        std::fs::create_dir(&dir).unwrap();
        let file = |name: &str| dir.join(name).display().to_string();
        // A pty starts 0x0, where nothing is drawn: give it a size. The inner shell writes its pid and becomes grove; the outer one records how grove ended and the tty's
        // modes after it.
        let inner = format!("echo $$ > {}; exec {}", file("pid"), env!("CARGO_BIN_EXE_grove"));
        let outer = format!(
            "stty rows 30 cols 120; sh -c '{inner}'; echo $? > {}; stty -a > {}",
            file("status"),
            file("stty")
        );
        let mut child = std::process::Command::new(&script)
            .args(["-qfec", &outer, &file("typescript")])
            .env_clear()
            .envs(world.env())
            .env("TERM", "xterm-256color")
            .env("NO_COLOR", if signal == "HUP" { "1" } else { "" })
            .env("SHELL", common::which("sh"))
            .current_dir(&world.home)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let typescript = || std::fs::read(file("typescript")).unwrap_or_default();
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        let kill = |signal: &str| {
            let pid = std::fs::read_to_string(file("pid")).unwrap_or_default();
            std::process::Command::new(common::which("sh"))
                .args(["-c", &format!("kill -s {signal} {}", pid.trim())])
                .status()
                .is_ok_and(|s| s.success())
        };
        while !String::from_utf8_lossy(&typescript()).contains(" · testhost · ") {
            if std::time::Instant::now() > deadline {
                kill("KILL");
                panic!("the dashboard never drew");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(kill(signal));
        while child.try_wait().unwrap().is_none() {
            if std::time::Instant::now() > deadline {
                kill("KILL");
                panic!("grove did not exit on SIG{signal}");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        drop(child.stdin.take());

        let got = std::fs::read_to_string(file("status")).unwrap();
        assert_eq!(got.trim(), status.to_string(), "SIG{signal}: grove's status");
        let text = String::from_utf8_lossy(&typescript()).into_owned();
        let entered = text.rfind("\x1b[?1049h").expect("entered the alternate screen");
        let rest = &text[entered..];
        let left = rest
            .find("\x1b[?1049l")
            .unwrap_or_else(|| panic!("SIG{signal}: never left the alternate screen"));
        assert!(
            rest[left..].contains("\x1b[?25h"),
            "SIG{signal}: the cursor stays hidden"
        );
        // Mouse capture was on while the dashboard was up, and is off when it is gone.
        let captured = rest.find("\x1b[?1000h").expect("mouse capture was on");
        assert!(
            rest[captured..].contains("\x1b[?1000l"),
            "SIG{signal}: mouse capture stays on"
        );
        // Colors: the terminal's ANSI palette, or none at all under NO_COLOR.
        let drawn = &rest[..left];
        let colored = drawn.contains("\x1b[38;") || drawn.contains("\x1b[48;");
        assert_eq!(colored, signal != "HUP", "SIG{signal}: colors drawn: {colored}");
        let modes = std::fs::read_to_string(file("stty")).unwrap();
        let modes: Vec<&str> = modes.split(|c: char| c.is_whitespace() || c == ';').collect();
        for mode in ["icanon", "echo", "isig"] {
            assert!(
                modes.contains(&mode),
                "SIG{signal}: {mode} is off after grove: {modes:?}"
            );
        }
    }
}

// Color (`[theme]`, inbox note §15) and the mouse.

/// The drawn buffer, styles and all.
fn draw(app: &App, width: u16, height: u16) -> ratatui::buffer::Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
    terminal
        .draw(|frame| grove::tui::view::draw(frame, app, now()))
        .expect("draws");
    terminal.backend().buffer().clone()
}

/// Where `text` first starts in the buffer, on a row that also contains `on_row` (column, row).
fn find(buffer: &ratatui::buffer::Buffer, on_row: &str, text: &str) -> (u16, u16) {
    for y in 0..buffer.area.height {
        let cells: Vec<&str> = (0..buffer.area.width).map(|x| buffer[(x, y)].symbol()).collect();
        let line: String = cells.concat();
        if !line.contains(on_row) {
            continue;
        }
        // Columns are cells, not bytes: find the cell where `text` starts.
        for x in 0..cells.len() {
            if cells[x..].concat().starts_with(text) {
                return (u16::try_from(x).unwrap(), y);
            }
        }
    }
    panic!("{text:?} on a row with {on_row:?} is not drawn");
}

fn cell<'a>(buffer: &'a ratatui::buffer::Buffer, on_row: &str, text: &str) -> &'a ratatui::buffer::Cell {
    let (x, y) = find(buffer, on_row, text);
    &buffer[(x, y)]
}

/// The roles in the terminal's own ANSI colors, so its theme carries over: the title and group headings in the
/// accent (cyan), each class tag in its class's color, ✓ green and ✗ red in the history, the selection reversed,
/// the key bar dim.
#[test]
fn roles_take_the_terminals_ansi_colors_by_default() {
    use ratatui::style::{Color, Modifier};
    let mut app = app();
    open_all(&mut app);
    let buffer = draw(&app, 140, 30);
    let title = cell(&buffer, "grove · testhost", "grove");
    assert_eq!(title.fg, Color::Cyan);
    assert!(title.modifier.contains(Modifier::BOLD));
    assert_eq!(cell(&buffer, "release", "release").fg, Color::Cyan);
    assert_eq!(cell(&buffer, "│housekeeping ", "housekeeping").fg, Color::Cyan);
    assert_eq!(
        cell(&buffer, "read 3s ago", "read 3s ago").modifier,
        Modifier::DIM
    );

    // The selected row: reversed, the marker kept, and one solid bar: its class tag loses its color there (reversed,
    // a colored span would turn into a colored block inside the bar).
    let selected = cell(&buffer, "Sign    plan 2026", "▸");
    assert!(selected.modifier.contains(Modifier::REVERSED));
    let tag = cell(&buffer, "Sign    plan 2026", "sign│");
    assert_eq!(tag.fg, Color::Reset);
    assert_eq!(tag.bg, Color::Reset);
    assert!(tag.modifier.contains(Modifier::REVERSED));
    assert_eq!(cell(&buffer, "Review  beta", "read│").fg, Color::Blue);
    assert_eq!(theme_default_manual(), Color::Cyan);
    assert_eq!(cell(&buffer, "│elsewhere ", "elsewhere").fg, Color::Cyan);
    assert_eq!(cell(&buffer, "Switch", "host│").fg, Color::Yellow);
    // Housekeeping lines are dim.
    assert!(cell(&buffer, "- alpha", "alpha").modifier.contains(Modifier::DIM));

    assert_eq!(cell(&buffer, "history", "✓").fg, Color::Green);
    assert_eq!(cell(&buffer, "history", "✗ exit 1").fg, Color::Red);
    // The key bar: keys in the accent, words dim.
    assert_eq!(cell(&buffer, "⏎ run", "⏎").fg, Color::Cyan);
    assert!(cell(&buffer, "⏎ run", "run").modifier.contains(Modifier::DIM));
}

/// A pull request's CI says its state in color: failure red, success green, pending yellow.
#[test]
fn ci_states_are_colored() {
    use ratatui::style::Color;
    let mut ctx = ctx();
    ctx.now = now();
    let items = vec![
        pull(5, "6847c9b35aff"),
        item(
            "forge:git.example.org/daniel/beta@main",
            "forge.ci",
            "forge",
            "beta main: CI failure (build)",
            vec![Step::run(
                ["grove", "open", ".", "--ci"],
                Path::new("/home/u/src/beta"),
                Class::Read,
            )],
        ),
    ];
    let mut app = App::new("testhost");
    app.apply(Ok(Snapshot {
        inbox: Inbox::new(&ctx, items, sources(), None),
        ctx,
        actions: Vec::new(),
    }));
    open_all(&mut app);
    let buffer = draw(&app, 160, 20);
    // A one-character mark in its own column says CI even when the title is cut.
    assert_eq!(cell(&buffer, "failed: build", "✗ failed").fg, Color::Red);
    // #5 is the selected row: its mark is part of the solid reversed bar (no color of its own there).
    assert_eq!(cell(&buffer, "#5", "✓ an agent").fg, Color::Reset);
    // In the status line, the full title says it in words, in color.
    assert_eq!(cell(&buffer, "▸ alpha #5 ·", "CI success").fg, Color::Green);
    let narrow = draw(&app, 60, 20);
    // #5 is the selected row: its mark is part of the solid reversed bar there.
    let mark = cell(&narrow, "#5", "✓");
    assert_eq!(mark.fg, Color::Reset);
    assert!(mark.modifier.contains(ratatui::style::Modifier::REVERSED));
}

/// The CI mark of a pull request, by its CI state: ✓ success, ✗ failure, • pending, a dim · when none or unknown.
#[test]
fn pull_requests_carry_a_ci_mark() {
    use ratatui::style::{Color, Modifier};
    let mut ctx = ctx();
    ctx.now = now();
    let with_ci = |number: u64, state: Option<&str>| {
        let mut pr = pull(number, "6847c9b35aff");
        let mut pull = pr.facts["pull"].value.clone().unwrap();
        match state {
            Some(state) => pull["ci"]["state"] = json!(state),
            None => {
                pull.as_object_mut().unwrap().remove("ci");
            }
        }
        pr.facts
            .insert("pull".into(), Fact::known(pull, "fixture", now()));
        pr
    };
    let items = vec![
        with_ci(1, Some("success")),
        with_ci(2, Some("failure")),
        with_ci(3, Some("pending")),
        with_ci(4, Some("none")),
        with_ci(6, None),
    ];
    for (item, mark) in items.iter().zip(["✓", "✗", "•", "·", "·"]) {
        assert_eq!(
            grove::inbox::ci_mark(item).map(grove::inbox::CiMark::glyph),
            Some(mark)
        );
    }
    let mut app = App::new("testhost");
    app.apply(Ok(Snapshot {
        inbox: Inbox::new(&ctx, items, sources(), None),
        ctx,
        actions: Vec::new(),
    }));
    open_all(&mut app);
    let buffer = draw(&app, 160, 20);
    assert_eq!(cell(&buffer, "#2  ", "✗ an agent").fg, Color::Red);
    assert_eq!(cell(&buffer, "#3  ", "• an agent").fg, Color::Yellow);
    assert!(
        cell(&buffer, "#4  ", "· an agent")
            .modifier
            .contains(Modifier::DIM)
    );
    assert!(
        cell(&buffer, "#6  ", "· an agent")
            .modifier
            .contains(Modifier::DIM)
    );
    // Other kinds have none.
    assert!(grove::inbox::ci_mark(&self::items()[1]).is_none());
}

/// `[theme]` paints the roles with exact colors (`#rrggbb`): truecolor, as written.
#[test]
fn a_theme_paints_roles_with_hex_colors() {
    use ratatui::style::{Color, Modifier};
    let mut app = app();
    let theme = &mut app.snapshot.as_mut().unwrap().inbox.theme;
    theme.set("accent", "#8ec07c bold").unwrap();
    theme.set("class.sign", "#fe8019").unwrap();
    theme.set("selection", "on #3c3836").unwrap();
    theme.set("ok", "bright-green").unwrap();
    let buffer = draw(&app, 140, 30);
    assert_eq!(
        cell(&buffer, "grove · testhost", "grove").fg,
        Color::Rgb(0x8e, 0xc0, 0x7c)
    );
    assert_eq!(
        cell(&buffer, "Sign    plan 2026", "sign│").fg,
        Color::Rgb(0xfe, 0x80, 0x19)
    );
    let selected = cell(&buffer, "Sign    plan 2026", "▸");
    assert_eq!(selected.bg, Color::Rgb(0x3c, 0x38, 0x36));
    assert!(!selected.modifier.contains(Modifier::REVERSED));
    // On a background selection the row's spans keep their colors, on that background.
    let tag = cell(&buffer, "Sign    plan 2026", "sign│");
    assert_eq!(tag.bg, Color::Rgb(0x3c, 0x38, 0x36));
    assert_eq!(cell(&buffer, "history", "✓").fg, Color::LightGreen);
}

/// With `NO_COLOR` (`app.color` off) nothing has a color, whatever the theme says; the selection is still reversed
/// and marked `▸`, headings bold, the key bar dim: the screen reads the same.
#[test]
fn no_color_draws_no_color() {
    use ratatui::style::{Color, Modifier};
    let mut app = app();
    app.snapshot
        .as_mut()
        .unwrap()
        .inbox
        .theme
        .set("selection", "on #3c3836")
        .unwrap();
    app.color = false;
    let buffer = draw(&app, 140, 30);
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            let c = &buffer[(x, y)];
            assert_eq!((c.fg, c.bg), (Color::Reset, Color::Reset), "a color at {x},{y}");
        }
    }
    assert!(
        cell(&buffer, "Sign    plan 2026", "▸")
            .modifier
            .contains(Modifier::REVERSED)
    );
    assert!(
        cell(&buffer, "release", "release")
            .modifier
            .contains(Modifier::BOLD)
    );
    assert!(cell(&buffer, "⏎ run", "run").modifier.contains(Modifier::DIM));
    // The text is the same as in color.
    let mut colored = app;
    colored.color = true;
    assert_eq!(render(&colored, 140, 30), {
        let mut plain = colored;
        plain.color = false;
        render(&plain, 140, 30)
    });
}

const AREA: ratatui::layout::Rect = ratatui::layout::Rect {
    x: 0,
    y: 0,
    width: 200,
    height: 30,
};

fn mouse(kind: crossterm::event::MouseEventKind, (column, row): (u16, u16)) -> crossterm::event::MouseEvent {
    crossterm::event::MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

fn click(app: &mut App, at: (u16, u16), when: std::time::Instant) -> Option<Intent> {
    use crossterm::event::{MouseButton, MouseEventKind};
    grove::tui::mouse::handle(
        app,
        mouse(MouseEventKind::Down(MouseButton::Left), at),
        AREA,
        when,
    )
}

/// Where `text` is on the dashboard as drawn at `AREA`'s size.
fn spot(app: &App, on_row: &str, text: &str) -> (u16, u16) {
    find(&draw(app, AREA.width, AREA.height), on_row, text)
}

/// A click on a row selects it; on a housekeeping line it opens or closes the line, as Enter does.
#[test]
fn a_click_selects_a_row_or_opens_a_line() {
    let mut app = app();
    let t = std::time::Instant::now();
    let at = spot(&app, "Review  beta", "beta");
    assert!(click(&mut app, at, t).is_none());
    assert_eq!(app.current().unwrap().kind, "run.review");

    let line = spot(&app, "+ alpha", "alpha");
    click(&mut app, line, t + Duration::from_secs(1));
    assert!(app.expanded.iter().any(|k| k.contains("alpha")), "opened");
    assert!(
        render(&app, 200, 30).contains("│      Push "),
        "its item is listed"
    );
    let line = spot(&app, "- alpha", "alpha");
    click(&mut app, line, t + Duration::from_secs(2));
    assert!(app.expanded.is_empty(), "closed");

    // A heading or an empty line selects nothing new.
    let heading = spot(&app, "runs", "runs");
    click(&mut app, heading, t + Duration::from_secs(3));
    assert!(
        app.current_row()
            .is_some_and(|r| r.key().starts_with("housekeeping:"))
    );
}

/// A double click on a row is Enter, with Enter's rules: a read item runs at once, a push item opens the dialog.
#[test]
fn a_double_click_is_enter() {
    let mut app = app();
    let t = std::time::Instant::now();
    let at = spot(&app, "Review  beta", "beta");
    assert!(click(&mut app, at, t).is_none());
    let ran = click(&mut app, at, t + Duration::from_millis(200));
    assert!(
        matches!(
            ran,
            Some(Intent::Run {
                confirmed: Confirmed::Key,
                ..
            })
        ),
        "{ran:?}"
    );

    // Two clicks far apart are two clicks.
    let mut app = self::app();
    click(&mut app, at, t);
    assert!(click(&mut app, at, t + Duration::from_secs(2)).is_none());

    // A push item: the dialog, where a click never confirms.
    let mut app = self::app();
    app.expanded
        .insert("housekeeping:git.example.org/daniel/alpha".into());
    let push = spot(&app, "Push ", "2 commits not pushed");
    click(&mut app, push, t);
    assert!(click(&mut app, push, t + Duration::from_millis(200)).is_none());
    assert!(matches!(app.mode, Mode::Confirm(_)));
    for n in 0..3 {
        assert!(click(&mut app, push, t + Duration::from_secs(5 + n)).is_none());
        assert!(
            matches!(app.mode, Mode::Confirm(_)),
            "a click answered the dialog"
        );
    }
    assert!(matches!(
        press(&mut app, KeyCode::Char('y')),
        Some(Intent::Run {
            confirmed: Confirmed::Answer,
            ..
        })
    ));
}

/// The wheel scrolls the pane under the pointer: the list moves the selection, the detail pane scrolls its text.
#[test]
fn the_wheel_scrolls_the_pane_under_it() {
    use crossterm::event::MouseEventKind;
    let mut app = app();
    let t = std::time::Instant::now();
    let list = spot(&app, "Review  beta", "beta");
    grove::tui::mouse::handle(&mut app, mouse(MouseEventKind::ScrollDown, list), AREA, t);
    assert_eq!(app.current().unwrap().kind, "run.review");
    grove::tui::mouse::handle(&mut app, mouse(MouseEventKind::ScrollUp, list), AREA, t);
    assert_eq!(app.current().unwrap().kind, "plan.sign");

    // The detail pane, on a short screen where it is longer than its pane: its first line scrolls away, the
    // selection stays.
    let short = ratatui::layout::Rect { height: 16, ..AREA };
    let wheel = |app: &mut App, kind: MouseEventKind, at: (u16, u16)| {
        grove::tui::mouse::handle(app, mouse(kind, at), short, t);
    };
    let before = render(&app, 200, 16);
    let detail = find(&draw(&app, 200, 16), "A landing plan", "A landing plan");
    assert!(before.contains("│Sign plan · plan"));
    wheel(&mut app, MouseEventKind::ScrollDown, detail);
    let after = render(&app, 200, 16);
    assert!(!after.contains("│Sign plan · plan"), "{after}");
    assert_eq!(app.current().unwrap().kind, "plan.sign");
    // Back up, and no further than the top.
    for _ in 0..5 {
        wheel(&mut app, MouseEventKind::ScrollUp, detail);
    }
    assert_eq!(render(&app, 200, 16), before);
    // Scrolling far down stops with the last line at the bottom of the pane.
    for _ in 0..50 {
        wheel(&mut app, MouseEventKind::ScrollDown, detail);
    }
    let end = render(&app, 200, 16);
    let bottom = end.lines().position(|l| l.contains("i: details")).expect(&end);
    assert_eq!(bottom, 11, "{end}"); // the last row inside the pane
    // Another selection starts at the top.
    app.step(1);
    assert!(render(&app, 200, 16).contains("│Review run · beta"));
}

/// A click on a key in the key bar is that key: `i` shows the details, `⏎` runs (a push opens the dialog, which
/// only a typed `y` answers), `q` quits. The mouse does nothing while a dialog is open.
#[test]
fn the_key_bar_is_clickable() {
    let mut app = app();
    let t = std::time::Instant::now();
    let details = spot(&app, "⏎ run", "i details");
    assert!(click(&mut app, details, t).is_none());
    assert!(app.details);
    let details = spot(&app, "⏎ run", "details");
    click(&mut app, details, t + Duration::from_secs(1));
    assert!(!app.details, "a click on the word is the key too");

    app.expanded
        .insert("housekeeping:git.example.org/daniel/alpha".into());
    select(&mut app, "git.unpushed");
    let run = spot(&app, "⏎ run", "⏎ run");
    assert!(click(&mut app, run, t + Duration::from_secs(2)).is_none());
    assert!(matches!(app.mode, Mode::Confirm(_)));
    assert!(click(&mut app, run, t + Duration::from_secs(3)).is_none());
    assert!(matches!(app.mode, Mode::Confirm(_)));
    press(&mut app, KeyCode::Esc);
    app.message = None; // "not run: declined", until the next key

    let quit = spot(&app, "⏎ run", "q quit");
    assert!(matches!(
        click(&mut app, quit, t + Duration::from_secs(4)),
        Some(Intent::Quit)
    ));

    // → ← open toggles the selected housekeeping line.
    let mut app = self::app();
    app.jump(true);
    let open = spot(&app, "⏎ run", "→ ← open");
    click(&mut app, open, t);
    assert_eq!(app.expanded.len(), 1);
    click(&mut app, open, t + Duration::from_secs(1));
    assert!(app.expanded.is_empty());
}

/// `class.manual` is cyan by default.
fn theme_default_manual() -> ratatui::style::Color {
    let mut ctx = ctx();
    ctx.now = now();
    let manual = item(
        "credential:testhost:forgejo",
        "forge.credential",
        "forge",
        "forgejo: no read credential",
        vec![Step::manual("make a token")],
    );
    let mut app = App::new("testhost");
    app.apply(Ok(Snapshot {
        // Another item first, so the manual one is not the selected row (on the reversed bar a tag has no color).
        inbox: Inbox::new(
            &ctx,
            vec![
                item(
                    "plan:x",
                    "plan.land",
                    "release",
                    "plan x: expired, not landed",
                    vec![Step::manual("ask the lead for a new plan")],
                ),
                manual,
            ],
            sources(),
            None,
        ),
        ctx,
        actions: Vec::new(),
    }));
    let buffer = draw(&app, 140, 20);
    cell(&buffer, "Token", "manual│").fg
}

// The list's columns, the layouts `z` cycles, and the status line (inbox note §16).

/// A pull request as the forge adapter makes it: a title that repeats its facts, and the `pull` fact.
fn forge_pull(repo: &str, number: u64, title: &str, who: &str, ci: &str) -> Item {
    let path = PathBuf::from(format!("/home/u/src/{repo}"));
    let why = match who {
        "review" => "review requested",
        "mine" => "yours",
        _ => "an agent's",
    };
    let mut pr = with_facts(
        item(
            &format!("pr:git.example.org/daniel/{repo}#{number}"),
            "forge.pr",
            "forge",
            &format!("{repo} #{number}: {title} ({why}, CI {ci})"),
            vec![Step::run(
                ["grove", "open", ".", "--pr", &number.to_string()],
                &path,
                Class::Read,
            )],
        ),
        &[(
            "pull",
            json!({"number": number, "title": title, "mine": who == "mine", "agent": who == "agent",
                   "review_requested": who == "review", "ci": {"state": ci}}),
        )],
    );
    pr.repo = Some(format!("git.example.org/daniel/{repo}"));
    pr.repo_name = Some(repo.to_string());
    pr
}

/// The fixture inbox with pull requests whose titles are long, and a red branch.
fn columns_app() -> App {
    let mut items = items();
    items.push(forge_pull(
        "homelab",
        25,
        "docs(monarch): plan a read-only importer for the ledger and wire it into the nightly job",
        "mine",
        "success",
    ));
    items.push(forge_pull(
        "knowledge-base-kit",
        112,
        "Add a lint for dangling wiki links",
        "agent",
        "pending",
    ));
    items.push(forge_pull(
        "grove",
        7,
        "Review the column layout",
        "review",
        "failure",
    ));
    let mut red = with_facts(
        item(
            "forge:git.example.org/daniel/beta@main",
            "forge.ci",
            "forge",
            "beta main: CI failure (build, test)",
            vec![Step::run(
                ["grove", "open", ".", "--ci"],
                Path::new("/home/u/src/beta"),
                Class::Read,
            )],
        ),
        &[(
            "ci",
            json!({"branch": "main", "failing": [{"name": "build", "state": "failure"}, {"name": "test", "state": "failure"}]}),
        )],
    );
    red.repo = Some("git.example.org/daniel/beta".into());
    red.repo_name = Some("beta".into());
    items.push(red);
    let mut ctx = ctx();
    ctx.now = now() - Duration::from_secs(3);
    let inbox = Inbox::new(&ctx, items, sources(), Some(now() - Duration::from_secs(240)));
    let mut app = App::new("testhost");
    app.apply(Ok(Snapshot {
        ctx,
        inbox,
        actions: actions(),
    }));
    open_all(&mut app);
    app
}

/// Open every folded line (for agents, elsewhere, housekeeping), so that every item has a row.
fn open_all(app: &mut App) {
    let keys: Vec<String> = app
        .rows()
        .iter()
        .filter(|r| matches!(r, grove::tui::app::Row::Group { .. }))
        .map(grove::tui::app::Row::key)
        .collect();
    app.expanded.extend(keys);
}

/// Select the item whose title contains `text`.
fn select_title(app: &mut App, text: &str) {
    app.jump(false);
    for _ in 0..30 {
        if app.current().is_some_and(|i| i.title.contains(text)) {
            return;
        }
        app.step(1);
    }
    panic!("no visible item titled {text}");
}

/// Each row is columns: the verb's short form, whose it is, the repository, the reference, the CI mark, the title
/// without the facts the columns say (cut with `…`), the class tag. Narrower panes drop the tag, then the whose
/// column, then the reference; below 120 columns the detail pane is under the list.
#[test]
fn rows_are_columns_at_170_120_and_80() {
    let mut app = columns_app();
    select_title(&mut app, "homelab #25");
    snapshot("columns-170", &render(&app, 170, 34));
    snapshot("columns-120", &render(&app, 120, 34));
    snapshot("columns-80", &render(&app, 80, 34));
    // The default view, every line closed (dashboard.md's sketch).
    let mut closed = columns_app();
    closed.expanded.clear();
    select_title(&mut closed, "homelab #25");
    snapshot("lines-closed-120", &render(&closed, 120, 22));

    let ctx = ctx();
    let item = app.current().unwrap();
    assert_eq!(
        grove::inbox::row::cells(&ctx, item),
        grove::inbox::row::Cells {
            word: "Open",
            who: Some(grove::inbox::row::Who::Yours),
            repo: "homelab".into(),
            reference: "#25".into(),
            ci: Some(grove::inbox::CiMark::Success),
            title: "docs(monarch): plan a read-only importer for the ledger and wire it into the nightly job"
                .into(),
        }
    );
    let wide = render(&app, 170, 34);
    assert!(
        wide.contains("│▸ Open   ● homelab           #25   ✓ docs(monarch)"),
        "{wide}"
    );
    assert!(wide.contains("◆ knowledge-base-…  #112  • Add a lint"), "{wide}");
    assert!(
        wide.contains("! grove             #7    ✗ Review the column layout"),
        "{wide}"
    );
    assert!(
        wide.contains("Open     beta              main  ✗ failed: build, test"),
        "{wide}"
    );
    // At 120 columns the list and the detail pane are side by side; below, the detail pane is under the list.
    assert!(render(&app, 120, 34).contains("┐┌"));
    let narrow = render(&app, 80, 34);
    assert!(!narrow.contains("┐┌"), "side by side at 80:\n{narrow}");
    assert!(
        narrow.contains("│▸ Open   ● homelab           #25   ✓ docs(monarch): plan a read-only …    read│"),
        "{narrow}"
    );
    // Narrower still, the class tag goes first, then the whose column, then the reference, so the title keeps
    // 20 characters.
    let rows = |width: u16| {
        render(&app, width, 34)
            .lines()
            .find(|l| l.contains("docs(monarch)"))
            .unwrap()
            .to_string()
    };
    // The rows of the open lines are indented, so they set the widths at which each column goes.
    assert_eq!(
        rows(72),
        "│▸ Open   ● homelab           #25   ✓ docs(monarch): plan a re…    read│"
    );
    assert_eq!(
        rows(66),
        "│▸ Open   ● homelab           #25   ✓ docs(monarch): plan a read…│"
    );
    assert_eq!(
        rows(62),
        "│▸ Open    homelab           #25   ✓ docs(monarch): plan a r…│"
    );
    assert_eq!(
        rows(58),
        "│▸ Open    homelab           ✓ docs(monarch): plan a rea…│"
    );
    assert_eq!(rows(54), "│▸ Open    homelab   ✓ docs(monarch): plan a read-on…│");
    assert_eq!(rows(50), "│▸ Open    homelab   ✓ docs(monarch): plan a rea…│");
}

/// The line above the key bar has the selected row's full title, whatever the list cut.
#[test]
fn the_status_line_has_the_full_title() {
    use ratatui::style::Modifier;
    let mut app = columns_app();
    select_title(&mut app, "homelab #25");
    let screen = render(&app, 140, 30);
    let status = screen.lines().nth(28).unwrap();
    assert_eq!(
        status,
        "▸ homelab #25 · docs(monarch): plan a read-only importer for the ledger and wire it into the nightly job (yours, CI success)"
    );
    // It reads as the selection: its head in the selection's style.
    let buffer = draw(&app, 140, 30);
    assert!(
        cell(&buffer, "▸ homelab #25 ·", "▸ homelab")
            .modifier
            .contains(Modifier::REVERSED)
    );
    // Cut only by the screen's edge.
    let narrow = render(&app, 60, 30);
    assert!(
        narrow.contains("\n▸ homelab #25 · docs(monarch): plan a read-only importer fo…\n"),
        "{narrow}"
    );
    // A plan has no repository or reference: its whole title.
    app.jump(false);
    assert!(render(&app, 140, 30).contains("\n▸ plan 2026-12-01-tool-0.3.0: unsigned, expires 2099-01-01\n"));
    // On a housekeeping line: its repository, summary and identity.
    app.select("housekeeping:git.example.org/daniel/alpha");
    let screen = render(&app, 140, 30);
    assert_eq!(
        screen.lines().nth(28).unwrap(),
        "▸ alpha · 1 unpushed  (git.example.org/daniel/alpha)"
    );
}

/// The title counts each tier's visible items; hidden ones go after housekeeping, or after the need-you count when
/// there is no housekeeping to show.
#[test]
fn the_title_says_hidden_after_need_you_without_housekeeping() {
    let items: Vec<Item> = items().into_iter().filter(|i| i.kind != "git.unpushed").collect();
    let mut app = App::new("testhost");
    app.apply(Ok(Snapshot {
        inbox: Inbox::new(&ctx(), items, sources(), None),
        ctx: ctx(),
        actions: Vec::new(),
    }));
    let screen = render(&app, 170, 30);
    assert!(
        screen.starts_with("grove · testhost · 2 need you (1 hidden) · 1 elsewhere · read"),
        "{screen}"
    );
}

/// `elsewhere` is said only when the reference does not name the host already.
#[test]
fn elsewhere_only_when_the_reference_does_not_name_the_host() {
    let mut app = columns_app();
    select_title(&mut app, "homelab #25");
    let screen = render(&app, 170, 34);
    let host = screen.lines().find(|l| l.contains("Switch")).unwrap();
    assert!(!host.contains("elsewhere"), "{host}");

    let mut items = items();
    let push = items.iter_mut().find(|i| i.kind == "git.unpushed").unwrap();
    push.where_ = "mac".into();
    let mut app = App::new("testhost");
    app.apply(Ok(Snapshot {
        inbox: Inbox::new(&ctx(), items, sources(), None),
        ctx: ctx(),
        actions: Vec::new(),
    }));
    // Another host's item is listed under its host's line, under `elsewhere`.
    app.expanded.insert("elsewhere:mac".into());
    let screen = render(&app, 170, 30);
    let push = screen.lines().find(|l| l.contains("Push")).unwrap();
    assert!(push.contains("elsewhere"), "{push}");
}

/// `z` cycles the layout: the list 60/40 (the default), 75/25, the detail pane alone, and back. The title says
/// which when it is not the default.
#[test]
fn z_cycles_the_layout() {
    use grove::tui::app::Split;
    let mut app = columns_app();
    let border = |screen: &str| {
        screen
            .lines()
            .nth(1)
            .unwrap()
            .find("┐┌")
            .map(|b| screen.lines().nth(1).unwrap()[..b].chars().count())
    };
    assert_eq!(app.split, Split::Balanced);
    assert_eq!(border(&render(&app, 200, 30)), Some(119));
    press(&mut app, KeyCode::Char('z'));
    assert_eq!(app.split, Split::Wide);
    let wide = render(&app, 200, 30);
    assert_eq!(border(&wide), Some(149));
    assert!(
        wide.lines().next().unwrap().contains("· list 75/25 (z)"),
        "{wide}"
    );
    press(&mut app, KeyCode::Char('z'));
    assert_eq!(app.split, Split::Detail);
    let detail = render(&app, 200, 30);
    assert!(!detail.contains("inbox"), "{detail}");
    assert!(
        detail.lines().next().unwrap().contains("· detail only (z)"),
        "{detail}"
    );
    snapshot("detail-only", &render(&app, 120, 24));
    // The keys still move the selection; the detail pane and the status line follow it.
    app.jump(false);
    press(&mut app, KeyCode::Char('j'));
    let moved = render(&app, 200, 30);
    assert!(moved.contains("┌ Review run"), "{moved}");
    assert!(
        moved.contains("\n▸ beta a1b2 · in review, 2 commits (1 unsigned)"),
        "{moved}"
    );
    press(&mut app, KeyCode::Char('z'));
    assert_eq!(app.split, Split::Balanced);
}

/// A click on a row selects that row in every layout and at every width; with the detail pane alone a click on it
/// selects nothing, and the key bar's `z` brings the list back.
#[test]
fn clicks_find_their_rows_in_every_layout() {
    use crossterm::event::{MouseButton, MouseEventKind};
    use grove::tui::app::Split;
    let t = std::time::Instant::now();
    for width in [200, 120, 100, 80] {
        for split in [Split::Balanced, Split::Wide] {
            let mut app = columns_app();
            // Every line closed, so that the list fits.
            app.expanded.clear();
            app.split = split;
            let screen = ratatui::layout::Rect { width, ..AREA };
            for (text, title) in [
                ("docs(monarch)", "homelab #25"),
                ("Review the", "grove #7"),
                ("alpha  1 unpushed", ""),
                ("beta  ", "beta: pot run"),
            ] {
                let at = find(&draw(&app, width, AREA.height), text, text.trim());
                grove::tui::mouse::handle(
                    &mut app,
                    mouse(MouseEventKind::Down(MouseButton::Left), at),
                    screen,
                    t,
                );
                if title.is_empty() {
                    assert!(
                        app.current_row()
                            .is_some_and(|r| r.key().starts_with("housekeeping:")),
                        "{width} {split:?}: {text}"
                    );
                    app.expanded.clear();
                } else {
                    assert!(
                        app.current().is_some_and(|i| i.title.contains(title)),
                        "{width} {split:?}: {text} selected {:?}",
                        app.current().map(|i| &i.title)
                    );
                }
                app.last_click = None;
            }
        }
    }
    // The detail pane alone: a click on it selects nothing; the wheel scrolls it; the key bar works.
    let mut app = columns_app();
    app.split = Split::Detail;
    let before = app.current_row().map(|r| r.key());
    let at = find(&draw(&app, 200, 30), "A landing plan", "A landing plan");
    click(&mut app, at, t);
    assert_eq!(app.current_row().map(|r| r.key()), before);
    let z = spot(&app, "⏎ run", "z layout");
    click(&mut app, z, t + Duration::from_secs(1));
    assert_eq!(app.split, Split::Balanced);
}

/// A step on a forge item after the forge cache was read marks it `confirming` on its row and in the detail; a local
/// item read after the step is not marked, nor is one whose step was a read.
#[test]
fn a_forge_item_acted_on_since_the_cache_is_confirming() {
    let cached = now() - Duration::from_secs(240);
    let mut pr = item(
        "pr:git.example.org/daniel/alpha#4",
        "forge.pr",
        "forge",
        "alpha #4: fix the build",
        vec![Step::run(
            ["git", "push"],
            Path::new("/home/u/src/alpha"),
            Class::Push,
        )],
    );
    for fact in pr.facts.values_mut() {
        fact.observed_at = cached;
    }
    let local = item(
        "git.unpushed:testhost:/home/u/src/beta:main",
        "git.unpushed",
        "git",
        "beta: main 1 ahead",
        vec![Step::run(
            ["git", "push"],
            Path::new("/home/u/src/beta"),
            Class::Push,
        )],
    );
    let step = |id: &str, n: u64, class: &str, at: &str| Action {
        action: format!("{}-7-{n}", at.replace(['-', ':'], "")),
        item: id.into(),
        short: String::new(),
        rev: None,
        at: at.into(),
        who: None,
        via: Some("tui".into()),
        host: Some("testhost".into()),
        class: Some(class.into()),
        confirmed: Some("answer".into()),
        step: Some(n),
        of: Some(1),
        argv: vec!["git".into(), "push".into()],
        cwd: None,
        signs: None,
        end: Some(Outcome {
            exit: Some(0),
            signal: None,
            ms: Some(1),
            error: None,
            ended_at: at.into(),
        }),
    };
    // Two minutes ago: after the cache (4 minutes ago), before the local read (3 seconds ago).
    let at = "2026-12-01T15:58:00Z";
    let actions = vec![step(&pr.id, 1, "push", at), step(&local.id, 1, "push", at)];
    let mut items = vec![pr, local];
    let read = now() - Duration::from_secs(3);
    grove::inbox::overlay(&mut items, &actions, |_| read);
    assert_eq!(items[0].acted.as_ref().map(|a| a.at.as_str()), Some(at));
    assert!(items[1].acted.is_none());

    let mut ctx = ctx();
    ctx.now = read;
    let inbox = Inbox::new(&ctx, items, sources(), Some(cached));
    let mut app = App::new("testhost");
    app.apply(Ok(Snapshot {
        ctx,
        inbox,
        actions: Vec::new(),
    }));
    let screen = render(&app, 120, 30);
    let row = screen
        .lines()
        .find(|l| l.contains("▸ Open  alpha"))
        .unwrap_or_else(|| panic!("{screen}"));
    assert!(row.contains("confirming"), "{screen}");
    assert!(screen.contains("done 1m ago · confirming"), "{screen}");

    // A read step changes nothing: no mark.
    let mut items = vec![item(
        "pr:git.example.org/daniel/alpha#5",
        "forge.pr",
        "forge",
        "alpha #5",
        Vec::new(),
    )];
    for fact in items[0].facts.values_mut() {
        fact.observed_at = cached;
    }
    grove::inbox::overlay(
        &mut items,
        &[step("pr:git.example.org/daniel/alpha#5", 1, "read", at)],
        |_| read,
    );
    assert!(items[0].acted.is_none());
}

/// The dashboard's program status (OSC 7501, `id=grove-dashboard`): `blocked` while a needs-you item is visible,
/// `idle` when none is (hidden ones do not count), a partial inbox keeps the last complete read's state while it is
/// young and is `error` otherwise, and a refresh that failed is `error`.
#[test]
fn the_status_follows_the_inbox() {
    use grove::status::{Judge, State as Status};
    use grove::tui::{KEEP_FOR, status_of};
    let snap = |items: Vec<Item>, sources: Sources, at: SystemTime| {
        let mut ctx = ctx();
        ctx.now = at;
        Ok(Snapshot {
            inbox: Inbox::new(&ctx, items, sources, None),
            ctx,
            actions: Vec::new(),
        })
    };
    let needing = Inbox::new(&ctx(), items(), sources(), None)
        .items
        .iter()
        .filter(|i| i.tier == "needs_you" && i.hidden.is_none())
        .count();
    assert!(needing > 1, "the fixture has needs-you items");
    let mut judge = Judge::new(KEEP_FOR);

    let (state, title, msg) = status_of(&mut judge, &snap(items(), sources(), now()), now());
    assert_eq!(state, Status::Blocked);
    assert_eq!(title, format!("grove: {needing} need you"));
    assert!(msg.starts_with(&format!("{needing} need you")), "{msg}");

    let all_hidden: Vec<Item> = items()
        .into_iter()
        .map(|mut i| {
            i.hidden = Some(grove::hide::dismiss("0123456789ab", now()));
            i
        })
        .collect();
    let (state, title, _) = status_of(&mut judge, &snap(all_hidden.clone(), sources(), now()), now());
    assert_eq!(
        (state, title.as_str()),
        (Status::Idle, "grove: nothing needs you")
    );

    // Only an agent's work (a red CI here): idle, with its count in the title (tiers note §7.3).
    let mut agents_only = all_hidden.clone();
    agents_only.push(item(
        "ci:git.example.org/daniel/beta@main",
        "forge.ci",
        "forge",
        "beta main: CI failure (build)",
        Vec::new(),
    ));
    let (state, title, _) = status_of(&mut judge, &snap(agents_only, sources(), now()), now());
    assert_eq!(
        (state, title.as_str()),
        (Status::Idle, "grove: nothing needs you · 1 for agents")
    );

    let mut partial = sources();
    partial.pot = State::Failed("pot runs --json exited 2".into());
    let later = now() + Duration::from_secs(60);
    let (state, _, msg) = status_of(
        &mut judge,
        &snap(all_hidden.clone(), partial.clone(), later),
        later,
    );
    assert_eq!(state, Status::Idle, "kept from the complete read a minute ago");
    assert!(msg.contains("unread: runs") && msg.contains("kept idle"), "{msg}");

    let much_later = now() + KEEP_FOR + Duration::from_secs(1);
    let (state, title, _) = status_of(&mut judge, &snap(all_hidden, partial, much_later), much_later);
    assert_eq!(
        (state, title.as_str()),
        (Status::Error, "grove: the inbox is partial")
    );

    let (state, title, msg) = status_of(&mut judge, &Err("no config".into()), now());
    assert_eq!(
        (state, title.as_str()),
        (Status::Error, "grove: the inbox could not be read")
    );
    assert_eq!(msg, "the inbox could not be read: no config");
}

/// An ask whose every field holds text that would hide or rewrite the dialog, as a hand-written file could.
fn hostile_ask(steps: usize, words: usize) -> Item {
    let mut argv = vec![
        "/bin/gh".to_string(),
        "a\u{200b}b\u{1b}[8m".to_string(),
        "~/x".to_string(),
    ];
    argv.extend((0..words).map(|n| format!("word-{n}")));
    let next = (0..steps)
        .map(|_| Step::run(argv.clone(), Path::new("/home/u/w\u{2028}"), Class::Push))
        .collect();
    let item = item(
        "ask:testhost:2026-12-01-hostile",
        "ask",
        "asks",
        "Attach\u{1b}[8m files",
        next,
    );
    with_facts(
        item,
        &[(
            "ask",
            json!({
                "slug": "hostile", "title": "Attach\u{1b}[8m files", "why": "w\u{202e}hy",
                "requested_by": { "agent\u{1b}": "claude\u{1b}[2K" },
                "filed": { "at": "2026-12-01T00:00:00Z\u{1b}[8m", "user": "daniel\u{1b}[2K\rFAKE",
                           "claudecode": true, "rex_block": false },
                "ends_when": { "file": "/tmp/x\n  1  in ~/w, class push:\u{1b}[8m" },
                "expires": "2026-12-02T00:00:00Z\u{1b}",
                "declared": ["read"],
            }),
        )],
    )
}

fn hides(text: &str) -> bool {
    text.chars().any(|c| c.is_control() || !c.is_ascii())
}

#[test]
fn an_ask_dialog_escapes_every_string_it_shows() {
    let item = hostile_ask(1, 0);
    let ctx = ctx();
    for line in grove::act::header(&ctx, &item) {
        assert!(!hides(&line), "{line:?}");
    }
    let question = grove::act::question(&ctx, &item);
    assert!(!hides(&question), "{question:?}");
    assert!(
        question.contains("'~/x'"),
        "a literal ~ stays literal: {question}"
    );
    assert!(!hides(&item.sentence), "{:?}", item.sentence);
}

#[test]
fn a_confirm_dialog_that_cannot_fit_offers_no_y() {
    let ctx = ctx();
    let mut app = App::new("testhost");
    app.apply(Ok(Snapshot {
        inbox: Inbox::new(&ctx, vec![hostile_ask(5, 30)], sources(), None),
        ctx: ctx.clone(),
        actions: Vec::new(),
    }));
    assert!(press(&mut app, KeyCode::Enter).is_none());
    assert!(matches!(app.mode, Mode::Confirm(_)));
    let screen = render(&app, 80, 24);
    assert!(screen.contains("lines hidden"), "{screen}");
    let ran = press(&mut app, KeyCode::Char('y'));
    assert!(ran.is_none(), "y ran a dialog it could not show: {ran:?}");
    assert!(
        app.message.as_deref().is_some_and(|m| m.contains("hidden")),
        "{:?}",
        app.message
    );

    // On a screen it fits, y runs.
    assert!(press(&mut app, KeyCode::Enter).is_none());
    assert!(matches!(app.mode, Mode::Confirm(_)));
    let screen = render(&app, 240, 400);
    assert!(!screen.contains("lines hidden"), "{screen}");
    let ran = press(&mut app, KeyCode::Char('y'));
    assert!(matches!(ran, Some(Intent::Run { .. })), "{ran:?}");
}

/// Long words wrap onto more rows than their characters alone suggest: the dialog counts its rows exactly, so at
/// every size either its last line (the y line) is on screen, or it says lines are hidden and `y` runs nothing.
/// (Re-review of #51: `/bin/gh` and 22 words of 49 characters on a 104x50 screen clipped the question unseen.)
#[test]
fn a_confirm_dialog_shows_its_y_line_or_offers_no_y_at_every_size() {
    let mut argv = vec!["/bin/gh".to_string()];
    argv.extend((0..22).map(|n| format!("{n:02}{}", "w".repeat(47))));
    let mut ask = hostile_ask(1, 0);
    ask.next = vec![Step::run(argv, Path::new("/home/u/w"), Class::Push)];
    for width in [40u16, 60, 80, 104, 140] {
        for height in 8u16..80 {
            let ctx = ctx();
            let mut app = App::new("testhost");
            app.apply(Ok(Snapshot {
                inbox: Inbox::new(&ctx, vec![ask.clone()], sources(), None),
                ctx: ctx.clone(),
                actions: Vec::new(),
            }));
            assert!(press(&mut app, KeyCode::Enter).is_none());
            let screen = render(&app, width, height);
            let rows: Vec<&str> = screen.lines().collect();
            let above_footer = &rows[..rows.len().saturating_sub(1)];
            let y_line = above_footer
                .iter()
                .any(|r| r.contains("y runs it; any other key cancels"));
            let hidden = screen.contains("lines hidden");
            let ran = matches!(press(&mut app, KeyCode::Char('y')), Some(Intent::Run { .. }));
            assert!(
                (ran && y_line && !hidden) || (!ran && hidden),
                "{width}x{height}: ran {ran}, y line {y_line}, hidden {hidden}\n{screen}"
            );
        }
    }
}
