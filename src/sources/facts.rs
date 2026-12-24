//! Repository facts (`docs/concepts/repository-facts.md`): JSON documents a repository commits under a contract,
//! read at its main checkout's `HEAD` as facts about that commit.
//!
//! Readers ask a [`FactStore`] for (repository, commit, contract). Step 1's store, [`TreeStore`]: every file whose
//! name ends in `.facts.json`, at any depth of the commit's tree (`git ls-tree -r`), read with `git cat-file blob`.
//! Step 2's (`docs/concepts/commit-facts.md` §2), [`notes`]: the lines of the git notes on the commit's tree in
//! `refs/notes/facts/*` and the remote-tracking `refs/notes/remotes/*/facts/*`. [`RepoStore`] reads both, the
//! tree's documents first, under one byte budget. All are reads.
//!
//! A document is `{"contract": "NAME/MAJOR", "producer": {...}, ...}`. A document over 1 MiB is not read; one that
//! is not JSON, has no `contract`, or fails the schema of a contract grove knows (`tasks/1`) is `unknown` with the
//! reason. A contract grove does not know is listed, with no items. `producer` is shown, never trusted. Nothing in
//! a document becomes a command (§4): callers build steps from fixed templates, and a path from a document is used
//! only once [`Files::has`] says it is a regular file in the commit's tree.

pub mod check;
pub mod exports;
pub mod notes;
pub mod tasks;

use std::path::Path;

use serde::Serialize;
use serde_json::Value;

use crate::date::Date;

/// A document larger than this is not read (§1).
pub const SIZE_CAP: u64 = 1 << 20;
/// What a document's file name ends in.
pub const SUFFIX: &str = ".facts.json";
/// The reason for a document over [`SIZE_CAP`].
pub const OVER_CAP: &str = "over 1 MiB";

/// At most this many documents of a repository are read; the rest are unknown (review, 2026-12-23).
pub const MAX_DOCUMENTS: usize = 64;
/// At most this many bytes of a repository's documents are read, by their sizes before reading; the documents past
/// it are unknown.
pub const MAX_BYTES: u64 = 8 << 20;
/// The reason for a document past [`MAX_DOCUMENTS`].
pub const TOO_MANY: &str = "not read: more than 64 documents in the tree";
/// The reason for a document past [`MAX_BYTES`].
pub const TOO_LARGE: &str = "not read: the documents in the tree pass 8 MiB";

/// What a reader keeps of each document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// The document's bytes too (`raw`), to print it: `grove facts`.
    Documents,
    /// Only its contract, producer, parsed body of a contract grove knows, or why it is unknown (`grove status`,
    /// the inbox).
    Parsed,
}

/// Where facts about a commit are kept. A reader asks for (repository, commit, contract).
pub trait FactStore: Sync {
    /// The documents about `commit` of the repository whose main checkout is `repo`, in path order: only those
    /// under `contract` when one is given (and those whose contract could not be read, which are unknown), each
    /// with what `keep` says. `Err`: the store could not be read at all.
    fn documents(
        &self,
        repo: &Path,
        commit: &str,
        contract: Option<&str>,
        keep: Keep,
    ) -> Result<Vec<Document>, String>;
}

/// How many bytes of a repository's facts were read, by their sizes before reading, shared by its stores.
#[derive(Debug, Clone, Copy, Default)]
pub struct Budget {
    pub used: u64,
    /// The budget ran out: nothing more is read.
    pub full: bool,
}

/// Both stores (`grove status`, `grove facts`, the inbox): the tree's documents, then the notes documents, the
/// repository's byte budget ([`MAX_BYTES`]) shared between them.
#[derive(Debug, Clone, Copy, Default)]
pub struct RepoStore;

impl FactStore for RepoStore {
    fn documents(
        &self,
        repo: &Path,
        commit: &str,
        contract: Option<&str>,
        keep: Keep,
    ) -> Result<Vec<Document>, String> {
        let mut budget = Budget::default();
        let mut documents = tree_documents(repo, commit, contract, keep, &mut budget)?;
        documents.extend(notes::documents(repo, commit, contract, keep, &mut budget)?);
        Ok(documents)
    }
}

/// Only the notes on the commit's tree, under a budget of their own.
#[derive(Debug, Clone, Copy, Default)]
pub struct NotesStore;

