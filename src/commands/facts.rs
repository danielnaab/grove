//! `grove facts [ADDRESS] [--contract NAME/MAJOR]`: the repository facts documents at each repository's main
//! checkout's `HEAD`, printed as committed, each with its `source`, `observed_at` and commit
//! (`docs/concepts/repository-facts.md` §3). The default address is every repository.
//!
//! The documents are data: nothing in one is run, and text from one is shown through `facts::shown`.

use std::fmt::Write;

use serde::Serialize;
use serde_json::Value;

use super::Setup;
use crate::address::Target;
use crate::context::Context;
use crate::error::{Error, Result};
use crate::exit::Exit;
use crate::output::{self, plural};
use crate::sources::facts::{self, Document, Producer, RepoFacts, TreeStore};

/// The fact's source for a repository's facts as a whole (its `HEAD` tree), when they could not be read.
pub const SOURCE: &str = "facts";

pub fn run(ctx: &Context, address: Option<&str>, contract: Option<&str>) -> Result<Exit> {
    if let Some(c) = contract {
        if !contract_name(c) {
            return Err(Error::new(format!(
                "--contract takes NAME/MAJOR, such as tasks/1, not {}",
                facts::shown(c)
            ))
            .try_("grove facts --help"));
        }
    }
    let setup = Setup::load(ctx)?;
    let target = setup.target(ctx, address)?;
    let which = match &target {
        Target::Derived(_) => setup.observed(&setup.observer(ctx), &target).0,
        _ => setup.indices(&target),
    };
    let paths: Vec<&std::path::Path> = which.iter().map(|&i| setup.repos[i].path.as_path()).collect();
    let read = facts::at_heads(&TreeStore, &paths, contract);
    let partial = read.iter().any(|r| r.as_ref().map_or(true, RepoFacts::partial));
    let exit = if partial { Exit::Partial } else { Exit::Ok };

    if ctx.json {
        #[derive(Serialize)]
        struct Repo<'a> {
            name: &'a str,
            path: &'a std::path::Path,
            #[serde(flatten)]
            facts: RepoJson<'a>,
        }
        #[derive(Serialize)]
        struct Output<'a> {
            repos: Vec<Repo<'a>>,
        }
        let repos = which
            .iter()
            .zip(&read)
            .map(|(&i, facts)| Repo {
                name: &setup.repos[i].name,
                path: &setup.repos[i].path,
                facts: RepoJson::of(ctx, facts, Body::Document),
            })
            .collect();
        output::print_json("facts", Output { repos });
        return Ok(exit);
    }

    let mut out = String::new();
    let (mut documents, mut unknown, mut with) = (0, 0, 0);
    for (&i, facts) in which.iter().zip(&read) {
        let name = &setup.repos[i].name;
        match facts {
            Err(reason) => {
                let _ = write!(out, "{name}\n  ? {SOURCE}: {}\n\n", facts::shown(reason));
            }
            Ok(facts) if facts.documents.is_empty() => {}
            Ok(facts) => {
                with += 1;
                for doc in &facts.documents {
                    documents += 1;
                    out.push_str(&header(name, doc));
                    out.push('\n');
                    match &doc.value {
                        Ok(value) => {
                            let text = serde_json::to_string_pretty(value).expect("a JSON value serializes");
                            // Pretty JSON escapes newlines inside strings, so each line is one line of it.
                            for line in text.lines() {
                                out.push_str("  ");
                                out.push_str(&facts::shown(line));
                                out.push('\n');
                            }
                        }
                        Err(reason) => {
                            unknown += 1;
                            let _ = writeln!(out, "  ? {}", facts::shown(reason));
                        }
                    }
                    out.push('\n');
                }
            }
        }
    }
    let failed = read.iter().filter(|r| r.is_err()).count();
    crate::out!("{out}");
    crate::outln!(
        "{}",
        summary_line(
            documents,
            unknown,
            with,
            which.len(),
            failed,
            contract,
            target.group().as_deref()
        )
    );
    Ok(exit)
}

/// `notebook  notebook/tasks/tasks.facts.json  tasks/1  notebook-kit 3.3.0  at 1a2b3c4d`.
fn header(name: &str, doc: &Document) -> String {
    let contract = doc.contract.as_deref().map_or_else(|| "?".into(), facts::shown);
    let producer = producer_display(doc);
    format!(
        "{name}  {}  {contract}  {producer}  at {}",
        facts::shown(&doc.path),
        short(&doc.commit)
    )
}

