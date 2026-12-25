//! Step 2's store (`docs/concepts/commit-facts.md` §2): facts about a commit's **tree**, in git notes. Every
//! `refs/notes/facts/NAME-MAJOR` and `refs/notes/remotes/REMOTE/facts/NAME-MAJOR` is listed (`git for-each-ref`);
//! the suffix names the contract (`check-1` is `check/1`). For the commit's tree, each ref's note blob is found with
//! `git notes --ref REF list TREE` and read with `git cat-file blob`, all with `GIT_NO_LAZY_FETCH=1` and
//! `GIT_NO_REPLACE_OBJECTS=1`, and none in a partial clone with a git before 2.45 (`git.rs`).
//! The lines of the local ref and of every remote ref of one name are joined, identical lines once, into one
//! document per name, which lists the refs that held each line.
//!
//! Caps, as the tree store's: a note blob over 1 MiB is not read; at most [`MAX_REFS`] refs are read; the
//! repository's byte budget ([`super::MAX_BYTES`]) is shared with the tree's documents. Each line is checked on its
//! own: an invalid line gives nothing and is a problem (the read is partial), the others still count. A name that
//! is not `NAME-MAJOR` is a document of its own, unknown, and read no further. Nothing here writes: no `git notes
//! merge`, `add` or `append`.

use std::path::Path;

use serde_json::{Value, json};

use super::{Budget, Document, Keep, Producer, SIZE_CAP, check};

/// The prefix of the local facts notes refs.
pub const LOCAL: &str = "refs/notes/facts/";
/// The prefix of the remote-tracking notes refs (`refs/notes/remotes/REMOTE/facts/NAME`).
pub const REMOTES: &str = "refs/notes/remotes/";
/// At most this many notes refs of a repository are read; the rest are problems (§2).
pub const MAX_REFS: usize = 64;
/// The path of the one document for the refs past [`MAX_REFS`].
pub const PAST_CAP: &str = "refs/notes/facts/*";
/// At most this many invalid lines of a document are named; the rest are counted.
pub const MAX_INVALID: usize = 10;
/// The reason for a note past the repository's byte budget.
pub const TOO_LARGE: &str = "not read: the repository's facts pass 8 MiB";
/// The reason for a note blob over [`SIZE_CAP`].
pub const NOTE_OVER_CAP: &str = "note over 1 MiB";

/// A notes ref, parsed: which name it is for, and who holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ref {
    /// The whole ref: `refs/notes/remotes/origin/facts/check-1`.
    pub name: String,
    /// `check-1`: the part after `facts/`.
    pub suffix: String,
    /// `local`, or the remote's name.
    pub holder: String,
    /// The notes ref's commit.
    pub commit: String,
}

/// One ref's part in a document: the ref, and its note blob on the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub notes_ref: Ref,
    pub blob: String,
}

/// One line of a note, as joined across refs.
#[derive(Debug, Clone)]
pub struct Line {
    /// Who held it: `local`, `origin`, … (in the order the refs were read: local first).
    pub held_by: Vec<String>,
    /// Where it was first read: `refs/notes/facts/check-1 line 2`.
    pub at: String,
    /// The line's bytes (`Keep::Documents` only).
    pub raw: Option<Vec<u8>>,
    /// Whether it is valid, or why not.
    pub value: Result<(), String>,
    /// The parsed `check/1` line, for a valid one in a `check-1` ref.
    pub check: Option<check::Line>,
}

/// What a notes document holds beyond [`Document`]'s fields: the tree, the refs, the lines and the problems.
#[derive(Debug, Clone, Default)]
pub struct Note {
    /// The tree the notes are on: the commit's `^{tree}`.
    pub tree: String,
    pub refs: Vec<Held>,
    pub lines: Vec<Line>,
    /// A ref whose note could not be read: `REF: why`.
    pub unread: Vec<String>,
    /// While the refs are joined: each line's bytes, to its index in `lines` (one lookup per line, not a scan).
    joined: std::collections::HashMap<Vec<u8>, usize>,
    /// While the refs are joined: the blobs already read, whose bytes count once against the budget.
    read: std::collections::HashSet<String>,
}