impl FactStore for NotesStore {
    fn documents(
        &self,
        repo: &Path,
        commit: &str,
        contract: Option<&str>,
        keep: Keep,
    ) -> Result<Vec<Document>, String> {
        notes::documents(repo, commit, contract, keep, &mut Budget::default())
    }
}

/// Step 1's store: `*.facts.json` regular files in the commit's tree (a symlink or a submodule of that name is no
/// document: Daniel, 2026-12-23), at most [`MAX_DOCUMENTS`] of them and [`MAX_BYTES`] in all.
#[derive(Debug, Clone, Copy, Default)]
pub struct TreeStore;

impl FactStore for TreeStore {
    fn documents(
        &self,
        repo: &Path,
        commit: &str,
        contract: Option<&str>,
        keep: Keep,
    ) -> Result<Vec<Document>, String> {
        tree_documents(repo, commit, contract, keep, &mut Budget::default())
    }
}

/// The tree store's documents, counting their bytes in `budget`.
fn tree_documents(
    repo: &Path,
    commit: &str,
    contract: Option<&str>,
    keep: Keep,
    budget: &mut Budget,
) -> Result<Vec<Document>, String> {
    {
        let entries = crate::git::tree_entries(repo, commit)
            .map_err(|e| e.message)?
            .ok_or_else(|| format!("git ls-tree {commit} failed in {}", repo.display()))?;
        let mut documents = Vec::new();
        let files = entries
            .iter()
            .filter(|e| e.regular_file() && is_facts_file(&e.path));
        for (n, entry) in files.enumerate() {
            let mut doc = Document::at(entry, commit);
            if n >= MAX_DOCUMENTS {
                doc.value = Err(TOO_MANY.into());
            } else if budget.full {
                doc.value = Err(TOO_LARGE.into());
            } else {
                match size(repo, entry) {
                    Err(why) => doc.value = Err(why),
                    Ok(size) if size > SIZE_CAP => doc.value = Err(OVER_CAP.into()),
                    Ok(size) if budget.used + size > MAX_BYTES => {
                        // This one and every later one: the read stops at the budget.
                        budget.full = true;
                        doc.value = Err(TOO_LARGE.into());
                    }
                    Ok(size) => {
                        budget.used += size;
                        let bytes = read_blob(repo, entry, &mut doc);
                        if keep == Keep::Documents && doc.value.is_ok() {
                            // The bytes are what is printed; the parsed body is not needed.
                            doc.raw = bytes;
                            doc.known = None;
                        }
                    }
                }
            }
            // A document that could not be read far enough to tell its contract may be the one asked for: it is
            // kept, unknown, so a filtered read is partial too.
            if contract.is_none_or(|c| doc.contract.as_deref().is_none_or(|d| d == c)) {
                documents.push(doc);
            }
        }
        Ok(documents)
    }
}

/// `NAME.facts.json`, at any depth, with a non-empty NAME.
fn is_facts_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.len() > SUFFIX.len() && name.ends_with(SUFFIX)
}

/// A blob's size (`git cat-file -s`), before it is read.
fn size(repo: &Path, entry: &crate::git::TreeEntry) -> Result<u64, String> {
    match crate::git::object_size(repo, &entry.oid) {
        Ok(Some(size)) => Ok(size),
        Ok(None) => Err(format!("git cat-file -s {} failed", entry.oid)),
        Err(e) => Err(e.message),
    }
}

/// Read the blob by its id, which names it whatever its path's bytes (a name that is not UTF-8), into `doc`; its
/// bytes, when it could be read.
fn read_blob(repo: &Path, entry: &crate::git::TreeEntry, doc: &mut Document) -> Option<Vec<u8>> {
    match crate::git::blob_by_id(repo, &entry.oid) {
        Ok(Some(bytes)) => {
            parse_into(doc, &bytes);
            Some(bytes)
        }
        Ok(None) => {
            doc.value = Err(format!("git cat-file blob {} failed", entry.oid));
            None
        }
        Err(e) => {
            doc.value = Err(e.message);
            None
        }
    }
}

