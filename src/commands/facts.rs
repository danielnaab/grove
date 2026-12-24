//! `grove facts [ADDRESS] [--contract NAME/MAJOR]`: the repository facts documents at each repository's main
//! checkout's `HEAD`, printed as committed (`docs/concepts/repository-facts.md` §3): for people under a header line
//! (repository, path, contract, producer, commit), and in `--json` each with its `source`, `observed_at` and commit.
//! The default address is every repository.
//!
//! The documents are data: nothing in one is run, and text from one is shown through `facts::shown`.

use std::fmt::Write;
use std::io::Write as _;

use serde::Serialize;

use super::Setup;
use crate::address::Target;
use crate::context::Context;
use crate::error::{Error, Result};
use crate::exit::Exit;
use crate::output::{self, plural};
use crate::sources::facts::{self, Document, Producer, RepoFacts, RepoStore};

/// The fact's source for a repository's facts as a whole (its `HEAD` tree), when they could not be read.
pub const SOURCE: &str = "facts";

pub fn run(ctx: &Context, address: Option<&str>, contract: Option<&str>) -> Result<Exit> {
    if let Some(c) = contract {
        if !facts::is_contract_name(c) {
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
    // Read 8 repositories at a time (`parallel::map`'s workers), print them and drop them before the next 8: what
    // is held is at most 8 repositories' documents as bytes (8 MiB each, `facts::MAX_BYTES`) and one document parsed
    // while it is written (as it is serialized: `output::ShownJson`), however many repositories there are.
    let (mut documents, mut unknown, mut with, mut failed) = (0, 0, 0, 0);
    let mut partial = false;
    let mut first = true;
    if ctx.json {
        crate::out!(
            "{{\n  \"schema\": \"{}\",\n  \"command\": \"facts\",\n  \"repos\": [",
            output::SCHEMA
        );
    }
    for chunk in which.chunks(CHUNK) {
        let paths: Vec<&std::path::Path> = chunk.iter().map(|&i| setup.repos[i].path.as_path()).collect();
        let read = facts::at_heads(&RepoStore, &paths, contract, facts::Keep::Documents);
        partial |= read.iter().any(|r| r.as_ref().map_or(true, RepoFacts::partial));
        for (&i, facts) in chunk.iter().zip(&read) {
            let repo = &setup.repos[i];
            if ctx.json {
                #[derive(Serialize)]
                struct Repo<'a> {
                    name: &'a str,
                    path: &'a std::path::Path,
                    #[serde(flatten)]
                    facts: RepoJson<'a>,
                }
                // Written as it is serialized, indented under `"repos"` and escaped: the repository's text is
                // never held, only one document parsed at a time (`Parsed`).
                let mut out = output::ShownJson::new("    ");
                let _ = out.write_all(if first { b"\n" } else { b",\n" });
                if let Err(e) = serde_json::to_writer_pretty(
                    &mut out,
                    &Repo {
                        name: &repo.name,
                        path: &repo.path,
                        facts: RepoJson::of(ctx, facts, Body::Document),
                    },
                ) {
                    // A document that does not parse again (`Parsed`) is an error too, never a `null`. Not reached
                    // once the read checked every value (`facts::parse_into`), and half the JSON is already written,
                    // so there is no valid `grove/1` error to give.
                    let what = if e.is_io() {
                        "printing to stdout"
                    } else {
                        "writing a document"
                    };
                    panic!("failed {what}: {e}");
                }
                out.finish();
                first = false;
                continue;
            }
            let name = &repo.name;
            match facts {
                Err(reason) => {
                    failed += 1;
                    crate::out!("{name}\n  ? {SOURCE}: {}\n\n", facts::shown(reason));
                }
                Ok(facts) if facts.documents.is_empty() => {}
                Ok(facts) => {
                    with += 1;
                    for doc in &facts.documents {
                        documents += 1;
                        unknown += usize::from(print_document(name, doc));
                    }
                }
            }
        }
    }
    let exit = if partial { Exit::Partial } else { Exit::Ok };
    if ctx.json {
        crate::outln!("{}]\n}}", if first { "" } else { "\n  " });
        return Ok(exit);
    }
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

/// Print one document under its header line: the document, pretty and escaped (still valid JSON), or why it is
/// unknown. Whether it is unknown.
fn print_document(name: &str, doc: &Document) -> bool {
    let mut out = header(name, doc);
    out.push('\n');
    let mut unknown = doc.value.is_err();
    match (&doc.value, doc.document()) {
        (Ok(()), Some(Ok(value))) => {
            // Written as it is serialized, indented two spaces and escaped (still valid JSON): no copy of its text
            // is held.
            crate::out!("{out}  ");
            out.clear();
            let mut json = output::ShownJson::new("  ");
            if let Err(e) = serde_json::to_writer_pretty(&mut json, &value) {
                panic!("failed printing to stdout: {e}");
            }
            json.finish();
            out.push('\n');
        }
        (Ok(()), None) => out.push_str("  ? not kept\n"),
        (Ok(()), Some(Err(e))) => {
            // Not reached once the read checked every value (`facts::parse_into`); unknown, as in `--json`.
            unknown = true;
            let _ = writeln!(out, "  ? {}", facts::shown(&format!("not JSON: {e}")));
        }
        (Err(reason), _) => {
            let _ = writeln!(out, "  ? {}", facts::shown(reason));
        }
    }
    out.push('\n');
    crate::out!("{out}");
    unknown
}

/// How many repositories are read, printed and dropped at a time.
const CHUNK: usize = 8;

/// `notebook  notebook/tasks/tasks.facts.json  tasks/1  notebook-kit 3.3.0  at 1a2b3c4d`.
fn header(name: &str, doc: &Document) -> String {
    let contract = doc.contract.as_deref().map_or_else(|| "?".into(), facts::shown);
    let producer = producer_display(doc);
    let parts = [
        name.to_string(),
        facts::shown(&doc.path),
        contract,
        producer,
        format!("at {}", short(&doc.commit)),
    ];
    parts
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("  ")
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
    // With --contract, the documents whose contract could not be read are listed too (they may be its).
    let what = "document";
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
        format!("{} in {place}", plural(documents, what))
    };
    if let Some(contract) = contract {
        let _ = write!(line, " for --contract {contract}");
    }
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
        None if doc.value.is_err() => String::new(),
        None => "no producer".into(),
    }
}

/// A commit's first 8 hex digits.
pub(crate) fn short(commit: &str) -> &str {
    commit.get(..8).unwrap_or(commit)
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
    document: Option<Parsed<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unknown: Option<&'a str>,
    source: String,
    observed_at: String,
}

impl<'a> DocJson<'a> {
    fn of(ctx: &Context, doc: &'a Document, body: Body) -> Self {
        let (summary, document) = match body {
            Body::Summary => (doc.summary(crate::date::today(ctx.now)), None),
            Body::Document => (
                None,
                doc.value
                    .is_ok()
                    .then_some(Parsed(doc))
                    .filter(|_| doc.raw.is_some()),
            ),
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

/// A document's bytes, parsed only while it is written: one document's parsed value is held at a time.
struct Parsed<'a>(&'a Document);

impl Serialize for Parsed<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        match self.0.document() {
            Some(Ok(value)) => value.serialize(serializer),
            Some(Err(e)) => Err(serde::ser::Error::custom(format!(
                "{}: not JSON: {e}",
                self.0.path
            ))),
            None => Err(serde::ser::Error::custom(format!("{}: not kept", self.0.path))),
        }
    }
}
