//! `grove log [--item ITEM] [--since DURATION]`: what `grove do` ran, newest first, one row per step, from the
//! action log (`docs/reference/cli/log.md`). Reads only grove's own state.

use serde::Serialize;

use crate::context::Context;
use crate::error::{Error, Result};
use crate::exit::Exit;
use crate::log::{self, Action};
use crate::output::{self, Table, plural};

pub fn run(ctx: &Context, item: Option<&str>, since: Option<&str>) -> Result<Exit> {
    let since = since
        .map(|text| {
            output::parse_duration(text).ok_or_else(|| {
                Error::new(format!("--since takes Nh, Nd or Nw (such as 2d), not {text}"))
                    .try_("grove log --since 2d")
            })
        })
        .transpose()?;
    if let Some(handle) = item.filter(|h| !h.contains(':')) {
        if !handle.bytes().all(|b| b.is_ascii_hexdigit()) || handle.len() < 4 {
            return Err(Error::new(format!(
                "--item takes an item's id, or 4 or more hex digits of its handle: {handle}"
            ))
            .try_("grove log"));
        }
    }
    let (mut actions, skipped) = log::read(&ctx.state_dir())?;
    if let Some(handle) = item {
        let handle = if handle.contains(':') {
            handle.to_string()
        } else {
            handle.to_ascii_lowercase()
        };
        actions.retain(|a| {
            a.item == handle
                || (!handle.contains(':') && crate::inbox::digest(a.item.as_bytes()).starts_with(&handle))
        });
    }
    if let Some(since) = since {
        let from = ctx.now.checked_sub(since).unwrap_or(std::time::UNIX_EPOCH);
        actions.retain(|a| output::parse_timestamp(&a.at).is_some_and(|at| at >= from));
    }

    if ctx.json {
        #[derive(Serialize)]
        struct Body<'a> {
            actions: &'a [Action],
            #[serde(skip_serializing_if = "is_zero")]
            skipped: usize,
        }
        output::print_json(
            "log",
            Body {
                actions: &actions,
                skipped,
            },
        );
    } else {
        print_human(ctx, &actions, skipped);
    }
    Ok(Exit::Ok)
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde's skip_serializing_if passes a reference
fn is_zero(n: &usize) -> bool {
    *n == 0
}

fn print_human(ctx: &Context, actions: &[Action], skipped: usize) {
    if actions.is_empty() {
        println!("no actions");
    } else {
        let mut table = Table::new(["WHEN", "ITEM", "CLASS", "CONFIRMED", "EXIT", "STEP"]);
        for a in actions {
            let exit = match &a.end {
                None => "no end (killed?)".to_string(),
                Some(end) => match (end.exit, end.signal, &end.error) {
                    (_, _, Some(_)) => "did not start".to_string(),
                    (Some(code), _, _) => code.to_string(),
                    (None, Some(signal), _) => format!("signal {signal}"),
                    (None, None, None) => "?".to_string(),
                },
            };
            let step = match &a.cwd {
                Some(cwd) => crate::step::Step::run(
                    a.argv.clone(),
                    std::path::Path::new(cwd),
                    crate::step::Class::Read,
                ),
                None => crate::step::Step::manual(a.argv.join(" ")),
            };
            table.row([
                a.at.clone(),
                a.short.clone(),
                a.class.clone().unwrap_or_else(|| "?".into()),
                a.confirmed.clone().unwrap_or_else(|| "?".into()),
                exit,
                crate::inbox::shown_step(ctx, &step),
            ]);
        }
        print!("{}", table.render(""));
        println!();
        println!("{}", plural(actions.len(), "action"));
    }
    if skipped > 0 {
        println!("? {} in the log not understood", plural(skipped, "line"));
    }
}