/// Read `bytes` into `doc`: its contract, producer and value, and for a contract grove knows, the parsed body.
pub fn parse_into(doc: &mut Document, bytes: &[u8]) {
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > SIZE_CAP {
        doc.value = Err(OVER_CAP.into());
        return;
    }
    // The whole document is checked as JSON, as a value parse checks it (`Checked`), but only `contract` and
    // `producer` are built (`Head`): the rest is not kept. Only a contract grove knows is parsed in full, to its body.
    let first = bytes.iter().find(|b| !b.is_ascii_whitespace());
    if first != Some(&b'{') {
        doc.value = Err(match serde_json::from_slice::<Checked>(bytes) {
            Err(e) => format!("not JSON: {e}"),
            Ok(_) => "not a JSON object".into(),
        });
        return;
    }
    let head: Head = match serde_json::from_slice(bytes) {
        Ok(head) => head,
        Err(e) => {
            doc.value = Err(format!("not JSON: {e}"));
            return;
        }
    };
    let contract = match head.contract {
        None => {
            doc.value = Err("no contract".into());
            return;
        }
        Some(Value::String(c)) if is_contract_name(&c) => c,
        Some(_) => {
            doc.value = Err("contract is not NAME/MAJOR".into());
            return;
        }
    };
    doc.contract = Some(contract.clone());
    doc.producer = head.producer.as_ref().and_then(Producer::of);
    let known = match contract.as_str() {
        tasks::CONTRACT => Some(
            serde_json::from_slice::<Value>(bytes)
                .map_err(|e| e.to_string())
                .and_then(|value| tasks::parse(&value))
                .map(Known::Tasks),
        ),
        exports::CONTRACT => Some(
            serde_json::from_slice::<Value>(bytes)
                .map_err(|e| e.to_string())
                .and_then(|value| exports::parse(&value))
                .map(Known::Exports),
        ),
        _ => None,
    };
    match known {
        Some(Ok(k)) => doc.known = Some(k),
        Some(Err(e)) => {
            doc.value = Err(format!("not {contract}: {e}"));
            return;
        }
        None => {}
    }
    // The parsed value is dropped here: what a reader keeps is the contract, the producer, the parsed body of a
    // contract grove knows, and (`Keep::Documents`) the bytes, parsed again only to print them.
    doc.value = Ok(());
}

/// What every document is read for: its `contract` and `producer`, as a JSON value reads them (the last of a
/// duplicated key; `null` is there). The rest is checked as JSON (`Checked`) and not kept.
struct Head {
    contract: Option<Value>,
    producer: Option<Value>,
}

impl<'de> serde::Deserialize<'de> for Head {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Head, D::Error> {
        struct Fields;
        impl<'de> serde::de::Visitor<'de> for Fields {
            type Value = Head;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a JSON object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Head, A::Error> {
                let mut head = Head {
                    contract: None,
                    producer: None,
                };
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "contract" => head.contract = Some(map.next_value()?),
                        "producer" => head.producer = Some(map.next_value()?),
                        _ => {
                            map.next_value::<Checked>()?;
                        }
                    }
                }
                Ok(head)
            }
        }
        deserializer.deserialize_map(Fields)
    }
}

/// A JSON value, checked as a value parse checks it and not kept: every value is read through `deserialize_any`,
/// so numbers (in range), strings (their escapes and UTF-8) and `serde_json`'s nesting limit are checked, where
/// skipping (`IgnoredAny`) checks only the syntax.
struct Checked;

impl<'de> serde::Deserialize<'de> for Checked {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Checked, D::Error> {
        deserializer.deserialize_any(Checked)
    }
}

