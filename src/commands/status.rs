//! `grove status [ADDRESS]`: everything grove knows about one repository, per checkout and for the repository
//! (with the repository facts at its main checkout's `HEAD`),
//! each fact with its source and age. The default address is `.`.

use serde::Serialize;

use super::Setup;
use super::facts::{Body as FactsBody, RepoJson, producer_display, short};
use crate::context::Context;
use crate::error::Result;
use crate::exit::Exit;
use crate::fact::Fact;
use crate::observe::{Observed, ahead_behind, tree_display};
use crate::output::{self, Table};
use crate::sources::Report;
use crate::sources::facts::{self, RepoFacts, RepoStore};

/// Labels are padded to the longest one, so every section's columns line up.
const LABEL_WIDTH: usize = "production".len();

pub fn run(ctx: &Context, address: &str) -> Result<Exit> {
    let setup = Setup::load(ctx)?;
    let i = setup.one(ctx, address, "status")?;
    let observer = setup.observer(ctx);
    let repo = observer.observe(&[i]).remove(0);
    let report = observer.report(std::slice::from_ref(&repo));
    // Repository facts: the documents at the main checkout's HEAD (repository-facts note §3).
    let facts = facts::at_head(&RepoStore, &repo.path, None, facts::Keep::Parsed);
    let facts_partial = facts.as_ref().map_or(true, RepoFacts::partial);
    let exit = if report.partial() || facts_partial {
        Exit::Partial
    } else {
        Exit::Ok
    };

    if ctx.json {
        #[derive(Serialize)]
        struct Body<'a> {
            repo: &'a Observed,
            facts: RepoJson<'a>,
            sources: &'a Report,
        }
        output::print_json_shown(
            "status",
            Body {
                repo: &repo,
                facts: RepoJson::of(ctx, &facts, FactsBody::Summary),
                sources: &report,
            },
        );
    } else {
        crate::out!("{}", render(ctx, &repo));
        crate::out!("{}", render_facts(ctx, &facts));
    }
    Ok(exit)
}

/// A section's rows: label, value, then source and age.
struct Section(Table);

impl Section {
    fn new() -> Self {
        Section(Table::default())
    }

    fn row<T>(&mut self, ctx: &Context, label: &str, fact: &Fact<T>, show: impl Fn(&T) -> String) {
        let value = fact.get().map_or_else(|| "?".into(), show);
        self.0
            .row([format!("{label:<LABEL_WIDTH$}"), value, fact.provenance(ctx.now)]);
    }

    fn render(&self) -> String {
        self.0.render("  ")
    }
}

fn render(ctx: &Context, repo: &Observed) -> String {
    let production = repo.production.get().copied().unwrap_or(false);
    let mut header = vec![repo.name.clone()];
    header.extend(repo.slug.clone());
    header.push(ctx.tilde(&repo.path));
    if production {
        header.push(format!("production on {}: observed only", ctx.host));
    }
    let mut out = format!("{}\n", header.join("  "));

    for checkout in &repo.checkouts {
        let worktree = if checkout.worktree { "  (worktree)" } else { "" };
        out = format!("{out}\n{}{worktree}\n", ctx.tilde(&checkout.path));
        let mut section = Section::new();
        section.row(ctx, "branch", &checkout.branch, |b| {
            b.clone().unwrap_or_else(|| "(detached)".into())
        });
        section.row(ctx, "tree", &checkout.tree, tree_display);
        section.row(ctx, "upstream", &checkout.upstream, |u| match u {
            None => "none".into(),
            Some(up) if up.gone => format!("{} gone", up.name),
            Some(up) => format!("{} {}", up.name, ahead_behind(up)),
        });
        section.row(ctx, "pins", &checkout.pins, crate::sources::Pins::display);
        section.row(ctx, "runs", &checkout.runs, crate::sources::Runs::display);
        out.push_str(&section.render());
    }

    out.push_str("\nrepository\n");
    let mut section = Section::new();
    let local_only = repo.local_only();
    section.row(ctx, "fetched", &repo.fetched, |f| match f {
        _ if local_only => "no remotes".into(),
        Some(t) => output::age(ctx.now, t.0),
        None => "never".into(),
    });
    match repo.remotes.get() {
        Some(remotes) if !remotes.is_empty() => {
            let meta = clone_meta(&repo.remotes);
            for remote in remotes {
                section.row(ctx, "remote", &meta, |()| {
                    format!("{} {}", remote.name, remote.url)
                });
            }
        }
        _ => section.row(ctx, "remote", &repo.remotes, |_| "none".into()),
    }
    section.row(ctx, "forge", &repo.forge, |f| {
        f.clone().unwrap_or_else(|| "none".into())
    });
    section.row(ctx, "tags", &repo.tags, |tags| {
        if tags.is_empty() {
            "none".into()
        } else {
            tags.iter()
                .map(|t| format!("@{t}"))
                .collect::<Vec<_>>()
                .join(", ")
        }
    });
    section.row(ctx, "production", &repo.production, |p| {
        if *p {
            format!("yes, on {}: observed only", ctx.host)
        } else {
            "no".into()
        }
    });
    section.row(ctx, "last sync", &repo.last_sync, |s| {
        s.as_ref()
            .map_or_else(|| "none recorded".into(), crate::state::LastSync::display)
    });
    out.push_str(&section.render());
    out
}