impl Note {
    /// A note on `tree`, nothing read yet.
    pub fn on(tree: &str) -> Note {
        Note {
            tree: tree.to_string(),
            ..Note::default()
        }
    }

    /// The valid `check/1` lines.
    pub fn checks(&self) -> impl Iterator<Item = &check::Line> {
        self.lines.iter().filter_map(|l| l.check.as_ref())
    }

    /// Every problem: refs not read, then invalid lines (`REF line N: why`).
    /// Past [`MAX_INVALID`] invalid lines, the rest are counted in one: `N more invalid lines`.
    pub fn problems(&self) -> Vec<String> {
        let mut invalid = self.lines.iter().filter(|l| l.value.is_err());
        let mut problems = self.unread.clone();
        problems.extend(
            invalid
                .by_ref()
                .take(MAX_INVALID)
                .filter_map(|l| l.value.as_ref().err().map(|why| format!("{}: {why}", l.at))),
        );
        let more = invalid.count();
        if more > 0 {
            problems.push(format!("{more} more invalid lines"));
        }
        problems
    }

    /// The note as `grove facts` prints it: the tree, the refs, and each line parsed, with who held it.
    pub fn document(&self) -> serde_json::Result<Value> {
        let refs: Vec<Value> = self
            .refs
            .iter()
            .map(|h| {
                json!({
                    "ref": h.notes_ref.name,
                    "held_by": h.notes_ref.holder,
                    "commit": h.notes_ref.commit,
                    "blob": h.blob,
                })
            })
            .collect();
        let mut lines = Vec::with_capacity(self.lines.len());
        for l in &self.lines {
            let line = match (&l.value, &l.raw) {
                (Ok(()), Some(raw)) => {
                    json!({ "held_by": l.held_by, "line": serde_json::from_slice::<Value>(raw)? })
                }
                (Ok(()), None) => json!({ "held_by": l.held_by }),
                (Err(why), _) => json!({ "held_by": l.held_by, "at": l.at, "unknown": why }),
            };
            lines.push(line);
        }
        Ok(json!({ "tree": self.tree, "refs": refs, "lines": lines }))
    }
}

/// `check-1` → `check/1`: `NAME-MAJOR`, split at the last `-`, as a contract name.
pub fn contract_of(suffix: &str) -> Option<String> {
    let (name, major) = suffix.rsplit_once('-')?;
    let contract = format!("{name}/{major}");
    super::is_contract_name(&contract).then_some(contract)
}

/// The order refs are read in, before their names: `check-1` first, then other `NAME-MAJOR` names, then the rest, so
/// a cap drops what grove can least use first.
pub fn rank(suffix: &str) -> (bool, bool) {
    let known = contract_of(suffix);
    (known.as_deref() != Some(check::CONTRACT), known.is_none())
}

/// A facts notes ref: `refs/notes/facts/X` (held by `local`) or `refs/notes/remotes/REMOTE/facts/X`.
pub fn parse_ref(name: &str, commit: &str) -> Option<Ref> {
    let (holder, suffix) = if let Some(suffix) = name.strip_prefix(LOCAL) {
        ("local".to_string(), suffix)
    } else {
        // At the first `/facts/`: a remote ref's own `facts/` part (`refs/notes/facts/a/facts/b` fetched) stays in
        // the suffix, which is then not `NAME-MAJOR`.
        let rest = name.strip_prefix(REMOTES)?;
        let at = rest.find("/facts/")?;
        (rest[..at].to_string(), &rest[at + "/facts/".len()..])
    };
    // A remote named `local` would be taken for the local refs (whose holder is `local`): its refs are not read.
    let remote_named_local = holder == "local" && !name.starts_with(LOCAL);
    (!holder.is_empty() && !suffix.is_empty() && !remote_named_local).then(|| Ref {
        name: name.to_string(),
        suffix: suffix.to_string(),
        holder,
        commit: commit.to_string(),
    })
}

