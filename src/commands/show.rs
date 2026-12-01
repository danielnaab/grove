//! `grove show ITEM`: one inbox item in full (`docs/reference/cli/show.md`). The inbox is derived afresh, so an
//! item that has ended is not found (exit 1).

use serde::Serialize;

use super::Setup;
use crate::context::Context;
use crate::error::Result;
use crate::exit::Exit;
use crate::inbox::{self, Item};
use crate::output::{self, Table};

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
    println!(
        "{}  {}  {}",
        item.kind,
        item.short,
        inbox::tilde_text(ctx, &item.title)
    );
    let mut about = Table::default();
    about.row(["id", &inbox::tilde_text(ctx, &item.id)]);
    if let Some(repo) = &item.repo {
        about.row(["repo", &inbox::tilde_text(ctx, repo)]);
    }
    if let Some(at) = &item.at {
        about.row(["at", at]);
    }
    let class = match &item.why_not {
        None if item.next.is_empty() => item.class.name().to_string(),
        None => format!("{}, runs here ({})", item.class.name(), item.where_),
        Some(why) => format!("{}, not here: {why}", item.class.name()),
    };
    about.row(["class", &class]);
    if item.next.is_empty() {
        about.row(["next", "nothing to run"]);
    }
    for (n, step) in item.next.iter().enumerate() {
        let label = if item.next.len() == 1 {
            "next".to_string()
        } else {
            format!("next {}", n + 1)
        };
        about.row([label, inbox::shown_step(ctx, step)]);
    }
    if let Some(signs) = &item.signs {
        for (n, line) in inbox::signs_lines(ctx, signs).into_iter().enumerate() {
            about.row([if n == 0 { "signs" } else { "" }.to_string(), line]);
        }
    }
    if let Some(hidden) = &item.hidden {
        about.row(["hidden".to_string(), hidden.display()]);
    }
    about.row(["ends when", item.ends_when]);
    about.row(["rev", &item.rev]);
    print!("{}", about.render("  "));

    println!();
    println!("facts");
    let mut facts = Table::default();
    for (name, fact) in &item.facts {
        let value = match &fact.value {
            Ok(v) => inbox::shown_value(ctx, v),
            Err(_) => "?".into(),
        };
        facts.row([name.clone(), value, fact.provenance(ctx.now)]);
    }
    print!("{}", facts.render("  "));
}
