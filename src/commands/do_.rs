//! `grove do ITEM…`: run items' `next` steps on this host, as the person at the terminal
//! (`docs/reference/cli/do.md`). The only command that changes anything.
//!
//! Re-derive the inbox, check every item may run here, show the steps, confirm by class (`act::policy`), run,
//! and re-derive again to say whether each item ended: after reading again what the steps touched (their
//! repositories' forge facts past the cache's time, and each pull request a step merged or landed, by number), which
//! also updates grove's saved inbox (`act::read_again`). Nothing runs when any named item may not: a person
//! decides first.

use serde::Serialize;

use super::Setup;
use crate::act::{self, Policy, Ran, Refusal};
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
    /// Run this alternative of each item instead of its `next` (`--alt KEY`).
    pub alt: Option<&'a str>,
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
    /// The pull requests its steps merged or landed, read again past the cache (tiers note §5); absent when none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    reread: Vec<act::Reread>,
}

#[derive(Serialize)]
struct Body<'a> {
    host: &'a str,
    results: Vec<Result_<'a>>,
}

#[allow(clippy::too_many_lines)] // resolve, check, show, confirm, run, re-derive: the order is the contract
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
    let mut inbox = inbox::collect(ctx, &setup)?;
    // A merge is re-derived past the cache before anything is shown (reserved-steps note §1.3): its head, CI and
    // `mergeable` as the forge has them now. A `--rev` that no longer matches then runs nothing.
    let first = resolve(&inbox, args.items)?;
    let merging: Vec<Item> = first
        .iter()
        .filter_map(|i| match args.alt {
            Some("merge") => i.merge(),
            Some(_) => None,
            None => Some((*i).clone()),
        })
        .filter(act::merges)
        .collect();
    let mut unread = None;
    if !merging.is_empty() {
        unread = act::reread_merges(ctx, &setup, &merging.iter().collect::<Vec<_>>()).err();
        inbox = inbox::collect(ctx, &setup)?;
    }
    let items = resolve(&inbox, args.items)?;
    let chosen = args.alt.map(|key| alternatives(&items, key)).transpose()?;
    let items: Vec<&Item> = match &chosen {
        None => items,
        Some(chosen) => {
            let chosen: Vec<&Item> = chosen.iter().collect();
            check_alone(&chosen)?;
            chosen
        }
    };

    // A terminal: stdin is one and /dev/tty opens (the answer is read from /dev/tty, never from stdin).
    let tty = act::can_ask();
    // What each item needs before it may run: nothing (a policy), or a refusal and a command that helps.
    let checks: Vec<std::result::Result<Policy, Refusal>> = items
        .iter()
        .map(|i| match &unread {
            // Its facts could not be read now: the cache's are not shown as current, and nothing runs.
            Some(why) if act::merges(i) => Err((why.clone(), Some("grove forge --refresh".to_string()))),
            _ => act::may_run(i, args.rev).and_then(|()| confirm(ctx, i, args, tty)),
        })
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
                        crate::outln!("not run: {why}");
                        if let Some(try_) = try_ {
                            crate::outln!("  try: {try_}");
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

    // Every item may run. Confirm: a confirm class (which runs alone, but for several Lands and Merges) asks for a
    // fresh y.
    let mut confirmed = Vec::new();
    let several = items.len() > 1 && items.iter().all(|i| i.is_land() || i.is_merge());
    if several {
        if let Some(declined) = ask_many(ctx, &items) {
            return Ok(declined);
        }
        confirmed = vec![Confirmed::Answer; items.len()];
    }
    for (item, check) in items.iter().zip(&checks).skip(confirmed.len()) {
        match check {
            Ok(Policy::Run(how)) => confirmed.push(*how),
            Ok(Policy::Ask) => {
                if let Some(why) = ask(ctx, item) {
                    if !ctx.json {
                        crate::outln!("not run: {why}");
                    }
                    print_body(ctx, vec![result(item, None, Vec::new(), Some(why), None)]);
                    return Ok(Exit::NeedsYou);
                }
                confirmed.push(Confirmed::Answer);
            }
            Ok(Policy::NeedsYou(_)) | Err(_) => unreachable!("refusals returned above"),
        }
    }

    let mut counter = act::Counter::default();
    let mut ran = Vec::new();
    let mut skipped: Vec<Option<String>> = Vec::new();
    for (n, (item, how)) in items.iter().zip(&confirmed).enumerate() {
        // Several under one y: each pull request is re-derived just before its steps (the first was, above), and
        // one that changed since it was shown is skipped and reported.
        if several && n > 0 {
            let now = Context {
                now: std::time::SystemTime::now(),
                ..ctx.clone()
            };
            if let Err((why, _)) = act::prepare(&now, item) {
                if !ctx.json {
                    crate::outln!("skipped {} {}: {why}", item.kind, item.short);
                }
                skipped.push(Some(why));
                ran.push(Vec::new());
                continue;
            }
        }
        skipped.push(None);
        ran.push(act::run(ctx, item, *how, act::Via::Cli, &mut counter, ctx.json)?);
    }

    // Read your writes, and re-derive: did each item end?
    let ok: Vec<bool> = ran
        .iter()
        .zip(&skipped)
        .map(|(steps, skip)| skip.is_none() && !steps.is_empty() && steps.iter().all(Ran::ok))
        .collect();
    let mut again = act::read_again(ctx, &setup, &items, &ok, inbox::ForgeMode::Auto);
    let ended = |item: &Item| {
        again
            .inbox
            .as_ref()
            .map(|a| a.items.iter().all(|i| i.id != item.id))
    };
    let failed = ran
        .iter()
        .zip(&skipped)
        .filter(|(steps, skip)| skip.is_some() || !steps.iter().all(Ran::ok))
        .count();
    let mut results = Vec::new();
    for (n, (((item, how), steps), skip)) in items.iter().zip(&confirmed).zip(ran).zip(skipped).enumerate() {
        if let Some(why) = skip {
            results.push(result(item, None, Vec::new(), Some(why), None));
            continue;
        }
        let ended = ended(item);
        if !ctx.json {
            for line in again.outcome(n, item) {
                crate::outln!("{line}");
            }
        }
        let mut done = result(item, Some(*how), steps, None, ended);
        done.reread = again.reread.get_mut(n).map(std::mem::take).unwrap_or_default();
        results.push(done);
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
    check_alone(&items)?;
    Ok(items)
}

/// Several Lands' and Merges' one question; `Some(exit)` when it was declined (and the JSON printed).
fn ask_many(ctx: &Context, items: &[&Item]) -> Option<Exit> {
    let question = act::question_many(ctx, items);
    let why = match act::ask_tty(&question) {
        Ok(true) => return None,
        Ok(false) => "declined".to_string(),
        Err(why) => why,
    };
    if !ctx.json {
        crate::outln!("not run: {why}");
    }
    let results = items
        .iter()
        .map(|i| result(i, None, Vec::new(), Some(why.clone()), None))
        .collect();
    print_body(ctx, results);
    Some(Exit::NeedsYou)
}

/// Each item as its alternative `key` runs it (`--alt KEY`), or an error naming the alternatives it has.
fn alternatives(items: &[&Item], key: &str) -> Result<Vec<Item>> {
    items
        .iter()
        .map(|i| {
            let chosen = match key {
                "land" => i.land(),
                "merge" => i.merge(),
                _ => i.choose(key),
            };
            chosen.ok_or_else(|| {
                let offers = if i.alternatives.is_empty() {
                    "it has no alternatives".to_string()
                } else {
                    format!("its alternatives: {}", i.alt_keys())
                };
                Error::new(format!("{} has no alternative {key} ({offers})", i.short))
                    .try_(format!("grove show {}", i.short))
            })
        })
        .collect()
}

/// A confirm-class item runs alone.
fn check_alone(items: &[&Item]) -> Result<()> {
    // Several Lands and Merges go together, under one y: each is one push, or one merge, of the SHA it shows.
    if items.len() > 1 && items.iter().all(|i| i.is_land() || i.is_merge()) {
        return Ok(());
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
    Ok(())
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

/// How the item is confirmed. `--show` stops before this, so it never refuses.
fn confirm(ctx: &Context, item: &Item, args: &Args, tty: bool) -> std::result::Result<Policy, Refusal> {
    if args.show {
        return Ok(Policy::Ask);
    }
    act::confirm(item, tty, args.execute, ctx.agent)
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
        reread: Vec::new(),
    }
}

/// The item, where it runs, its class, and each step: always printed before anything runs.
fn print_header(ctx: &Context, item: &Item) {
    for line in act::header(ctx, item) {
        crate::outln!("{line}");
    }
}

/// The prompt for a confirm class: it repeats host, class and the steps on the terminal, and reads the answer
/// from `/dev/tty` (never stdin). Why it does not run, when it does not: declined, or no `/dev/tty`.
fn ask(ctx: &Context, item: &Item) -> Option<String> {
    match act::ask_tty(&act::question(ctx, item)) {
        Ok(true) => None,
        Ok(false) => Some("declined".into()),
        Err(why) => Some(why),
    }
}