/// Every facts notes ref of the repository at `repo`, parsed, in ref order (local refs first). `Err`: git could
/// not list them.
pub fn refs(repo: &Path) -> Result<Vec<Ref>, String> {
    // A partial clone that an old git could fetch into is not read: say why (`git.rs`).
    if let Some(reason) = crate::git::not_read(repo).map_err(|e| e.message)? {
        return Err(reason);
    }
    let listed = crate::git::notes_refs(repo)
        .map_err(|e| e.message)?
        .ok_or_else(|| format!("git for-each-ref refs/notes failed in {}", repo.display()))?;
    Ok(listed
        .iter()
        .filter_map(|(commit, name)| parse_ref(name, commit))
        .collect())
}

/// The notes documents about `commit`'s tree, one per name, in name order: only `contract`'s when one is given
/// (and those whose name is not `NAME-MAJOR`, which are unknown).
pub(super) fn documents(
    repo: &Path,
    commit: &str,
    contract: Option<&str>,
    keep: Keep,
    budget: &mut Budget,
) -> Result<Vec<Document>, String> {
    let mut all = refs(repo)?;
    // Most repositories have no facts notes: one `for-each-ref`, and nothing more.
    if all.is_empty() {
        return Ok(Vec::new());
    }
    let tree = crate::git::rev_parse(repo, &format!("{commit}^{{tree}}"))
        .map_err(|e| e.message)?
        .ok_or_else(|| format!("git rev-parse {commit}^{{tree}} failed in {}", repo.display()))?;
    // In `rank`'s order (`check-1` first, so the cap drops what grove can least use), then by name; local first,
    // then remotes in ref order.
    all.sort_by(|a, b| {
        let remote = |r: &Ref| !r.name.starts_with(LOCAL);
        (rank(&a.suffix), &a.suffix, remote(a), &a.name).cmp(&(
            rank(&b.suffix),
            &b.suffix,
            remote(b),
            &b.name,
        ))
    });
    let mut documents: Vec<Document> = Vec::new();
    // Each name's document, by suffix: one lookup per ref.
    let mut by_name: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    // The refs looked at so far (of the contract asked for, or whose name cannot tell): past [`MAX_REFS`] the rest
    // are counted, and said once, with no document each.
    let (mut n, mut past) = (0usize, 0usize);
    for r in all {
        let wanted = contract_of(&r.suffix);
        if let (Some(c), Some(w)) = (contract, wanted.as_deref()) {
            if c != w {
                continue;
            }
        }
        if n >= MAX_REFS {
            past += 1;
            continue;
        }
        n += 1;
        let doc_at = *by_name.entry(r.suffix.clone()).or_insert_with(|| {
            documents.push(Document::note(&r.suffix, commit, &tree, wanted.clone()));
            documents.len() - 1
        });
        let doc = &mut documents[doc_at];
        if wanted.is_none() {
            // Read no further (§2).
            doc.value = Err("not NAME-MAJOR: not read".into());
            continue;
        }
        let note = doc.notes.as_mut().expect("a notes document");
        let is_check = wanted.as_deref() == Some(check::CONTRACT);
        if let Some(blob) = read_ref(repo, &tree, &r, note, is_check, budget)? {
            if doc.blob.is_empty() {
                doc.blob = blob;
            }
            if doc.producer.is_none() {
                doc.producer = doc.notes.as_ref().and_then(note_producer);
            }
        }
    }
    for note in documents.iter_mut().filter_map(|d| d.notes.as_mut()) {
        // What joining needed is dropped; the bytes are kept only to print them.
        note.joined = std::collections::HashMap::new();
        note.read = std::collections::HashSet::new();
        if keep == Keep::Parsed {
            for l in &mut note.lines {
                l.raw = None;
            }
        }
    }
    if past > 0 {
        // One document for all the refs past the cap: `refs/notes/facts/*`, unknown.
        let mut doc = Document::note("*", commit, &tree, None);
        doc.value = Err(format!("not read: {past} notes refs past the first {MAX_REFS}"));
        documents.push(doc);
    }
    // A name with no note on this tree, and nothing unread, has no document; one not NAME-MAJOR is always listed.
    documents.retain(|d| {
        d.value.is_err()
            || d.notes
                .as_ref()
                .is_some_and(|n| !n.refs.is_empty() || !n.unread.is_empty())
    });
    Ok(documents)
}