impl<'de> serde::de::Visitor<'de> for Checked {
    type Value = Checked;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_bool<E>(self, _: bool) -> Result<Checked, E> {
        Ok(Checked)
    }
    fn visit_i64<E>(self, _: i64) -> Result<Checked, E> {
        Ok(Checked)
    }
    fn visit_u64<E>(self, _: u64) -> Result<Checked, E> {
        Ok(Checked)
    }
    fn visit_f64<E>(self, _: f64) -> Result<Checked, E> {
        Ok(Checked)
    }
    fn visit_str<E>(self, _: &str) -> Result<Checked, E> {
        Ok(Checked)
    }
    fn visit_unit<E>(self) -> Result<Checked, E> {
        Ok(Checked)
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Checked, A::Error> {
        while seq.next_element::<Checked>()?.is_some() {}
        Ok(Checked)
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Checked, A::Error> {
        while map.next_key::<Checked>()?.is_some() {
            map.next_value::<Checked>()?;
        }
        Ok(Checked)
    }
}

/// `NAME/MAJOR`: a lowercase name (letters, digits, `-`, `_`, `.`), a slash, and a whole number.
pub fn is_contract_name(text: &str) -> bool {
    let Some((name, major)) = text.split_once('/') else {
        return false;
    };
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.'))
        && !major.is_empty()
        && major.bytes().all(|b| b.is_ascii_digit())
        && (major == "0" || !major.starts_with('0'))
}

/// One document, read at `commit`.
#[derive(Debug, Clone)]
pub struct Document {
    /// The path in the tree.
    pub path: String,
    /// The blob's id: what a cache would be keyed by.
    pub blob: String,
    /// The commit it was read at: its subject.
    pub commit: String,
    /// `None` when it could not be read far enough to tell.
    pub contract: Option<String>,
    pub producer: Option<Producer>,
    /// Whether it was read (and is valid), or why it is unknown.
    pub value: Result<(), String>,
    /// The document's bytes as committed (`Keep::Documents` only, and only when it was read).
    pub raw: Option<Vec<u8>>,
    /// The parsed body, for a contract grove knows, when it is valid.
    pub known: Option<Known>,
    /// A notes document's tree, refs and lines (`notes`); `None` for a tree document.
    pub notes: Option<notes::Note>,
}

impl Document {
    /// The document, parsed again from its bytes, to print it; `None` when they were not kept. A document that was
    /// read is checked as this parse checks it (`Checked`), so it parses again; if it ever does not, the error is
    /// kept, never a `null`.
    pub fn document(&self) -> Option<serde_json::Result<Value>> {
        if let Some(note) = &self.notes {
            return Some(note.document());
        }
        self.raw.as_deref().map(serde_json::from_slice)
    }

    /// A notes document for `suffix` (`check-1`) about `commit`'s `tree`, not read yet.
    fn note(suffix: &str, commit: &str, tree: &str, contract: Option<String>) -> Document {
        Document {
            path: format!("{}{suffix}", notes::LOCAL),
            blob: String::new(),
            commit: commit.to_string(),
            contract,
            producer: None,
            value: Ok(()),
            raw: None,
            known: None,
            notes: Some(notes::Note {
                tree: tree.to_string(),
                ..notes::Note::default()
            }),
        }
    }

    /// What was not read in a document that was (a notes document's refs not read and invalid lines); empty for
    /// a tree document.
    pub fn problems(&self) -> Vec<String> {
        self.notes.as_ref().map(notes::Note::problems).unwrap_or_default()
    }

    /// Whether the document, or a part of it, is unknown.
    pub fn partial(&self) -> bool {
        self.value.is_err() || self.notes.as_ref().is_some_and(|n| !n.problems().is_empty())
    }

    /// The `exports/1` body, when this is a valid one.
    pub fn exports(&self) -> Option<&exports::Exports> {
        match &self.known {
            Some(Known::Exports(e)) => Some(e),
            _ => None,
        }
    }

    /// The valid `check/1` lines of a notes document.
    pub fn checks(&self) -> Vec<&check::Line> {
        self.notes.iter().flat_map(notes::Note::checks).collect()
    }

    /// A document at `entry` of `commit`, not read yet.
    fn at(entry: &crate::git::TreeEntry, commit: &str) -> Document {
        Document {
            path: entry.path.clone(),
            blob: entry.oid.clone(),
            commit: commit.to_string(),
            contract: None,
            producer: None,
            value: Err(String::new()),
            raw: None,
            known: None,
            notes: None,
        }
    }

    /// The fact's source: `facts:PATH` for a tree document, `notes:REF` for a notes document.
    pub fn source(&self) -> String {
        if self.notes.is_some() {
            format!("notes:{}", self.path)
        } else {
            format!("facts:{}", self.path)
        }
    }

    /// The `tasks/1` body, when this is a valid one.
    pub fn tasks(&self) -> Option<&tasks::Tasks> {
        match &self.known {
            Some(Known::Tasks(t)) => Some(t),
            _ => None,
        }
    }

    /// For a contract grove knows, one line about it as of `today`: `23 active, 2 to review`, `4 recipes, 1
    /// produces check/1`, `gate pass (platform-vm, run 7c1e, 2026-12-24)`.
    pub fn summary(&self, today: Date) -> Option<String> {
        if let Some(t) = self.tasks() {
            return Some(t.summary(today));
        }
        if let Some(e) = self.exports() {
            return Some(e.summary());
        }
        let checks = self.checks();
        (!checks.is_empty()).then(|| check::summary(checks))
    }
}

/// The bodies of the contracts grove knows (a notes document's `check/1` lines are in its `notes`).
#[derive(Debug, Clone)]
pub enum Known {
    Tasks(tasks::Tasks),
    Exports(exports::Exports),
}

/// Who wrote a document, as it says. Informational: shown, never trusted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Producer {
    pub tool: String,
    pub version: Option<String>,
}

impl Producer {
    fn of(value: &Value) -> Option<Producer> {
        let tool = value.get("tool")?.as_str()?.to_string();
        let version = value.get("version").and_then(Value::as_str).map(str::to_string);
        Some(Producer { tool, version })
    }

