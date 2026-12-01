//! grove: keep your git checkouts in view. Read only.
//!
//! The layout follows the data flow of every command:
//!
//! ```text
//! cli ──▶ config ──▶ discover ──▶ address ──▶ observe (git + sources + state) ──▶ commands ──▶ output
//!          │                                      │
//!          └── grove.toml at HEAD                 └── facts: value | unknown, source, observed_at
//! ```
//!
//! Behavior is specified by the transcripts in `docs/reference/cli/`; read those before this code.
#![forbid(unsafe_code)]

mod act;
mod address;
mod cli;
mod commands;
mod config;
mod context;
mod discover;
mod error;
mod estate;
mod exit;
mod fact;
mod forge;
mod git;
mod hide;
mod hosts;
mod inbox;
mod log;
mod observe;
mod output;
mod parallel;
mod pins;
mod sources;
mod state;
mod step;

use std::process::ExitCode;

use clap::Parser;

use cli::{Cli, Command, ConfigCommand};
use context::Context;
use error::Error;
use exit::Exit;

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => return usage_error(&err),
    };
    let name = cli.command.name();
    let result = Context::from_env(cli.json).and_then(|ctx| run(&ctx, cli.command));
    match result {
        Ok(exit) => exit.into(),
        Err(error) => {
            output::print_error(name, cli.json, &error);
            Exit::Error.into()
        }
    }
}

fn run(ctx: &Context, command: Command) -> error::Result<Exit> {
    match command {
        Command::Ls { address, path } => commands::ls::run(ctx, address.as_deref(), path),
        Command::Status { address } => commands::status::run(ctx, &address),
        Command::Sync { address } => commands::sync::run(ctx, address.as_deref()),
        Command::Open {
            address,
            print,
            pr,
            ci,
        } => {
            let page = match (pr, ci) {
                (Some(n), _) => commands::open::Page::Pull(n),
                (None, true) => commands::open::Page::Ci,
                (None, false) => commands::open::Page::Repo,
            };
            commands::open::run(ctx, &address, print, page)
        }
        Command::Rollout { provider } => commands::rollout::run(ctx, provider.as_deref()),
        Command::Here { report } => commands::here::run(ctx, report),
        Command::Inbox { address, all } => commands::inbox::run(ctx, address.as_deref(), all),
        Command::Snooze { item, duration } => commands::hide::snooze(ctx, &item, &duration),
        Command::Dismiss { item } => commands::hide::dismiss(ctx, &item),
        Command::Unhide { item } => commands::hide::unhide(ctx, &item),
        Command::Show { item } => commands::show::run(ctx, &item),
        Command::Log { item, since } => commands::log::run(ctx, item.as_deref(), since.as_deref()),
        Command::Do {
            items,
            rev,
            show,
            execute,
        } => commands::do_::run(
            ctx,
            &commands::do_::Args {
                items: &items,
                rev: rev.as_deref(),
                show,
                execute,
            },
        ),
        Command::Forge {
            address,
            refresh,
            cached,
        } => {
            let mode = if refresh {
                forge::read::Mode::Refresh
            } else if cached {
                forge::read::Mode::Cached
            } else {
                forge::read::Mode::Auto
            };
            commands::forge::run(ctx, address.as_deref(), mode)
        }
        Command::Config {
            command: ConfigCommand::Check { file },
        } => commands::config_check::run(ctx, file.as_deref()),
    }
}

/// `--help` and `--version` exit 0. A usage error exits 1, not clap's 2, and is JSON under `--json`.
fn usage_error(err: &clap::Error) -> ExitCode {
    if !err.use_stderr() {
        let _ = err.print();
        return Exit::Ok.into();
    }
    if std::env::args().any(|a| a == "--json") {
        let text = err.to_string();
        let first = text.lines().next().unwrap_or("usage error");
        let message = first.strip_prefix("error: ").unwrap_or(first);
        output::print_error("usage", true, &Error::new(message).try_("grove --help"));
    } else {
        let _ = err.print();
    }
    Exit::Error.into()
}