/// Read `r`'s note on `tree` into `note`: its blob, when it has one (a problem when it could not be read). `Err`: git
/// could not be run.
fn read_ref(
    repo: &Path,
    tree: &str,
    r: &Ref,
    note: &mut Note,
    is_check: bool,
    budget: &mut Budget,
) -> Result<Option<String>, String> {
    let blob = match crate::git::note_blob(repo, &r.name, tree) {
        Ok(Ok(Some(blob))) => blob,
        Ok(Ok(None)) => return Ok(None),
        Ok(Err(why)) => {
            note.unread.push(format!("{}: {why}", r.name));
            return Ok(None);
        }
        Err(e) => return Err(e.message),
    };
    note.refs.push(Held {
        notes_ref: r.clone(),
        blob: blob.clone(),
    });
    let unread = |note: &mut Note, why: &str| note.unread.push(format!("{}: {why}", r.name));
    // A blob another ref of this name holds too (a fetched ref equal to the local one) was read: its lines gain
    // this holder, and its bytes are not counted again.
    let again = note.read.contains(&blob);
    if again {
        match crate::git::blob_by_id(repo, &blob) {
            Ok(Some(bytes)) => join_lines(note, r, &bytes, is_check),
            Ok(None) => unread(note, &format!("git cat-file blob {blob} failed")),
            Err(e) => return Err(e.message),
        }
        return Ok(Some(blob));
    }
    if budget.full {
        unread(note, TOO_LARGE);
        return Ok(Some(blob));
    }
    let size = match crate::git::object_size(repo, &blob) {
        Ok(Some(size)) => size,
        Ok(None) => {
            unread(note, &format!("git cat-file -s {blob} failed"));
            return Ok(Some(blob));
        }
        Err(e) => return Err(e.message),
    };
    if size > SIZE_CAP {
        unread(note, NOTE_OVER_CAP);
        return Ok(Some(blob));
    }
    if budget.used + size > super::MAX_BYTES {
        budget.full = true;
        unread(note, TOO_LARGE);
        return Ok(Some(blob));
    }
    budget.used += size;
    match crate::git::blob_by_id(repo, &blob) {
        Ok(Some(bytes)) => {
            join_lines(note, r, &bytes, is_check);
            note.read.insert(blob.clone());
        }
        Ok(None) => unread(note, &format!("git cat-file blob {blob} failed")),
        Err(e) => return Err(e.message),
    }
    Ok(Some(blob))
}

/// The first valid line's producer.
fn note_producer(note: &Note) -> Option<Producer> {
    note.checks().find_map(|l| {
        let (tool, version) = l.producer.as_deref()?.split_once(' ')?;
        Some(Producer {
            tool: tool.into(),
            version: Some(version.into()),
        })
    })
}

