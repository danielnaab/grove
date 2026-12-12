//! Landing plans (`landing-plan/1`, asst's `asst land --plan`) and their landing records: the plan files read from
//! the plans checkout's `HEAD` tree (Decision 5 of the inbox note), and beside each in the working tree its
//! signature `ID.md.sig` and the lander's `ID.outcome.json`. See `tests/contracts/README.md`.
//!
//! A plan is a Markdown file holding exactly one ```` ```toml ```` block; grove reads the block leniently (what the
//! inbox shows: id, created, expires, the entries) and leaves judging it to the lander. A file with no such block
//! is not a plan (an index). The signature is not verified here: the lander verifies it against the root's
//! release signers, and grove's plan steps run the lander. An outcome counts only when its digest is the plan's.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::Deserialize;

/// The signature namespace of a landing plan (`ssh-keygen -Y sign -n landing-plan`).
pub const NAMESPACE: &str = "landing-plan";

#[derive(Debug, Clone)]
pub struct Plan {
    pub id: String,
    /// The plan file in the working tree.
    pub path: PathBuf,
    pub created: Option<SystemTime>,
    /// When the plan was written: `created`, else when its file was last committed. `None`: neither is known.
    pub written: Option<SystemTime>,
    pub expires: SystemTime,
    /// SHA-256 of the plan at `HEAD`, as lowercase hex.
    pub sha256: String,
    /// The working tree's file is byte-identical to the `HEAD` blob.
    pub matches_head: bool,
    pub entries: Vec<Entry>,
    /// `ID.md.sig` is beside the plan.
    pub signed: bool,
    pub outcome: Option<Outcome>,
}

impl Plan {
    /// Every entry landed, by the lander's last real run of this plan.
    pub fn complete(&self) -> bool {
        self.outcome.as_ref().is_some_and(Outcome::complete)
    }

    pub fn expired(&self, now: SystemTime) -> bool {
        now >= self.expires
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub kind: String,
    pub repo: String,
    /// As the lander renders it: `merge HOST/OWNER/NAME#PR main -> SHA12`, `tag HOST/OWNER/NAME vX.Y.Z at SHA12`.
    pub text: String,
    /// A tag entry's `TAG at SHA12`.
    pub tag: Option<String>,
    /// A tag entry's tag and the full commit it names.
    pub tags: Option<(String, String)>,
    /// A merge entry's pull request, base branch and head commit.
    pub merge: Option<MergeEntry>,
}

/// What a merge entry lands: pull request `pr` of the entry's repository, its `head` commit (in full, as the plan
/// names it) onto the branch `base`. Only a well-formed entry has one: `pr` above 0, `head` 40 hex digits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeEntry {
    pub pr: u64,
    pub base: String,
    pub head: String,
}

/// The lander's outcome file (`outcome: 1`, asst's `PlanReport`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// SHA-256 of the outcome file, as hex.
    pub sha256: String,
    pub signer: Option<String>,
    /// Entries landed: `done`, `merged` or `tagged`.
    pub landed: usize,
    pub of: usize,
    pub stopped: Option<String>,
    /// The plan's own reasons (signature, expiry, schema), when the lander refused it.
    pub reasons: Vec<String>,
}

impl Outcome {
    pub fn complete(&self) -> bool {
        self.reasons.is_empty() && self.of > 0 && self.landed == self.of
    }
}

/// Every plan under `dir` (a directory inside a git checkout), read from that checkout's `HEAD`. Plans that cannot
/// be read are reasons; the rest are still returned.
pub fn plans(dir: &Path) -> Result<(Vec<Plan>, Vec<String>), String> {
    let shown = dir.display();
    let toplevel = crate::git::toplevel(dir)
        .ok()
        .flatten()
        .ok_or_else(|| format!("{shown} is not in a git checkout"))?;
    let canonical = crate::git::canonical(dir);
    let prefix = canonical
        .strip_prefix(&toplevel)
        .map_err(|_| format!("{shown} is not inside {}", toplevel.display()))?
        .to_path_buf();
    let files = crate::git::ls_tree(&toplevel, "HEAD", &prefix).map_err(|e| e.message)?;
    let mut plans = Vec::new();
    let mut problems = Vec::new();
    for file in files
        .iter()
        .filter(|f| Path::new(f).extension().is_some_and(|e| e == "md"))
    {
        let Some(bytes) = crate::git::blob(&toplevel, "HEAD", file).map_err(|e| e.message)? else {
            continue;
        };
        let path = toplevel.join(file);
        match read(&path, &bytes) {
            Ok(Some(mut plan)) => {
                if plan.written.is_none() {
                    plan.written = crate::git::path_committed(&toplevel, "HEAD", file).ok().flatten();
                }
                plans.push(plan);
            }
            Ok(None) => {}
            Err(e) => problems.push(format!("{file}: {e}")),
        }
    }
    Ok((plans, problems))
}

