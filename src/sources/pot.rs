//! `pot runs --json`, contracts `runs/1` (pot to 0.9) and `runs/2` (see `tests/contracts/`).
//!
//! Runs are matched to checkouts by workspace path, so a run in a worktree belongs to that worktree. grove shows
//! the runs that are still live or want a person: `running`, `review`, `stopped`. Other states (`exited`, and
//! any state grove does not know) are not counted.
//!
//! The inbox reads more of each record: its id, times, attention, workspace identity, stop and clone summary.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// A run, as much of it as grove reads.
#[derive(Debug, Clone, Default)]
pub struct Run {
    pub id: String,
    pub state: String,
    pub workspaces: Vec<PathBuf>,
    /// The first workspace's identity (`repo:HOST/OWNER/NAME`), as pot names it.
    pub workspace_id: Option<String>,
    /// As pot prints them: local time, no zone (`2026-11-20T09:00:00`).
    pub started: Option<String>,
    pub ended: Option<String>,
    pub attention: Vec<String>,
    pub stop: Option<Stop>,
    /// A clone-mode run's commits, and how many of them are unsigned.
    pub commits: Option<u64>,
    pub unsigned: Option<u64>,
    /// The Rex pane the run was started from (runs/2). It may be gone by now.
    pub rex_block: Option<String>,
    /// The thread the run claims (runs/2): data, never evidence.
    pub thread: Option<Thread>,
}

/// The piece of work a run says it belongs to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Thread {
    /// `POT_THREAD`: a task record's path, or free text.
    #[serde(default)]
    pub name: Option<String>,
    /// Other tools' ids of the same work (`axel`).
    #[serde(default)]
    pub external: BTreeMap<String, String>,
}

/// Why pot refused to start a run (exit 125), and what unblocks it.
#[derive(Debug, Clone, Default)]
pub struct Stop {
    pub reason: String,
    /// What it waited for: `ID DIGEST` per kit.
    pub wanted: Vec<String>,
    pub fix: Option<String>,
    pub granted_since: bool,
}

/// What grove shows of the runs in one checkout.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Runs {
    pub running: usize,
    pub review: usize,
    pub stopped: usize,
}

impl Runs {
    /// `-`, `1 running`, `1 running, 2 review`.
    pub fn display(&self) -> String {
        let parts: Vec<String> = [
            ("running", self.running),
            ("review", self.review),
            ("stopped", self.stopped),
        ]
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .map(|(state, n)| format!("{n} {state}"))
        .collect();
        if parts.is_empty() {
            "-".into()
        } else {
            parts.join(", ")
        }
    }
}

/// `pot runs --json` prints a list, except inside a run, where it prints that run's record alone.
#[derive(Deserialize)]
struct Document {
    version: u64,
    #[serde(default)]
    runs: Option<Vec<Record>>,
    #[serde(flatten)]
    record: Record,
}

#[derive(Deserialize)]
struct Record {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    workspace: Vec<Workspace>,
    #[serde(default)]
    started: Option<String>,
    #[serde(default)]
    ended: Option<String>,
    #[serde(default)]
    attention: Vec<String>,
    #[serde(default)]
    stop: Option<StopRecord>,
    #[serde(default)]
    clone: Option<CloneRecord>,
    #[serde(default, rename = "rexBlock")]
    rex_block: Option<String>,
    #[serde(default)]
    thread: Option<Thread>,
}

#[derive(Deserialize)]
struct Workspace {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    path: Option<String>,
}

#[derive(Deserialize)]
struct StopRecord {
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    kits: Vec<KitRecord>,
    #[serde(default)]
    fix: Option<String>,
    #[serde(default, rename = "grantedSince")]
    granted_since: Option<bool>,
}

#[derive(Deserialize)]
struct KitRecord {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Deserialize)]
struct CloneRecord {
    #[serde(default)]
    commits: Option<u64>,
    #[serde(default)]
    unsigned: Option<u64>,
}

pub fn parse(json: &[u8]) -> Result<Vec<Run>, String> {
    let doc: Document =
        serde_json::from_slice(json).map_err(|e| format!("not runs/1 or runs/2 JSON: {e}"))?;
    if !(1..=2).contains(&doc.version) {
        return Err(format!(
            "runs/{} is not a version grove reads (runs/1, runs/2)",
            doc.version
        ));
    }
    let records = match doc.runs {
        Some(runs) => runs,
        None if doc.record.state.is_some() => vec![doc.record],
        None => Vec::new(),
    };
    Ok(records
        .into_iter()
        .map(|r| Run {
            id: r.id.unwrap_or_default(),
            state: r.state.unwrap_or_default(),
            workspace_id: r.workspace.first().and_then(|w| w.id.clone()),
            workspaces: r
                .workspace
                .into_iter()
                .filter_map(|w| w.path)
                .map(PathBuf::from)
                .collect(),
            started: r.started,
            ended: r.ended,
            attention: r.attention,
            stop: r.stop.map(|s| Stop {
                reason: s.reason.unwrap_or_default(),
                wanted: s
                    .kits
                    .into_iter()
                    .map(|k| {
                        let id = k.id.unwrap_or_else(|| "?".into());
                        match k.digest {
                            Some(digest) => format!("{id} {digest}"),
                            None => id,
                        }
                    })
                    .collect(),
                fix: s.fix,
                granted_since: s.granted_since.unwrap_or(false),
            }),
            commits: r.clone.as_ref().and_then(|c| c.commits),
            unsigned: r.clone.as_ref().and_then(|c| c.unsigned),
            rex_block: r.rex_block,
            thread: r.thread,
        })
        .collect())
}