/// Add `bytes`' lines, read from `r`, to `note`: a line already there (the same bytes) gains a holder.
fn join_lines(note: &mut Note, r: &Ref, bytes: &[u8], is_check: bool) {
    for (i, raw) in bytes.split(|&b| b == b'\n').enumerate() {
        let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
        if raw.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        if let Some(&at) = note.joined.get(raw) {
            let seen = &mut note.lines[at];
            if !seen.held_by.contains(&r.holder) {
                seen.held_by.push(r.holder.clone());
            }
            continue;
        }
        note.joined.insert(raw.to_vec(), note.lines.len());
        let (value, check) = match serde_json::from_slice::<Value>(raw) {
            Err(e) => (Err(format!("not JSON: {e}")), None),
            Ok(v) if is_check => match check::parse(&v) {
                Ok(line) => (Ok(()), Some(line)),
                Err(why) => (Err(format!("not {}: {why}", check::CONTRACT)), None),
            },
            Ok(Value::Object(_)) => (Ok(()), None),
            Ok(_) => (Err("not a JSON object".into()), None),
        };
        note.lines.push(Line {
            held_by: vec![r.holder.clone()],
            at: format!("{} line {}", r.name, i + 1),
            raw: Some(raw.to_vec()),
            value,
            check,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_identical_lines_once() {
        let mut note = Note::default();
        let local = parse_ref("refs/notes/facts/x-1", "c").unwrap();
        let origin = parse_ref("refs/notes/remotes/origin/facts/x-1", "d").unwrap();
        // Many distinct lines, as a note near the cap holds: each is looked up, never scanned for.
        let many = (0..50_000).fold(String::new(), |mut out, i| {
            use std::fmt::Write;
            let _ = writeln!(out, "{{\"a\":{i}}}");
            out
        });
        join_lines(&mut note, &local, many.as_bytes(), false);
        join_lines(&mut note, &origin, b"{\"a\":7}\r\n\n  \n{\"b\":1}\n", false);
        assert_eq!(note.lines.len(), 50_001);
        assert_eq!(note.lines[7].held_by, ["local", "origin"]);
        assert_eq!(note.lines[50_000].held_by, ["origin"]);
        assert_eq!(
            note.lines[50_000].at,
            "refs/notes/remotes/origin/facts/x-1 line 4"
        );
    }

    #[test]
    fn names_ten_invalid_lines_and_counts_the_rest() {
        let mut note = Note::default();
        let local = parse_ref("refs/notes/facts/check-1", "c").unwrap();
        let lines = (0..25).fold(String::new(), |mut out, i| {
            use std::fmt::Write;
            let _ = writeln!(out, "not json {i}");
            out
        });
        join_lines(&mut note, &local, lines.as_bytes(), true);
        let problems = note.problems();
        assert_eq!(problems.len(), MAX_INVALID + 1, "{problems:?}");
        assert!(
            problems[0].starts_with("refs/notes/facts/check-1 line 1: not JSON"),
            "{problems:?}"
        );
        assert_eq!(problems[MAX_INVALID], "15 more invalid lines");
    }

    #[test]
    fn names() {
        assert_eq!(contract_of("check-1").as_deref(), Some("check/1"));
        assert_eq!(contract_of("build-info-12").as_deref(), Some("build-info/12"));
        for bad in ["check", "check-", "-1", "Check-1", "check-01", "a/b-1"] {
            assert_eq!(contract_of(bad), None, "{bad}");
        }
        let local = parse_ref("refs/notes/facts/check-1", "c").unwrap();
        assert_eq!(
            (local.holder.as_str(), local.suffix.as_str()),
            ("local", "check-1")
        );
        let remote = parse_ref("refs/notes/remotes/up/stream/facts/check-1", "c").unwrap();
        // (A remote whose name holds `/facts/` is read as a shorter one with a suffix that is not NAME-MAJOR.)
        assert_eq!(
            (remote.holder.as_str(), remote.suffix.as_str()),
            ("up/stream", "check-1")
        );
        assert_eq!(parse_ref("refs/notes/remotes/origin/other", "c"), None);
        // A remote named `local` is not the local refs; a fetched `facts/a/facts/x-1` keeps its own `facts/`.
        assert_eq!(parse_ref("refs/notes/remotes/local/facts/check-1", "c"), None);
        let nested = parse_ref("refs/notes/remotes/origin/facts/a/facts/check-1", "c").unwrap();
        assert_eq!(
            (nested.holder.as_str(), nested.suffix.as_str()),
            ("origin", "a/facts/check-1")
        );
        assert_eq!(contract_of(&nested.suffix), None);
        assert_eq!(parse_ref("refs/notes/commits", "c"), None);
    }
}