    /// `notebook-kit 3.3.0`.
    pub fn display(&self) -> String {
        match &self.version {
            Some(v) => format!("{} {v}", self.tool),
            None => self.tool.clone(),
        }
    }
}

/// A repository's facts at its main checkout's `HEAD`.
#[derive(Debug, Clone, Default)]
pub struct RepoFacts {
    /// `HEAD`'s commit; `None` when the repository has no commit yet (and so no facts).
    pub commit: Option<String>,
    pub documents: Vec<Document>,
}

impl RepoFacts {
    /// Whether any document is unknown (the command exits 3).
    pub fn partial(&self) -> bool {
        self.documents.iter().any(Document::partial)
    }
}

/// The facts of the repository whose main checkout is `repo`, at its `HEAD`, from `store`; only `contract`'s when
/// one is given. `Err`: `HEAD` or the store could not be read. An unborn `HEAD` (no commit yet) has no facts; a
/// `HEAD` git cannot resolve otherwise (a broken ref, an unreadable repository) is an error.
pub fn at_head(
    store: &dyn FactStore,
    repo: &Path,
    contract: Option<&str>,
    keep: Keep,
) -> Result<RepoFacts, String> {
    let commit = crate::git::rev_parse(repo, "HEAD^{commit}").map_err(|e| e.message)?;
    let Some(commit) = commit else {
        if crate::git::head_unborn(repo).map_err(|e| e.message)? {
            return Ok(RepoFacts::default());
        }
        return Err(format!("git rev-parse HEAD failed in {}", repo.display()));
    };
    let documents = store.documents(repo, &commit, contract, keep)?;
    Ok(RepoFacts {
        commit: Some(commit),
        documents,
    })
}

/// The facts of each repository (by main checkout) at its `HEAD`, read 8 at a time, in order.
pub fn at_heads(
    store: &dyn FactStore,
    repos: &[&Path],
    contract: Option<&str>,
    keep: Keep,
) -> Vec<Result<RepoFacts, String>> {
    crate::parallel::map(repos, |repo| at_head(store, repo, contract, keep))
}

/// Text from a document (or a path in a tree) for a person: each character that would hide, reorder or blank out
/// what they read (`asks::hides_text`: control, bidi and invisible characters) as `\u{XXXX}`, and a backslash as two,
/// so an escape cannot be faked.
pub fn shown(text: &str) -> String {
    text.chars()
        .fold(String::with_capacity(text.len()), |mut out, c| {
            if c == '\\' {
                out.push_str("\\\\");
            } else if crate::asks::hides_text(c) {
                use std::fmt::Write;
                let _ = write!(out, "\\u{{{:x}}}", u32::from(c));
            } else {
                out.push(c);
            }
            out
        })
}

/// JSON text (serde's, which escapes control characters and backslashes) for a person: each character it leaves raw
/// that would hide or reorder what they read (`asks::hides_text`: bidi and invisible characters) as a JSON escape
/// (`\u202e`, a surrogate pair above U+FFFF), so the text stays valid JSON with the same value.
pub fn shown_json(text: &str) -> String {
    text.chars()
        .fold(String::with_capacity(text.len()), |mut out, c| {
            // serde escapes a newline inside a string, so a raw one is the layout's.
            if c != '\n' && crate::asks::hides_text(c) {
                use std::fmt::Write;
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    let _ = write!(out, "\\u{unit:04x}");
                }
            } else {
                out.push(c);
            }
            out
        })
}

