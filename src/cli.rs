//! The command line, declared with clap (derive).
//!
//! Parse with `try_parse`. `--help` and `--version` exit 0, and every usage error exits 1, not clap's 2
//! (see `exit`).

use std::path::PathBuf;

use clap::{CommandFactory, Parser, Subcommand};

/// `grove --help` lists the commands in these sections, in this order. Every command is in exactly one (a test
/// checks), so a new one cannot drop out of the help.
pub const SECTIONS: [(&str, &[&str]); 4] = [
    ("Daily", &["inbox", "show", "do", "log"]),
    (
        "Look",
        &["ls", "status", "facts", "forge", "rollout", "here", "open"],
    ),
    ("Hide", &["snooze", "dismiss", "unhide"]),
    ("Other", &["ask", "sync", "watch", "config", "help"]),
];

/// The command line, with `--help`'s commands grouped into `SECTIONS` (clap lists subcommands under one heading,
/// so the sections are drawn from each command's own `about` into the root's help template).
pub fn command() -> clap::Command {
    use std::fmt::Write;
    let mut command = Cli::command();
    command.build();
    let width = SECTIONS
        .iter()
        .flat_map(|(_, names)| names.iter().map(|n| n.len()))
        .max()
        .unwrap_or(0)
        .max("grove".len());
    let about = |name: &str| {
        command
            .find_subcommand(name)
            .and_then(|c| c.get_about())
            .map(ToString::to_string)
            .unwrap_or_default()
    };
    let mut sections = String::new();
    for (n, (heading, names)) in SECTIONS.iter().enumerate() {
        if n > 0 {
            sections.push('\n');
        }
        let _ = writeln!(sections, "{heading}:");
        if n == 0 {
            let _ = writeln!(
                sections,
                "  {:<width$}  The dashboard at a terminal; otherwise, or with --json, grove inbox",
                "grove"
            );
        }
        for name in *names {
            let _ = writeln!(sections, "  {name:<width$}  {}", about(name));
        }
    }
    let template = format!(
        "{{about-with-newline}}\n{{usage-heading}} {{usage}}\n\n{sections}\nOptions:\n{{options}}{{after-help}}"
    );
    command.help_template(template)
}

#[derive(Debug, Parser)]
#[command(name = "grove", version, about)]
pub struct Cli {
    /// Print JSON (schema grove/1)
    #[arg(long, global = true)]
    pub json: bool,

    /// None: the dashboard at a terminal, else `grove inbox`.
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List repositories: branch, tree, ahead/behind, pins, runs
    Ls {
        /// A name, owner/name, path, `.` or @group (default: every repository)
        address: Option<String>,
        /// Print each repository's main checkout path, one per line, and nothing else
        #[arg(long)]
        path: bool,
    },
    /// Everything grove knows about one repository, with sources and ages
    Status {
        /// A name, owner/name, path or `.`
        #[arg(default_value = ".")]
        address: String,
    },
    /// The facts documents repositories commit (*.facts.json at HEAD), as committed
    Facts {
        /// A name, owner/name, path, `.` or @group (default: every repository)
        address: Option<String>,
        /// Only documents under this contract, NAME/MAJOR (such as tasks/1), and those whose contract is unknown
        #[arg(long, value_name = "NAME/MAJOR")]
        contract: Option<String>,
    },
    /// Fetch every remote, in parallel. Never merges
    Sync {
        /// A name, owner/name, path, `.` or @group (default: every repository)
        address: Option<String>,
    },
    /// Open a repository's forge page
    Open {
        /// A name, owner/name, path or `.`
        address: String,
        /// Print the URL instead of opening it
        #[arg(long)]
        print: bool,
        /// Open pull request N instead
        #[arg(long, value_name = "N", conflicts_with = "ci")]
        pr: Option<u64>,
        /// Open the repository's CI runs instead
        #[arg(long)]
        ci: bool,
    },
    /// Each provider's latest release against every pin of it, in repositories and on hosts
    Rollout {
        /// A provider: a name, owner/name, path or `.` (default: every provider with consumers)
        provider: Option<String>,
    },
    /// What this host owes: pull, bump, switch, with the commands
    Here {
        /// Print this host's report (JSON) for another host's `grove rollout`
        #[arg(long)]
        report: bool,
    },
    /// What needs you: items from git, pot runs, pins and hosts, each with its next command
    Inbox {
        /// Only items about these repositories: a name, owner/name, path, `.` or @group
        address: Option<String>,
        /// List hidden items too (snoozed, dismissed, and runs in scratch workspaces)
        #[arg(long)]
        all: bool,
        /// List one tier in full, by its lines, instead of what needs you: what needs you, what an agent acts on
        /// first (agents), another host's items (elsewhere) or the housekeeping (checkouts behind, dirty or
        /// unpushed, pins behind, old worktrees)
        #[arg(long, value_name = "TIER", value_parser = ["needs_you", "agents", "elsewhere", "housekeeping"])]
        tier: Option<String>,
        /// The same as --tier housekeeping
        #[arg(long, conflicts_with = "tier")]
        housekeeping: bool,
        /// Print the inbox the last full read saved, reading no source (a full read when none is saved). Hidden
        /// items are marked as they are now; `observed_at` is the saved read's time
        #[arg(long)]
        cached: bool,
        /// When another full read is running, print the inbox it will replace (the saved one) instead of waiting
        #[arg(long, conflicts_with = "cached")]
        no_wait: bool,
    },
    /// One inbox item: what happened, the command, then its details and facts
    Show {
        /// An item's id, or a unique prefix (4 or more hex digits) of its handle
        item: String,
    },
    /// Run items' next steps on this host, as you, confirmed by class
    Do {
        /// Items: full ids, or unique prefixes (4 or more hex digits) of their handles
        #[arg(required = true)]
        items: Vec<String>,
        /// Run nothing if the item's rev is no longer this one
        #[arg(long)]
        rev: Option<String>,
        /// Show the steps and stop
        #[arg(long)]
        show: bool,
        /// Without a terminal, run read and local steps (other classes never run without one)
        #[arg(long)]
        execute: bool,
        /// Run the item's alternative KEY instead of its next (grove show lists them)
        #[arg(long, value_name = "KEY")]
        alt: Option<String>,
    },
    /// Hide an item until a time (default 1d) or until it changes
    Snooze {
        /// An item's id, or a unique prefix (4 or more hex digits) of its handle
        item: String,
        /// Nh, Nd or Nw
        #[arg(default_value = "1d")]
        duration: String,
    },
    /// Hide an item until it changes
    Dismiss {
        /// An item's id, or a unique prefix (4 or more hex digits) of its handle
        item: String,
    },
    /// Show a snoozed or dismissed item again
    Unhide {
        /// An item's id, or a unique prefix (4 or more hex digits) of its handle
        item: String,
    },
    /// What grove do ran, newest first, from the action log
    Log {
        /// One item's actions: its id, or 4 or more hex digits of its handle
        #[arg(long)]
        item: Option<String>,
        /// Only actions that started in the last Nh, Nd or Nw
        #[arg(long)]
        since: Option<String>,
    },
    /// Open pull requests, review requests and CI from the forges in [forges], read only
    Forge {
        /// Only these repositories: a name, owner/name, path, `.` or @group
        address: Option<String>,
        /// Refresh now, however fresh the cache is
        #[arg(long, conflicts_with = "cached")]
        refresh: bool,
        /// Never touch the network: the cache alone, with its ages
        #[arg(long)]
        cached: bool,
        /// Read pull request N of ADDRESS now, past the cache, and check it (with --expect-head or --expect-merged)
        #[arg(long, value_name = "N", requires = "address", conflicts_with_all = ["refresh", "cached"])]
        pr: Option<u64>,
        /// Exit 0 when the pull request is open at SHA, CI is success there and it merges cleanly; else 10
        #[arg(long, value_name = "SHA", requires = "pr", conflicts_with = "expect_merged")]
        expect_head: Option<String>,
        /// Exit 0 when the pull request merged with a merge commit whose parents include SHA; else 10
        #[arg(long, value_name = "SHA", requires = "pr")]
        expect_merged: Option<String>,
    },
    /// Report the inbox as the terminal's status (OSC 7501) for Rex: blocked while something needs you
    Watch {
        /// One full read and one report, then exit as grove inbox would (0, 3, 10; 1 when the read failed)
        #[arg(long)]
        once: bool,
        /// Seconds between full reads, 5 to 86400 (default: watch.interval in grove.toml, else 300)
        #[arg(long, value_name = "SECONDS")]
        interval: Option<u64>,
        /// Run only if no other grove watch with this ID runs on this host; otherwise say so and exit 0
        #[arg(long, value_name = "ID")]
        session: Option<String>,
    },
    /// File a step for a person to run as an inbox item (agents), list asks, withdraw or decline one
    Ask {
        #[command(subcommand)]
        command: AskCommand,
    },
    /// Check grove.toml
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
}

