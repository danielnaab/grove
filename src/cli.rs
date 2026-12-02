//! The command line, declared with clap (derive).
//!
//! Parse with `try_parse`. `--help` and `--version` exit 0, and every usage error exits 1, not clap's 2
//! (see `exit`).

use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "grove",
    version,
    about,
    after_help = "With no command: the dashboard at a terminal (a build with the tui feature, the default); \
                  otherwise, or with --json, grove inbox."
)]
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
        /// List the housekeeping tier in full (checkouts behind, dirty or unpushed, pins behind, old worktrees)
        /// instead of what needs you
        #[arg(long)]
        housekeeping: bool,
    },
    /// One inbox item in full: facts with sources, steps, class, where it may run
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

impl Command {
    /// The command's name in JSON output (`"command"`).
    pub fn name(&self) -> &'static str {
        match self {
            Command::Ls { .. } => "ls",
            Command::Status { .. } => "status",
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
            Command::Config { .. } => "config check",
        }
    }
}
