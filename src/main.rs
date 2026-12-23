//! The `grove` binary: parse the command line, run a command from the library, print an error, exit.
//!
//! Everything else lives in the library (`lib.rs`); behavior is specified by the transcripts in
//! `docs/reference/cli/`.
#![forbid(unsafe_code)]

mod cli;

use std::process::ExitCode;

use clap::FromArgMatches;

use cli::{AskCommand, Cli, Command, ConfigCommand};
use grove::context::Context;
use grove::error::{self, Error};
use grove::exit::Exit;
use grove::{commands, forge, output};

fn main() -> ExitCode {
    #[cfg(feature = "tui")]
    if let Some(exit) = dashboard() {
        return exit;
    }
    let parsed = cli::command()
        .try_get_matches()
        .and_then(|matches| Cli::from_arg_matches(&matches));
    let cli = match parsed {
        Ok(cli) => cli,
        Err(err) => return usage_error(&err),
    };
    // No command (and no terminal, or --json): grove inbox (inbox note §7).
    let command = cli.command.unwrap_or(Command::Inbox {
        address: None,
        all: false,
        tier: None,
        housekeeping: false,
        cached: false,
        no_wait: false,
    });
    let name = command.name();
    let result = Context::from_env(cli.json).and_then(|ctx| run(&ctx, command));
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
        Command::Facts { address, contract } => {
            commands::facts::run(ctx, address.as_deref(), contract.as_deref())
        }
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
        Command::Inbox {
            address,
            all,
            tier,
            housekeeping,
            cached,
            no_wait,
        } => {
            let tier = tier.as_deref().or(housekeeping.then_some("housekeeping"));
            let how = commands::inbox::Read::of(cached, no_wait);
            commands::inbox::run(ctx, address.as_deref(), all, tier, how)
        }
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
            alt,
        } => commands::do_::run(
            ctx,
            &commands::do_::Args {
                items: &items,
                rev: rev.as_deref(),
                show,
                execute,
                alt: alt.as_deref(),
            },
        ),
        Command::Forge {
            address,
            pr: Some(number),
            expect_head,
            expect_merged,
            ..
        } => commands::forge::check(
            ctx,
            address.as_deref().unwrap_or("."),
            number,
            expect_head,
            expect_merged,
        ),
        Command::Forge {
            address,
            refresh,
            cached,
            ..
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
        Command::Watch {
            once,
            interval,
            session,
        } => commands::watch::run(
            ctx,
            &commands::watch::Args {
                once,
                interval,
                session: session.as_deref(),
            },
        ),
        Command::Ask { command } => ask(ctx, command),
        Command::Config {
            command: ConfigCommand::Check { file },
        } => commands::config_check::run(ctx, file.as_deref()),
    }
}

fn ask(ctx: &Context, command: AskCommand) -> error::Result<Exit> {
    match command {
        AskCommand::Add { file } => commands::ask::add(ctx, file.as_deref()),
        AskCommand::List { all } => commands::ask::list(ctx, all),
        AskCommand::Status { id } => commands::ask::status(ctx, &id),
        AskCommand::Rm { id, why } => commands::ask::rm(ctx, &id, why.as_deref()),
    }
}

/// `grove` alone, with a terminal on stdin and stdout and a controlling terminal (`/dev/tty` opens): the dashboard.
/// Its keys, the confirm dialog's `y` among them, come from that terminal (stdin is it), never from a pipe. Anything
/// else (an argument, `--json`, no terminal) is the CLI, where `grove` alone is `grove inbox`.
#[cfg(feature = "tui")]
fn dashboard() -> Option<ExitCode> {
    use std::io::IsTerminal;
    if std::env::args_os().len() != 1 || !grove::act::can_ask() || !std::io::stdout().is_terminal() {
        return None;
    }
    let result = Context::from_env(false).and_then(|ctx| grove::tui::run(&ctx));
    Some(match result {
        Ok(exit) => exit.into(),
        Err(error) => {
            output::print_error("tui", false, &error);
            Exit::Error.into()
        }
    })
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