/// The regular files in a commit's tree, listed once (`git ls-tree -r`), to check a document's paths against.
#[derive(Debug, Clone, Default)]
pub struct Files(std::collections::HashSet<String>);

impl Files {
    /// The regular files at `commit` of the repository at `repo`, or why git could not list them.
    pub fn at(repo: &Path, commit: &str) -> Result<Files, String> {
        let entries = crate::git::tree_entries(repo, commit)
            .map_err(|e| e.message)?
            .ok_or_else(|| format!("git ls-tree {commit} failed in {}", repo.display()))?;
        Ok(Files(
            entries
                .into_iter()
                .filter(crate::git::TreeEntry::regular_file)
                .map(|e| e.path)
                .collect(),
        ))
    }

    /// Whether `path`, taken from a document, is one of them: the only way a document's path is ever used (§4). A
    /// path that is absolute, has empty, `.` or `..` parts, or holds a character that would hide or reorder what a
    /// person reads (`asks::hides_text`), or U+FFFD (what a name that is not UTF-8 is listed with), never is.
    pub fn has(&self, path: &str) -> bool {
        let plain = !path.is_empty()
            && !path.starts_with('/')
            && path
                .split('/')
                .all(|part| !part.is_empty() && part != "." && part != "..")
            && !path
                .chars()
                .any(|c| crate::asks::hides_text(c) || c == '\u{fffd}');
        plain && self.0.contains(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(bytes: &[u8]) -> Document {
        let mut d = Document {
            path: "x.facts.json".into(),
            blob: String::new(),
            commit: String::new(),
            contract: None,
            producer: None,
            value: Err(String::new()),
            raw: None,
            known: None,
            notes: None,
        };
        parse_into(&mut d, bytes);
        d
    }

    #[test]
    fn names() {
        assert!(is_facts_file("notebook/tasks/tasks.facts.json"));
        assert!(is_facts_file("a.facts.json"));
        assert!(!is_facts_file(".facts.json"));
        assert!(!is_facts_file("dir/.facts.json"));
        assert!(!is_facts_file("a.facts.json.bak"));
        assert!(is_contract_name("tasks/1"));
        assert!(is_contract_name("build-info/12"));
        for bad in [
            "tasks",
            "tasks/",
            "/1",
            "Tasks/1",
            "tasks/v1",
            "tasks/1/2",
            "tasks/01",
        ] {
            assert!(!is_contract_name(bad), "{bad}");
        }
    }

    #[test]
    fn unknown_documents() {
        assert_eq!(doc(b"{").value.unwrap_err().split(':').next(), Some("not JSON"));
        assert_eq!(doc(b"[]").value.unwrap_err(), "not a JSON object");
        assert_eq!(doc(b"{}").value.unwrap_err(), "no contract");
        assert_eq!(
            doc(br#"{"contract": 1}"#).value.unwrap_err(),
            "contract is not NAME/MAJOR"
        );
        let other = doc(br#"{"contract": "build/2", "producer": {"tool": "x"}}"#);
        assert!(other.value.is_ok());
        assert_eq!(other.contract.as_deref(), Some("build/2"));
        assert_eq!(other.producer.map(|p| p.display()), Some("x".into()));
        let bad = doc(br#"{"contract": "tasks/1"}"#);
        assert_eq!(bad.contract.as_deref(), Some("tasks/1"));
        assert!(bad.value.unwrap_err().starts_with("not tasks/1: "));
        // As a JSON value reads it: the last of a duplicated key, and null is a contract that is not NAME/MAJOR.
        let twice = doc(br#"{"contract": "x/1", "producer": {"tool": "a"}, "contract": "y/2"}"#);
        assert_eq!(twice.contract.as_deref(), Some("y/2"), "{:?}", twice.value);
        assert_eq!(
            doc(br#"{"contract": null}"#).value.unwrap_err(),
            "contract is not NAME/MAJOR"
        );
        // A string full of brackets is text, not nesting.
        let text = format!(r#"{{"contract": "deep/1", "d": "{}\"]"}}"#, "[".repeat(300));
        assert!(
            doc(text.as_bytes()).value.is_ok(),
            "{:?}",
            doc(text.as_bytes()).value
        );
    }

    /// What a value parse rejects, every document is unknown for, whatever its contract: numbers out of range, a
    /// lone surrogate escape, a string that is not UTF-8, and `serde_json`'s nesting limit (exactly where a full
    /// parse stops).
    #[test]
    fn invalid_json_is_unknown_whatever_the_contract() {
        let mut bad: Vec<Vec<u8>> = vec![
            br#"{"contract": "x/1", "d": 1e999}"#.to_vec(),
            br#"{"contract": "x/1", "d": -1e999}"#.to_vec(),
            br#"{"contract": "x/1", "d": "\ud800"}"#.to_vec(),
            br#"{"contract": "x/1", "\ud800": 1}"#.to_vec(),
            b"{\"contract\": \"x/1\", \"d\": \"\xff\"}".to_vec(),
            b"{\"contract\": \"x/1\", \"\xc3\": 1}".to_vec(),
        ];
        for depth in [126, 127, 128, 129, 200] {
            // The document itself is one level: `depth` levels in all.
            let inner = depth - 1;
            let text = format!(
                r#"{{"contract": "x/1", "d": {}0{}}}"#,
                "[".repeat(inner),
                "]".repeat(inner)
            );
            let full = serde_json::from_slice::<Value>(text.as_bytes());
            let read = doc(text.as_bytes());
            assert_eq!(
                full.is_ok(),
                read.value.is_ok(),
                "{depth} levels: {:?}",
                read.value
            );
            if full.is_err() {
                bad.push(text.into_bytes());
            }
        }
        // 127 levels read, 128 do not.
        assert_eq!(bad.len(), 6 + 3);
        for bytes in &bad {
            assert!(serde_json::from_slice::<Value>(bytes).is_err());
            let read = doc(bytes);
            let reason = read.value.unwrap_err();
            assert!(
                reason.starts_with("not JSON: "),
                "{}: {reason}",
                String::from_utf8_lossy(bytes)
            );
        }
        // Not an object, invalid all the same.
        for bytes in [&b"1e999"[..], br#""\ud800""#, b"[\"\xff\"]"] {
            assert!(doc(bytes).value.unwrap_err().starts_with("not JSON: "));
        }
        // What is valid still reads: escapes, a pair of surrogates, big and small numbers.
        let fine = doc(
            r#"{"contract": "x/1", "d": ["\ud83d\ude00", "\u00e9\n", 1e308, -0, 18446744073709551616, "é"]}"#
                .as_bytes(),
        );
        assert!(fine.value.is_ok(), "{:?}", fine.value);
    }

    #[test]
    fn shows_hidden_characters() {
        assert_eq!(shown("plain/path.md"), "plain/path.md");
        assert_eq!(shown("a\u{1b}[31m\u{202e}b"), "a\\u{1b}[31m\\u{202e}b");
        assert_eq!(shown("a\\u{1b}"), "a\\\\u{1b}");
    }

    #[test]
    fn json_stays_json() {
        let value = serde_json::json!({"t": "a \"q\" \\ \u{1b} \u{202e} \u{e0041}"});
        let text = shown_json(&serde_json::to_string(&value).unwrap());
        assert_eq!(text, r#"{"t":"a \"q\" \\ \u001b \u202e \udb40\udc41"}"#);
        assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap(), value);
        let pretty = serde_json::to_string_pretty(&value).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&shown_json(&pretty)).unwrap(),
            value
        );
    }

    #[test]
    fn plain_paths_only() {
        // Each is in the tree's list, and still never used.
        for bad in [
            "",
            "/etc/passwd",
            "../x",
            "a/../b",
            "a//b",
            "./a",
            "a\nb",
            "a\u{202e}b",
            "a\u{fffd}b",
        ] {
            let files = Files([bad.to_string()].into_iter().collect());
            assert!(!files.has(bad), "{bad:?}");
        }
    }
}