/// One plan from its `HEAD` bytes, and what lies beside it in the working tree. `None`: not a plan.
fn read(path: &Path, head: &[u8]) -> Result<Option<Plan>, String> {
    let text = String::from_utf8_lossy(head);
    let Some(block) = toml_block(&text)? else {
        return Ok(None);
    };
    let parsed = parse(&block)?;
    let stem = path
        .file_name()
        .map(|n| n.to_string_lossy().trim_end_matches(".md").to_string())
        .unwrap_or_default();
    let sha256 = crate::inbox::digest(head);
    let matches_head = std::fs::read(path).is_ok_and(|b| b == head);
    let signed = PathBuf::from(format!("{}.sig", path.display())).is_file();
    let outcome_file = path.with_file_name(format!("{stem}.outcome.json"));
    let outcome = match std::fs::read(&outcome_file) {
        Ok(bytes) => {
            let outcome = outcome(&bytes).map_err(|e| format!("{stem}.outcome.json: {e}"))?;
            // An outcome of other bytes than these is not this plan's.
            outcome
                .1
                .filter(|d| d == &format!("sha256:{sha256}"))
                .map(|_| outcome.0)
        }
        Err(_) => None,
    };
    Ok(Some(Plan {
        id: parsed.id.unwrap_or(stem),
        path: path.to_path_buf(),
        created: parsed.created,
        written: parsed.created,
        expires: parsed.expires,
        sha256,
        matches_head,
        entries: parsed.entries,
        signed,
        outcome,
    }))
}

/// The one ```` ```toml ```` block: `None` when there is none (not a plan), an error when there are several.
fn toml_block(text: &str) -> Result<Option<String>, String> {
    let mut blocks = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let Some(rest) = line.strip_prefix("```toml") else {
            continue;
        };
        if !rest.trim().is_empty() {
            continue;
        }
        let body: Vec<&str> = lines.by_ref().take_while(|l| l.trim_end() != "```").collect();
        blocks.push(body.join("\n"));
    }
    match blocks.len() {
        0 => Ok(None),
        1 => Ok(blocks.pop()),
        n => Err(format!("a plan holds exactly one ```toml block (found {n})")),
    }
}

#[derive(Debug)]
struct Parsed {
    id: Option<String>,
    created: Option<SystemTime>,
    expires: SystemTime,
    entries: Vec<Entry>,
}

fn parse(block: &str) -> Result<Parsed, String> {
    let table: toml::Table =
        toml::from_str(block).map_err(|e| format!("the toml block does not parse: {e}"))?;
    match table.get("plan").and_then(toml::Value::as_integer) {
        Some(1) => {}
        Some(n) => {
            return Err(format!(
                "landing-plan/{n} is newer than grove reads (landing-plan/1)"
            ));
        }
        None => return Err("`plan = 1` is missing".into()),
    }
    let time = |key: &str| table.get(key).and_then(toml::Value::as_datetime).and_then(utc);
    let expires = time("expires").ok_or("`expires` is missing, or has no UTC offset")?;
    let entries = table
        .get("entry")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .map(entry)
        .collect();
    Ok(Parsed {
        id: table.get("id").and_then(toml::Value::as_str).map(str::to_string),
        created: time("created"),
        expires,
        entries,
    })
}

/// One entry, rendered as the lander renders it (asst's `describe`). Fields grove does not know are ignored.
fn entry(value: &toml::Value) -> Entry {
    let s = |key: &str| {
        value
            .get(key)
            .and_then(toml::Value::as_str)
            .unwrap_or("?")
            .to_string()
    };
    let short = |sha: &str| sha[..sha.len().min(12)].to_string();
    let kind = s("kind");
    let repo = s("repo");
    let tags = (kind == "tag").then(|| (s("tag"), s("sha")));
    let mut merge = None;
    let (text, tag) = match kind.as_str() {
        "merge" => {
            let pr = value.get("pr").and_then(toml::Value::as_integer).unwrap_or(0);
            let base = value
                .get("base")
                .and_then(|b| b.get("ref"))
                .and_then(toml::Value::as_str);
            let head = value
                .get("head")
                .and_then(|h| h.get("sha"))
                .and_then(toml::Value::as_str);
            if let (Ok(pr @ 1..), Some(base), Some(head)) = (u64::try_from(pr), base, head)
                && is_sha(head)
                && !base.is_empty()
            {
                merge = Some(MergeEntry {
                    pr,
                    base: base.to_string(),
                    head: head.to_string(),
                });
            }
            (
                format!(
                    "merge {repo}#{pr} {} -> {}",
                    base.unwrap_or("?"),
                    short(head.unwrap_or("?"))
                ),
                None,
            )
        }
        "tag" => {
            let at = format!("{} at {}", s("tag"), short(&s("sha")));
            (format!("tag {repo} {at}"), Some(at))
        }
        other => (format!("{other} {repo}"), None),
    };
    Entry {
        kind,
        repo,
        text,
        tag,
        tags,
        merge,
    }
}