#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Validate grove.toml and show which line set each value
    Check {
        /// Check this file as written (a draft) instead of grove.toml at HEAD
        #[arg(long)]
        file: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
pub enum AskCommand {
    /// Validate a grove-ask/1 ask and file it in grove's state; print its id and handle
    Add {
        /// The ask (JSON), or - for stdin (the default)
        file: Option<PathBuf>,
    },
    /// Open asks, newest first
    List {
        /// Closed asks too, with how each ended
        #[arg(long)]
        all: bool,
    },
    /// How one ask stands: open, ran, ended, expired, withdrawn or declined
    Status {
        /// The ask's id, or 4 or more hex digits of its handle
        id: String,
    },
    /// Close an open ask: withdrawn by an agent (CLAUDECODE set), else declined by you
    Rm {
        /// The ask's id, or 4 or more hex digits of its handle
        id: String,
        /// Why, in one line
        #[arg(long)]
        why: Option<String>,
    },
}

impl Command {
    /// The command's name in JSON output (`"command"`).
    pub fn name(&self) -> &'static str {
        match self {
            Command::Ls { .. } => "ls",
            Command::Status { .. } => "status",
            Command::Facts { .. } => "facts",
            Command::Sync { .. } => "sync",
            Command::Open { .. } => "open",
            Command::Rollout { .. } => "rollout",
            Command::Here { .. } => "here",
            Command::Inbox { .. } => "inbox",
            Command::Show { .. } => "show",
            Command::Do { .. } => "do",
            Command::Log { .. } => "log",
            Command::Snooze { .. } => "snooze",
            Command::Dismiss { .. } => "dismiss",
            Command::Unhide { .. } => "unhide",
            Command::Forge { .. } => "forge",
            Command::Watch { .. } => "watch",
            Command::Ask { command } => match command {
                AskCommand::Add { .. } => "ask add",
                AskCommand::List { .. } => "ask list",
                AskCommand::Status { .. } => "ask status",
                AskCommand::Rm { .. } => "ask rm",
            },
            Command::Config { .. } => "config check",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_is_in_one_help_section() {
        let mut command = Cli::command();
        command.build();
        let mut listed: Vec<&str> = SECTIONS.iter().flat_map(|(_, n)| n.iter().copied()).collect();
        listed.sort_unstable();
        let mut names: Vec<&str> = command.get_subcommands().map(clap::Command::get_name).collect();
        names.sort_unstable();
        assert_eq!(listed, names);
    }
}
