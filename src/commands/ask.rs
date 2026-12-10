//! `grove ask add | list | status | rm` (`docs/reference/cli/ask.md`): file a step for a person to run, see how
//! asks stand, withdraw or decline one. They change only grove's own `asks/` directory; the steps run only through
//! `grove do`, at least `push`, on a fresh `y`.

use std::io::Read;
use std::path::Path;

use serde::Serialize;

use super::Setup;
use crate::asks::{self, Ask};
use crate::context::Context;
use crate::error::{Error, Result};
use crate::exit::Exit;
use crate::output::{self, Table};
use crate::step::Class;

/// An ask in `grove/1`: its fields, how it stands, its handle, rev and class.
#[derive(Serialize)]
struct View<'a> {
    short: String,
    rev: String,
    status: &'a str,
    class: Class,
    #[serde(flatten)]
    ask: &'a Ask,
}

fn view(ask: &Ask) -> View<'_> {
    View {
        short: ask.short(),
        rev: ask.rev(),
        status: ask.status(),
        class: ask.class(),
        ask,
    }
}

pub fn add(ctx: &Context, file: Option<&Path>) -> Result<Exit> {
    asks::refuse_in_pot("grove ask add")?;
    let mut input = Vec::new();
    match file.filter(|f| f.as_os_str() != "-") {
        Some(path) => {
            input = std::fs::read(path).map_err(|e| {
                Error::new(format!("cannot read the ask {}: {e}", path.display()))
                    .try_(format!("ls -l {}", path.display()))
            })?;
        }
        None => {
            std::io::stdin()
                .read_to_end(&mut input)
                .map_err(|e| Error::new(format!("cannot read the ask from stdin: {e}")))?;
        }
    }
    let setup = Setup::load(ctx)?;
    let added = asks::add(ctx, &asks::production(&setup), &input)?;
    let ask = &added.ask;
    if ctx.json {
        #[derive(Serialize)]
        struct Body<'a> {
            id: &'a str,
            short: String,
            rev: String,
            class: Class,
            expires: &'a str,
            replaced: bool,
        }
        output::print_json(
            "ask add",
            Body {
                id: &ask.id,
                short: ask.short(),
                rev: ask.rev(),
                class: ask.class(),
                expires: &ask.expires,
                replaced: added.replaced,
            },
        );
    } else {
        crate::outln!(
            "{} {}  {}  class {}, expires {}",
            if added.replaced { "replaced" } else { "filed" },
            ask.id,
            ask.short(),
            ask.class().name(),
            ask.expires
        );
        crate::outln!("  see it: grove show {}", ask.short());
    }
    Ok(Exit::Ok)
}

/// The open asks, closing those that ended first (not inside a pot run, where nothing is written).
fn open(ctx: &Context) -> Result<asks::Settled> {
    let production = asks::production(&Setup::load(ctx)?);
    asks::settle(
        ctx,
        &production,
        &|_| None,
        std::env::var_os("POT_POLICY").is_none(),
    )
}

pub fn list(ctx: &Context, all: bool) -> Result<Exit> {
    let settled = open(ctx)?;
    let mut shown: Vec<Ask> = settled.open;
    let mut refused = settled.refused;
    shown.sort_by(|a, b| b.filed.at.cmp(&a.filed.at));
    let open = shown.len();
    if all {
        let (closed, closed_refused) = asks::closed(ctx);
        shown.extend(closed);
        refused.extend(closed_refused);
    }
    if ctx.json {
        #[derive(Serialize)]
        struct Body<'a> {
            asks: Vec<View<'a>>,
            /// Files grove refuses: never offered, shown with why and never with what they hold.
            refused: &'a [asks::Refused],
        }
        output::print_json(
            "ask list",
            Body {
                asks: shown.iter().map(view).collect(),
                refused: &refused,
            },
        );
    } else {
        if !shown.is_empty() {
            let mut table = Table::new(["ASK", "STATUS", "CLASS", "EXPIRES", "TITLE"]);
            for ask in &shown {
                table.row([
                    ask.short(),
                    ask.status().to_string(),
                    ask.class().name().to_string(),
                    ask.expires.clone(),
                    ask.title.clone(),
                ]);
            }
            crate::output::write_stdout(format_args!("{}", table.render("")));
        }
        for refused in &refused {
            crate::outln!(
                "? asks: {}",
                refused.display().replace(&ctx.home.display().to_string(), "~")
            );
        }
        crate::outln!(
            "{}",
            match open {
                0 => "no open asks".to_string(),
                1 => format!("1 open ask (at most {})", asks::MAX_OPEN),
                n => format!("{n} open asks (at most {})", asks::MAX_OPEN),
            }
        );
    }
    Ok(if refused.is_empty() {
        Exit::Ok
    } else {
        Exit::Partial
    })
}

pub fn status(ctx: &Context, handle: &str) -> Result<Exit> {
    let settled = open(ctx)?;
    let ask = asks::find(ctx, handle, &settled.open)?;
    if ctx.json {
        output::print_json("ask status", view(&ask));
    } else {
        crate::outln!("{}  {}", ask.id, ask.status_text());
    }
    Ok(Exit::Ok)
}

pub fn rm(ctx: &Context, handle: &str, why: Option<&str>) -> Result<Exit> {
    let ask = asks::remove(ctx, &asks::production(&Setup::load(ctx)?), handle, why)?;
    if ctx.json {
        output::print_json("ask rm", view(&ask));
    } else {
        crate::outln!("{} {}", ask.status(), ask.id);
    }
    Ok(Exit::Ok)
}