/// The facts section: one row per document at the main checkout's `HEAD` (its contract, producer and, for a
/// contract grove knows, a summary), each with its source (`facts:PATH`, or `notes:REF` with the refs that held a
/// note on the tree) and age, and under a notes document's row a `?` line for each part of it not read (commit facts
/// §2); `none` when there are none. The heading names the commit, and its tree when notes were read.
fn render_facts(ctx: &Context, facts: &std::result::Result<RepoFacts, String>) -> String {
    let source = super::facts::SOURCE;
    let facts = match facts {
        Ok(facts) => facts,
        Err(reason) => {
            let fact = Fact::<()>::unknown(facts::shown(reason), source, ctx.now);
            let mut section = Section::new();
            section
                .0
                .row([format!("{:<LABEL_WIDTH$}", "?"), fact.provenance(ctx.now)]);
            return format!("\nfacts\n{}", section.render());
        }
    };
    let tree = facts
        .documents
        .iter()
        .find_map(|d| d.notes.as_ref().map(|n| n.tree.as_str()));
    let heading = match (facts.commit.as_deref(), tree) {
        (None, _) => "facts".to_string(),
        (Some(c), None) => format!("facts at {}", short(c)),
        (Some(c), Some(t)) => format!("facts at {}, tree {}", short(c), short(t)),
    };
    let mut section = Section::new();
    if facts.documents.is_empty() {
        let none = if facts.commit.is_some() {
            "none"
        } else {
            "none (no commit yet)"
        };
        let fact = Fact::known((), source, ctx.now);
        section
            .0
            .row([format!("{none:<LABEL_WIDTH$}"), fact.provenance(ctx.now)]);
    }
    let today = crate::date::today(ctx.now);
    // After the row of each notes document with problems, its `?` lines (not cells: they would widen the columns).
    let mut under: Vec<(usize, Vec<String>)> = Vec::new();
    for (row, doc) in facts.documents.iter().enumerate() {
        let contract = doc.contract.as_deref().map_or_else(|| "?".into(), facts::shown);
        let summary = match &doc.value {
            Ok(()) => doc.summary(today).unwrap_or_default(),
            Err(_) => String::new(),
        };
        let fact = Fact {
            value: doc.value.clone().map_err(|e| facts::shown(&e)),
            source: facts::shown(&doc_source(doc)),
            observed_at: ctx.now,
        };
        section.0.row([
            format!("{contract:<LABEL_WIDTH$}"),
            producer_display(doc),
            summary,
            fact.provenance(ctx.now),
        ]);
        let problems = doc.problems();
        if !problems.is_empty() {
            under.push((
                row,
                problems
                    .iter()
                    .map(|p| format!("    ? {}", facts::shown(p)))
                    .collect(),
            ));
        }
    }
    let mut out = String::new();
    for (row, line) in section.render().lines().enumerate() {
        out.push_str(line);
        out.push('\n');
        if let Some((_, lines)) = under.iter().find(|(r, _)| *r == row) {
            for l in lines {
                out.push_str(l);
                out.push('\n');
            }
        }
    }
    format!("\n{heading}\n{out}")
}

/// A document's source as its row shows it: `notes:REF (local, origin)` for a notes document, with who held a note
/// on the tree; `facts:PATH` otherwise.
fn doc_source(doc: &facts::Document) -> String {
    match &doc.notes {
        Some(note) if !note.refs.is_empty() => {
            let holders: Vec<&str> = note.refs.iter().map(|h| h.notes_ref.holder.as_str()).collect();
            format!("{} ({})", doc.source(), holders.join(", "))
        }
        _ => doc.source(),
    }
}

/// A fact's source and time, for a row that shows one part of its value.
fn clone_meta<T>(fact: &Fact<T>) -> Fact<()> {
    Fact {
        value: Ok(()),
        source: fact.source.clone(),
        observed_at: fact.observed_at,
    }
}
