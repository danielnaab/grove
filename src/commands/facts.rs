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
    let mut counts = Counts::default();
    let (mut with, mut failed) = (0, 0);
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
                        counts.count(print_document(name, doc));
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
            counts,
            with,
            which.len(),
            failed,
            contract,
            target.group().as_deref()
        )
    );
    Ok(exit)
}

/// How much of a document was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Read {
    Whole,
    /// A notes document with refs or lines not read (commit facts §2).
    Partial,
    Unknown,
}

/// Print one document under its header line: the document, pretty and escaped (still valid JSON), or why it is
/// unknown; a notes document as its refs and lines (`render_note`). How much of it was read.
fn print_document(name: &str, doc: &Document) -> Read {
    if let (Ok(()), Some(note)) = (&doc.value, &doc.notes) {
        crate::out!("{}", render_note(name, doc, note));
        return if doc.partial() { Read::Partial } else { Read::Whole };
    }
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
    if unknown { Read::Unknown } else { Read::Whole }
}

/// A notes document for people (commit facts §4): its header, the refs that held a note on its tree (each with the
/// note's blob) and the refs not read, then its lines as read, local first: a `check/1` line as its export, outcome,
/// exit, host, run and end, a line of another contract as written (one line, escaped), and a line grove could not
/// read as `?` with where it was and why; each with who held it.
fn render_note(name: &str, doc: &Document, note: &facts::notes::Note) -> String {
    let mut out = header(name, doc);
    out.push_str("\n  refs\n");
    let mut refs = output::Table::default();
    for held in &note.refs {
        let blob = held
            .blob
            .as_deref()
            .map_or_else(String::new, |b| format!("note {}", short(b)));
        refs.row([
            facts::shown(&held.notes_ref.holder),
            facts::shown(&held.notes_ref.name),
            blob,
        ]);
    }
    out.push_str(&refs.render("    "));
    for unread in &note.unread {
        let _ = writeln!(out, "    ? {}", facts::shown(unread));
    }
    if !note.lines.is_empty() {
        out.push_str("  lines\n");
        // Each line is a table row or, when it is not a `check/1` line, one text line in its place: before the
        // row it was read ahead of (`rows` so far), and after the last row when none was.
        let mut table = output::Table::default();
        let mut rows = 0;
        let mut text: Vec<(usize, String)> = Vec::new();
        for l in &note.lines {
            let holders = facts::shown(&l.held_by.join(", "));
            match (&l.value, &l.check, &l.raw) {
                (Ok(()), Some(c), _) => {
                    table.row([
                        facts::shown(&c.export),
                        facts::shown(&c.outcome),
                        format!("exit {}", c.exit),
                        facts::shown(&c.host),
                        format!("run {}", facts::shown(&c.run)),
                        c.ended_at.clone(),
                        holders,
                    ]);
                    rows += 1;
                }
                (Ok(()), None, Some(raw)) => {
                    let compact = serde_json::from_slice::<serde_json::Value>(raw)
                        .map_or_else(|e| format!("? not JSON: {e}"), |v| v.to_string());
                    text.push((rows, format!("{}  {holders}", facts::shown_json(&compact))));
                }
                (Ok(()), None, None) => text.push((rows, format!("? not kept  {holders}"))),
                (Err(why), _, _) => text.push((
                    rows,
                    format!("? {}  {holders}", facts::shown(&format!("{}: {why}", l.at))),
                )),
            }
        }
        let rendered = table.render("    ");
        let mut rendered = rendered.lines();
        let mut text = text.into_iter().peekable();
        let mut at = 0;
        loop {
            while let Some((_, t)) = text.next_if(|(n, _)| *n == at) {
                let _ = writeln!(out, "    {t}");
            }
            match rendered.next() {
                Some(row) => {
                    out.push_str(row);
                    out.push('\n');
                    at += 1;
                }
                None => break,
            }
        }
    }
    out.push('\n');
    out
}

/// How many repositories are read, printed and dropped at a time.
const CHUNK: usize = 8;

/// `notebook  notebook/tasks/tasks.facts.json  tasks/1  notebook-kit 3.3.0  at 1a2b3c4d`; a notes document's ends
/// in its tree: `at 1a2b3c4d, tree 5e6f7a8b`.
fn header(name: &str, doc: &Document) -> String {
    let contract = doc.contract.as_deref().map_or_else(|| "?".into(), facts::shown);
    let producer = producer_display(doc);
    let parts = [
        name.to_string(),
        facts::shown(&doc.path),
        contract,
        producer,
        match &doc.notes {
            Some(note) => format!("at {}, tree {}", short(&doc.commit), short(&note.tree)),
            None => format!("at {}", short(&doc.commit)),
        },
    ];
    parts
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("  ")
}

/// How many documents were printed, and of them how many unknown and how many partial (a notes document with refs or
/// lines not read).
#[derive(Debug, Clone, Copy, Default)]
struct Counts {
    documents: usize,
    unknown: usize,
    partial: usize,
}

impl Counts {
    fn count(&mut self, read: Read) {
        self.documents += 1;
        match read {
            Read::Unknown => self.unknown += 1,
            Read::Partial => self.partial += 1,
            Read::Whole => {}
        }
    }
}

/// `2 documents in 1 of 9 repos, 1 unknown`, `1 document in 1 repo`, `no tasks/1 documents in 9 repos`,
/// `4 documents in 1 repo, 1 unknown, 2 partial`.
fn summary_line(
    counts: Counts,
    with: usize,
    repos: usize,
    failed: usize,
    contract: Option<&str>,
    group: Option<&str>,
) -> String {
    // With --contract, the documents whose contract could not be read are listed too (they may be its).
    let Counts {
        documents,
        unknown,
        partial,
    } = counts;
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
    if partial > 0 {
        let _ = write!(line, ", {partial} partial");
    }
    if failed > 0 {
        let _ = write!(line, ", {} unreadable", plural(failed, "repo"));
    }
    line
}

/// `notebook-kit 3.3.0`; nothing for a document whose producer could not be read (unknown, or a notes document of
/// which no line was read); `no producer` for one that names none.
pub(crate) fn producer_display(doc: &Document) -> String {
    match &doc.producer {
        Some(p) => facts::shown(&p.display()),
        None if doc.value.is_err() || doc.notes.as_ref().is_some_and(|n| n.lines.is_empty()) => String::new(),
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
    /// A notes document's: the tree its notes are on (commit facts §4).
    #[serde(skip_serializing_if = "Option::is_none")]
    tree: Option<&'a str>,
    /// A notes document's: who held a note on the tree (`local`, `origin`, …), in the order they were read.
    #[serde(skip_serializing_if = "Option::is_none")]
    held_by: Option<Vec<&'a str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    document: Option<Parsed<'a>>,
    /// A notes document's: each ref not read (`REF: why`) and each invalid line (`REF line N: why`).
    #[serde(skip_serializing_if = "Option::is_none")]
    problems: Option<Vec<String>>,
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
                    .filter(|_| doc.raw.is_some() || doc.notes.is_some()),
            ),
        };
        let note = doc.notes.as_ref();
        DocJson {
            path: &doc.path,
            contract: doc.contract.as_deref(),
            producer: doc.producer.as_ref(),
            blob: &doc.blob,
            commit: &doc.commit,
            tree: note.map(|n| n.tree.as_str()),
            held_by: note.map(|n| n.refs.iter().map(|h| h.notes_ref.holder.as_str()).collect()),
            summary,
            document,
            problems: note.map(facts::notes::Note::problems),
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
