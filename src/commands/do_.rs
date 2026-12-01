//! `grove do ITEM…`: run items' `next` steps on this host, as the person at the terminal
//! (`docs/reference/cli/do.md`). The only command that changes anything.
//!
//! Re-derive the inbox, check every item may run here, show the steps, confirm by class (`act::policy`), run,
//! and re-derive again to say whether each item ended. Nothing runs when any named item may not: a person
//! decides first.

use std::io::IsTerminal;

use serde::Serialize;

use super::Setup;
use crate::act::{self, Policy, Ran};
use crate::context::Context;
use crate::error::{Error, Result};
use crate::exit::Exit;
use crate::inbox::{self, Item};
use crate::log::Confirmed;
use crate::output;
use crate::step::Class;

pub struct Args<'a> {
    pub items: &'a [String],
    pub rev: Option<&'a str>,
    pub show: bool,
    pub execute: bool,
}

#[derive(Serialize)]
struct Result_<'a> {
    id: &'a str,
    short: &'a str,
    rev: &'a str,
    class: Class,
    ran: bool,
    confirmed: Option<Confirmed>,
    steps: Vec<Ran>,
    why_not: Option<String>,
    /// Whether the item left the inbox after its steps ran (null when nothing ran).
    ended: Option<bool>,
}

#[derive(Serialize)]
struct Body<'a> {
    host: &'a str,
    results: Vec<Result_<'a>>,
}

pub fn run(ctx: &Context, args: &Args) -> Result<Exit> {
    if std::env::var_os("POT_POLICY").is_some() {
        return Err(
            Error::new("grove is inside a pot run (POT_POLICY is set): grove do runs nothing there")
                .try_("run grove do on the host, outside pot"),
        );
    }
    if args.rev.is_some() && args.items.len() > 1 {
        return Err(Error::new("--rev guards one item; give one ITEM with it").try_("grove do --help"));
    }
    let setup = Setup::load(ctx)?;
    let inbox = inbox::collect(ctx, &setup)?;
    let items = resolve(&inbox, args.items)?;

    let tty = std::io::stdin().is_terminal();
    // What each item needs before it may run: nothing (a policy), or a refusal and a command that helps.
    let checks: Vec<std::result::Result<Policy, Refusal>> = items
        .iter()
        .map(|i| check(i, args.rev).and_then(|()| confirm(i, args, tty)))
        .collect();

    if !ctx.json {
        for item in &items {
            print_header(ctx, item);
        }
    }
    let refused = checks.iter().any(std::result::Result::is_err);
    if refused || args.show {
        let results = items
            .iter()
            .zip(&checks)
            .map(|(item, check)| {
                let why_not = check.as_ref().err().map(|(why, try_)| {
                    if !ctx.json {
                        println!("not run: {why}");
                        if let Some(try_) = try_ {
                            println!("  try: {try_}");
                        }
                    }
                    why.clone()
                });
                result(item, None, Vec::new(), why_not, None)
            })
            .collect();
        print_body(ctx, results);
        return Ok(if refused { Exit::NeedsYou } else { Exit::Ok });
    }

    // Every item may run. Confirm: a confirm class (which runs alone) asks for a fresh y.
    let mut confirmed = Vec::new();
    for (item, check) in items.iter().zip(&checks) {
        match check {
            Ok(Policy::Run(how)) => confirmed.push(*how),
            Ok(Policy::Ask) => {
                if ask(ctx, item) {
                    confirmed.push(Confirmed::Answer);
                } else {
                    if !ctx.json {
                        println!("not run: declined");
                    }
                    print_body(
                        ctx,
                        vec![result(item, None, Vec::new(), Some("declined".into()), None)],
                    );
                    return Ok(Exit::NeedsYou);
                }
            }
            Ok(Policy::NeedsYou(_)) | Err(_) => unreachable!("refusals returned above"),
        }
    }

    let mut counter = act::Counter::default();
    let mut ran = Vec::new();
    for (item, how) in items.iter().zip(&confirmed) {
        ran.push(act::run(ctx, item, *how, &mut counter, ctx.json)?);
    }

    // Re-derive: did each item end?
    let after = inbox::collect(ctx, &setup).ok();
    let ended = |item: &Item| after.as_ref().map(|a| a.items.iter().all(|i| i.id != item.id));
    let failed = ran.iter().filter(|steps| !steps.iter().all(Ran::ok)).count();
    let mut results = Vec::new();
    for ((item, how), steps) in items.iter().zip(&confirmed).zip(ran) {
        let ended = ended(item);
        if !ctx.json {
            match ended {
                Some(true) => println!("ended: {} {} is no longer in the inbox", item.kind, item.short),
                Some(false) => println!("still in the inbox: grove show {}", item.short),
                None => println!("? the inbox could not be read again: grove inbox"),
            }
        }
        results.push(result(item, Some(*how), steps, None, ended));
    }
    print_body(ctx, results);
    Ok(match failed {
        0 => Exit::Ok,
        n if n == items.len() => Exit::Error,
        _ => Exit::Partial,
    })
}

