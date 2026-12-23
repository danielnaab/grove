//! grove: keep your git checkouts in view. Read only.
//!
//! The library behind the `grove` binary (`docs/concepts/inbox.md` §9): one package, a library and the binary.
//! `main.rs` parses the command line and calls a command; the commands and the dashboard call the same library
//! functions (`inbox`, `act`, `hide`, `log`), so the CLI and the dashboard cannot disagree.
//!
//! The layout follows the data flow of every command:
//!
//! ```text
//! cli ──▶ config ──▶ discover ──▶ address ──▶ observe (git + sources + state) ──▶ commands ──▶ output
//!          │                                      │
//!          └── grove.toml at HEAD                 └── facts: value | unknown, source, observed_at
//! ```
//!
//! Behavior is specified by the transcripts in `docs/reference/cli/`; read those before this code. The library is
//! grove's own and unpublished: its API is whatever the binary and the tests need, not a stable interface.
#![forbid(unsafe_code)]
// An internal library, not a published API: these pedantic lints document an API for outside callers, and the
// binary was their only caller until the split.
#![allow(
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::must_use_candidate
)]
pub mod act;
pub mod address;
pub mod asks;
pub mod children;
pub mod commands;
pub mod config;
pub mod context;
pub mod date;
pub mod discover;
pub mod error;
pub mod estate;
pub mod exit;
pub mod fact;
pub mod forge;
pub mod git;
pub mod hide;
pub mod hosts;
pub mod inbox;
pub mod localzone;
pub mod log;
pub mod observe;
pub mod output;
pub mod parallel;
pub mod pins;
pub mod sources;
pub mod state;
pub mod status;
pub mod step;
pub mod theme;
#[cfg(feature = "tui")]
pub mod tui;