/// Count the runs whose workspace is `checkout`.
pub fn runs_in(runs: &[Run], checkout: &Path) -> Runs {
    let same = |p: &PathBuf| p == checkout || p.canonicalize().is_ok_and(|c| c == checkout);
    let mut counts = Runs::default();
    for run in runs.iter().filter(|r| r.workspaces.iter().any(same)) {
        match run.state.as_str() {
            "running" => counts.running += 1,
            "review" => counts.review += 1,
            "stopped" => counts.stopped += 1,
            _ => {}
        }
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        fixture_of(1, name)
    }

    fn fixture_of(version: u8, name: &str) -> Vec<u8> {
        std::fs::read(format!(
            "{}/tests/contracts/runs-{version}/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    #[test]
    fn runs_2_adds_the_pane_and_the_thread() {
        let runs = parse(&fixture_of(2, "list.json")).unwrap();
        assert_eq!(runs.len(), 5);
        let run = |id: &str| runs.iter().find(|r| r.id == id).unwrap();
        let thread = run("9b0e").thread.as_ref().unwrap();
        assert_eq!(
            thread.name.as_deref(),
            Some("notebook/tasks/2026-11/schema-v3.md")
        );
        assert_eq!(thread.external["axel"].len(), 64);
        assert_eq!(run("9b0e").rex_block, None);
        assert!(run("41c7").rex_block.as_deref().unwrap().starts_with("block:"));
        assert_eq!(run("41c7").thread, None);
        assert_eq!((run("9b0e").commits, run("9b0e").unsigned), (Some(3), Some(1)));
        for name in ["9b0e", "41c7", "7d21", "c0f3", "5e1a", "inside-run"] {
            let record = parse(&fixture_of(2, &format!("{name}.record.json")));
            assert_eq!(record.unwrap().len(), 1, "{name}");
        }
        // runs/1 has neither.
        let old = parse(&fixture("list.json")).unwrap();
        assert!(old.iter().all(|r| r.thread.is_none() && r.rex_block.is_none()));
    }

    #[test]
    fn golden_list() {
        let runs = parse(&fixture("list.json")).unwrap();
        assert_eq!(runs.len(), 4);
        let at = |p: &str| runs_in(&runs, Path::new(p));
        assert_eq!(
            at("/home/daniel/src/notes"),
            Runs {
                review: 1,
                ..Runs::default()
            }
        );
        assert_eq!(
            at("/home/daniel/src/graft"),
            Runs {
                stopped: 1,
                ..Runs::default()
            }
        );
        assert_eq!(at("/home/daniel/src/team-kb"), Runs::default()); // exited
        assert_eq!(at("/home/daniel/src/graft").display(), "1 stopped");
        assert_eq!(at("/elsewhere").display(), "-");
    }

    #[test]
    fn what_the_inbox_reads() {
        let runs = parse(&fixture("list.json")).unwrap();
        let review = runs.iter().find(|r| r.state == "review").unwrap();
        assert_eq!(review.id, "9b0e");
        assert_eq!(review.started.as_deref(), Some("2026-11-17T14:02:11"));
        assert_eq!((review.commits, review.unsigned), (Some(3), Some(1)));
        assert_eq!(review.attention.len(), 3);
        assert!(review.workspace_id.as_deref().unwrap().starts_with("repo:"));
        let stopped = runs.iter().find(|r| r.state == "stopped").unwrap();
        let stop = stopped.stop.as_ref().unwrap();
        assert_eq!(stop.reason, "grant");
        assert_eq!(stop.fix.as_deref(), Some("pot grant claude-code"));
        assert_eq!(stop.wanted, ["root:claude-code@personal sha256:3f9a0c1e"]);
        assert!(!stop.granted_since);
    }

    #[test]
    fn a_single_record_is_one_run() {
        for name in ["9b0e", "41c7", "7d21", "c0f3"] {
            assert_eq!(
                parse(&fixture(&format!("{name}.record.json"))).unwrap().len(),
                1,
                "{name}"
            );
        }
        // Inside a run, `pot runs --json` prints that run alone.
        let inside = parse(&fixture("inside-run.record.json")).unwrap();
        assert_eq!(
            runs_in(&inside, Path::new("/home/daniel/src/graft")).display(),
            "1 running"
        );
    }

    #[test]
    fn lenient_but_versioned() {
        let newer =
            br#"{"version": 1, "runs": [{"state": "pending", "workspace": [{"path": "/x", "new": 1}]}]}"#;
        assert_eq!(runs_in(&parse(newer).unwrap(), Path::new("/x")), Runs::default());
        assert_eq!(
            parse(br#"{"version": 3, "runs": []}"#).unwrap_err(),
            "runs/3 is not a version grove reads (runs/1, runs/2)"
        );
    }
}
