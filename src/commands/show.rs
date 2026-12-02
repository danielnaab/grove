//! `grove show ITEM`: one inbox item in full (`docs/reference/cli/show.md`). The inbox is derived afresh, so an
//! item that has ended is not found (exit 1).

use serde::Serialize;

use super::Setup;
use crate::context::Context;
use crate::error::Result;
use crate::exit::Exit;
use crate::inbox::{self, Item};
use crate::output;

pub fn run(ctx: &Context, handle: &str) -> Result<Exit> {
    let setup = Setup::load(ctx)?;
    let inbox = inbox::collect(ctx, &setup)?;
    let item = inbox.find(handle)?;
    if ctx.json {
        #[derive(Serialize)]
        struct Body<'a> {
            host: &'a str,
            observed_at: &'a crate::observe::Time,
            item: &'a Item,
        }
        output::print_json(
            "show",
            Body {
                host: &inbox.host,
                observed_at: &inbox.observed_at,
                item,
            },
        );
    } else {
        print_human(ctx, item);
    }
    Ok(Exit::Ok)
}

fn print_human(ctx: &Context, item: &Item) {
    crate::out!("{}", inbox::detail(ctx, item));
}