/// A full commit id: 40 hex digits.
pub fn is_sha(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A TOML offset date-time in UTC. A local time (no offset) is not a time grove can compare.
fn utc(at: &toml::value::Datetime) -> Option<SystemTime> {
    let (date, time, offset) = (at.date?, at.time?, at.offset?);
    let local = crate::output::parse_timestamp(&format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        date.year, date.month, date.day, time.hour, time.minute, time.second
    ))?;
    let minutes = match offset {
        toml::value::Offset::Z => 0,
        toml::value::Offset::Custom { minutes } => i64::from(minutes),
    };
    let shift = Duration::from_secs(minutes.unsigned_abs() * 60);
    // Local time = UTC + offset, so UTC = local - offset.
    if minutes >= 0 {
        local.checked_sub(shift)
    } else {
        local.checked_add(shift)
    }
}

#[derive(Deserialize)]
struct OutcomeDocument {
    outcome: u64,
    #[serde(default)]
    digest: Option<String>,
    #[serde(default)]
    signer: Option<String>,
    #[serde(default)]
    reasons: Vec<String>,
    #[serde(default)]
    entries: Vec<OutcomeEntry>,
    #[serde(default)]
    stopped: Option<String>,
}

#[derive(Deserialize)]
struct OutcomeEntry {
    #[serde(default)]
    action: String,
}

/// An outcome file, and the plan digest it names (`sha256:HEX`).
fn outcome(bytes: &[u8]) -> Result<(Outcome, Option<String>), String> {
    let doc: OutcomeDocument = serde_json::from_slice(bytes).map_err(|e| format!("not an outcome: {e}"))?;
    if doc.outcome != 1 {
        return Err(format!(
            "outcome {} is newer than grove reads (outcome 1)",
            doc.outcome
        ));
    }
    let landed = doc
        .entries
        .iter()
        .filter(|e| matches!(e.action.as_str(), "done" | "merged" | "tagged"))
        .count();
    Ok((
        Outcome {
            sha256: crate::inbox::digest(bytes),
            signer: doc.signer,
            landed,
            of: doc.entries.len(),
            stopped: doc.stopped,
            reasons: doc.reasons,
        },
        doc.digest,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!(
            "{}/tests/contracts/landing-plan-1/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    #[test]
    fn golden_plan() {
        let text = String::from_utf8(fixture("2026-11-29-tool-0.7.0.md")).unwrap();
        let block = toml_block(&text).unwrap().unwrap();
        let plan = parse(&block).unwrap();
        assert_eq!(plan.id.as_deref(), Some("2026-11-29-tool-0.7.0"));
        // 10:00 at -06:00 is 16:00 UTC.
        assert_eq!(crate::output::timestamp(plan.expires), "2026-11-30T16:00:00Z");
        assert_eq!(
            plan.created.map(crate::output::timestamp).as_deref(),
            Some("2026-11-29T10:00:00Z")
        );
        let texts: Vec<&str> = plan.entries.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "merge github.com/example/tool#5 main -> aaaaaaaaaaaa",
                "tag github.com/example/tool v0.7.0 at aaaaaaaaaaaa"
            ]
        );
        assert_eq!(plan.entries[1].tag.as_deref(), Some("v0.7.0 at aaaaaaaaaaaa"));
        let merge = plan.entries[0].merge.as_ref().unwrap();
        assert_eq!((merge.pr, merge.base.as_str()), (5, "main"));
        assert_eq!(merge.head.len(), 40);
        assert_eq!(plan.entries[1].merge, None);
    }

    #[test]
    fn not_a_plan_and_bad_plans() {
        assert_eq!(toml_block("# index\n\nno blocks\n").unwrap(), None);
        assert!(
            toml_block("```toml\nplan = 1\n```\n```toml\nplan = 1\n```\n")
                .unwrap_err()
                .contains("found 2")
        );
        assert!(parse("plan = 2\n").unwrap_err().contains("landing-plan/2"));
        assert!(
            parse("plan = 1\nexpires = 2026-11-30T10:00:00\n")
                .unwrap_err()
                .contains("UTC offset")
        );
        assert!(
            parse("plan = [")
                .unwrap_err()
                .starts_with("the toml block does not parse")
        );
    }

    #[test]
    fn golden_outcome() {
        let (outcome, digest) = outcome(&fixture("2026-11-29-tool-0.7.0.outcome.json")).unwrap();
        assert_eq!((outcome.landed, outcome.of), (1, 2));
        assert!(!outcome.complete());
        assert_eq!(
            outcome.stopped.as_deref(),
            Some("entry 2 is a tag for Daniel's key")
        );
        assert_eq!(outcome.signer.as_deref(), Some("daniel@person"));
        assert!(digest.unwrap().starts_with("sha256:"));
        let done = br#"{"outcome": 1, "reasons": [], "entries": [{"action": "done"}, {"action": "tagged"}]}"#;
        assert!(super::outcome(done).unwrap().0.complete());
        assert!(
            super::outcome(br#"{"outcome": 2}"#)
                .unwrap_err()
                .contains("outcome 2")
        );
    }
}