/// `2 documents in 1 of 9 repos, 1 unknown`, `1 document in 1 repo`, `no tasks/1 documents in 9 repos`.
fn summary_line(
    documents: usize,
    unknown: usize,
    with: usize,
    repos: usize,
    failed: usize,
    contract: Option<&str>,
    group: Option<&str>,
) -> String {
    let what = contract.map_or_else(|| "document".to_string(), |c| format!("{c} document"));
    let mut place = if documents == 0 || with == repos {
        plural(repos, "repo")
    } else {
        format!("{with} of {}", plural(repos, "repo"))
    };
    if let Some(group) = group {
        place = format!("{place} in {group}");
    }
    let mut line = if documents == 0 {
        format!("no {what}s in {place}")
    } else {
        format!("{} in {place}", plural(documents, &what))
    };
    if unknown > 0 {
        let _ = write!(line, ", {unknown} unknown");
    }
    if failed > 0 {
        let _ = write!(line, ", {} unreadable", plural(failed, "repo"));
    }
    line
}

/// `notebook-kit 3.3.0`; `?` for a document whose producer could not be read; `no producer` for one that names none.
pub(crate) fn producer_display(doc: &Document) -> String {
    match &doc.producer {
        Some(p) => facts::shown(&p.display()),
        None if doc.value.is_err() => "?".into(),
        None => "no producer".into(),
    }
}

/// A commit's first 8 hex digits.
pub(crate) fn short(commit: &str) -> &str {
    commit.get(..8).unwrap_or(commit)
}

/// `NAME/MAJOR`, as a document's `contract` is: a lowercase name (letters, digits, `-`, `_`, `.`), a slash, a whole
/// number.
fn contract_name(text: &str) -> bool {
    let Some((name, major)) = text.split_once('/') else {
        return false;
    };
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.'))
        && !major.is_empty()
        && major.bytes().all(|b| b.is_ascii_digit())
}

/// What a document's JSON carries besides its facts: the committed document (`grove facts`) or a one-line summary
/// for a contract grove knows (`grove status`).
#[derive(Clone, Copy)]
pub(crate) enum Body {
    Document,
    Summary,
}

/// A repository's facts in JSON: `commit` and `documents`, with `source` and `observed_at`; `unknown` when they
/// could not be read at all.
#[derive(Serialize)]
pub(crate) struct RepoJson<'a> {
    commit: Option<&'a str>,
    documents: Vec<DocJson<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unknown: Option<&'a str>,
    source: &'static str,
    observed_at: String,
}

impl<'a> RepoJson<'a> {
    pub(crate) fn of(ctx: &Context, facts: &'a std::result::Result<RepoFacts, String>, body: Body) -> Self {
        let observed_at = output::timestamp(ctx.now);
        match facts {
            Ok(facts) => RepoJson {
                commit: facts.commit.as_deref(),
                documents: facts
                    .documents
                    .iter()
                    .map(|d| DocJson::of(ctx, d, body))
                    .collect(),
                unknown: None,
                source: SOURCE,
                observed_at,
            },
            Err(reason) => RepoJson {
                commit: None,
                documents: Vec::new(),
                unknown: Some(reason),
                source: SOURCE,
                observed_at,
            },
        }
    }
}

/// One document in JSON: where it is, what it says it is, and the document or its summary, or why it is unknown.
#[derive(Serialize)]
struct DocJson<'a> {
    path: &'a str,
    contract: Option<&'a str>,
    producer: Option<&'a Producer>,
    blob: &'a str,
    commit: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    document: Option<&'a Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unknown: Option<&'a str>,
    source: String,
    observed_at: String,
}

impl<'a> DocJson<'a> {
    fn of(ctx: &Context, doc: &'a Document, body: Body) -> Self {
        let (summary, document) = match body {
            Body::Summary => (doc.summary(crate::date::today(ctx.now)), None),
            Body::Document => (None, doc.value.as_ref().ok()),
        };
        DocJson {
            path: &doc.path,
            contract: doc.contract.as_deref(),
            producer: doc.producer.as_ref(),
            blob: &doc.blob,
            commit: &doc.commit,
            summary,
            document,
            unknown: doc.value.as_ref().err().map(String::as_str),
            source: doc.source(),
            observed_at: output::timestamp(ctx.now),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contract_names() {
        assert!(contract_name("tasks/1"));
        assert!(contract_name("build-info/12"));
        for bad in ["tasks", "tasks/", "/1", "Tasks/1", "tasks/v1", "tasks/1/2", ""] {
            assert!(!contract_name(bad), "{bad}");
        }
    }
}
