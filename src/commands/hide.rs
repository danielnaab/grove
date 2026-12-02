//! `grove snooze`, `grove dismiss` and `grove unhide` (`docs/reference/cli/snooze.md`). They change only grove's
//! own `hidden.json`.

use serde::Serialize;

use super::Setup;
use crate::context::Context;
use crate::error::{Error, Result};
use crate::exit::Exit;
use crate::hide::{self, Entry};
use crate::inbox::{self, Item};
use crate::output;

#[derive(Serialize)]
struct Body<'a> {
    id: &'a str,
    short: &'a str,
    hidden: Option<&'a Entry>,
}

pub fn snooze(ctx: &Context, handle: &str, duration: &str) -> Result<Exit> {
    let duration = output::parse_duration(duration).ok_or_else(|| {
        Error::new(format!("a duration is Nh, Nd or Nw (such as 1d), not {duration}"))
            .try_(format!("grove snooze {handle} 1d"))
    })?;
    hide_one(ctx, handle, |item| hide::snooze(&item.rev, ctx.now, duration))
}

pub fn dismiss(ctx: &Context, handle: &str) -> Result<Exit> {
    hide_one(ctx, handle, |item| hide::dismiss(&item.rev, ctx.now))
}

fn hide_one(ctx: &Context, handle: &str, entry: impl Fn(&Item) -> Entry) -> Result<Exit> {
    let setup = Setup::load(ctx)?;
    let inbox = inbox::collect(ctx, &setup)?;
    let item = inbox.find(handle)?;
    let entry = entry(item);
    hide::set(&ctx.state_dir(), &item.id, &entry)?;
    if ctx.json {
        output::print_json(
            if entry.until.is_some() {
                "snooze"
            } else {
                "dismiss"
            },
            Body {
                id: &item.id,
                short: &item.short,
                hidden: Some(&entry),
            },
        );
    } else {
        // `snoozed run.review 40c7fd until …`
        let text = entry.display();
        let (verb, rest) = text.split_once(' ').unwrap_or((&text, ""));
        crate::outln!("{verb} {} {} {rest}", item.kind, item.short);
    }
    Ok(Exit::Ok)
}

pub fn unhide(ctx: &Context, handle: &str) -> Result<Exit> {
    let setup = Setup::load(ctx)?;
    let inbox = inbox::collect(ctx, &setup)?;
    let item = inbox.find(handle)?;
    let removed = hide::remove(&ctx.state_dir(), &item.id)?;
    if ctx.json {
        output::print_json(
            "unhide",
            Body {
                id: &item.id,
                short: &item.short,
                hidden: None,
            },
        );
    } else if removed {
        crate::outln!("unhid {} {}", item.kind, item.short);
    } else if item.hidden.as_ref().is_some_and(|h| h.how == hide::SCRATCH) {
        crate::outln!(
            "{} {} is a run in a scratch workspace, hidden by default (grove inbox --all shows it)",
            item.kind,
            item.short
        );
    } else {
        crate::outln!("{} {} is not hidden", item.kind, item.short);
    }
    Ok(Exit::Ok)
}