/// Each ITEM's item, once each. A confirm-class item runs alone.
fn resolve<'a>(inbox: &'a inbox::Inbox, handles: &[String]) -> Result<Vec<&'a Item>> {
    let mut items: Vec<&Item> = Vec::new();
    for handle in handles {
        let item = inbox.find(handle)?;
        if !items.iter().any(|i| i.id == item.id) {
            items.push(item);
        }
    }
    if items.len() > 1
        && let Some(alone) = items.iter().find(|i| i.class > Class::Local)
    {
        return Err(Error::new(format!(
            "{} is class {}, and a {} item runs alone: one publishing step per invocation",
            alone.short,
            alone.class.name(),
            alone.class.name()
        ))
        .try_(format!("grove do {}", alone.short)));
    }
    Ok(items)
}

/// The JSON document, under `--json`.
fn print_body(ctx: &Context, results: Vec<Result_>) {
    if ctx.json {
        output::print_json(
            "do",
            Body {
                host: &ctx.host,
                results,
            },
        );
    }
}

type Refusal = (String, Option<String>);

/// May this item run here: is it the state the person saw (`--rev`), and does nothing forbid it here?
fn check(item: &Item, rev: Option<&str>) -> std::result::Result<(), Refusal> {
    if let Some(rev) = rev.filter(|r| *r != item.rev) {
        return Err((
            format!("it changed since rev {rev}; it is now rev {}", item.rev),
            Some(format!("grove show {}", item.short)),
        ));
    }
    match &item.why_not {
        Some(why) => Err((why.clone(), None)),
        None => Ok(()),
    }
}

/// How the item is confirmed. `--show` stops before this, so it never refuses.
fn confirm(item: &Item, args: &Args, tty: bool) -> std::result::Result<Policy, Refusal> {
    if args.show {
        return Ok(Policy::Ask);
    }
    match act::policy(item.class, tty, args.execute) {
        Policy::NeedsYou(why) => {
            let try_ = matches!(item.class, Class::Read | Class::Local)
                .then(|| format!("grove do {} --execute", item.short));
            Err((why, try_))
        }
        policy => Ok(policy),
    }
}

fn result(
    item: &Item,
    confirmed: Option<Confirmed>,
    steps: Vec<Ran>,
    why_not: Option<String>,
    ended: Option<bool>,
) -> Result_<'_> {
    Result_ {
        id: &item.id,
        short: &item.short,
        rev: &item.rev,
        class: item.class,
        ran: confirmed.is_some(),
        confirmed,
        steps,
        why_not,
        ended,
    }
}

/// The item, where it runs, its class, and each step: always printed before anything runs.
fn print_header(ctx: &Context, item: &Item) {
    println!(
        "{}  {}  {}",
        item.kind,
        item.short,
        inbox::tilde_text(ctx, &item.title)
    );
    println!("  on {}, class {}", item.where_, item.class.name());
    for (n, step) in item.next.iter().enumerate() {
        println!("  {}  {}", n + 1, inbox::shown_step(ctx, step));
    }
    if let Some(signs) = &item.signs {
        for (n, line) in inbox::signs_lines(ctx, signs).iter().enumerate() {
            println!("  {}  {line}", if n == 0 { "signs" } else { "     " });
        }
    }
}

/// The prompt for a confirm class: it repeats host, class and the steps, on stderr, and reads stdin.
fn ask(ctx: &Context, item: &Item) -> bool {
    let steps: Vec<String> = item.next.iter().map(|s| inbox::shown_step(ctx, s)).collect();
    let mut question = format!(
        "run {} on {}: {}",
        item.class.name(),
        item.where_,
        steps.join("; ")
    );
    if let Some(signs) = &item.signs {
        question.push_str(", signing ");
        question.push_str(&inbox::signs_lines(ctx, signs).join("; "));
    }
    question.push('?');
    act::ask(&question, &mut std::io::stdin().lock(), &mut std::io::stderr())
}
