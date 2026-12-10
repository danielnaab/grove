//! An item as the dashboard's list shows it, in columns (`docs/concepts/inbox.md` §16): a short verb, whose it is
//! (a pull request's), the repository, the reference that identifies it there (`#N`, a branch, a run, a host), its
//! CI, and the title last, without the facts the other columns already say. Derived from the title and the facts
//! alone, like the verb and the sentence; the full title stays in the status line, the detail pane, `grove show`
//! and `grove inbox`, and `grove/1` is unchanged.

use serde_json::Value;

use super::{CiMark, Item, ci_mark, tilde_text, words};
use crate::context::Context;

/// Whose a pull request is, as one character in its own column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    /// Your pull request.
    Yours,
    /// An agent's (`agent/*`).
    Agent,
    /// It requests your review.
    Review,
}

impl Who {
    pub fn glyph(self) -> &'static str {
        match self {
            Who::Yours => "●",
            Who::Agent => "◆",
            Who::Review => "!",
        }
    }
}

/// The columns of an item's row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cells {
    /// The verb's short form (`words::WORDS`).
    pub word: &'static str,
    pub who: Option<Who>,
    /// The repository's short name; empty when the item is about none.
    pub repo: String,
    /// `#N`, a branch, a run id, a host, a forge; empty otherwise.
    pub reference: String,
    pub ci: Option<CiMark>,
    /// What is left of the title.
    pub title: String,
}

/// The item's columns.
#[allow(clippy::too_many_lines)] // one arm per kind
pub fn cells(ctx: &Context, item: &Item) -> Cells {
    let full = tilde_text(ctx, &item.title);
    let (subject, rest) = match full.split_once(": ") {
        Some((s, r)) => (s.to_string(), r.to_string()),
        None => (String::new(), full.clone()),
    };
    // A worktree's label: `gamma (~/src/worktrees/gamma/feature)`.
    let (subject, place) = match subject.strip_suffix(')').and_then(|s| s.split_once(" (")) {
        Some((s, p)) => (s.to_string(), Some(p.to_string())),
        None => (subject, None),
    };
    let first = subject.split(' ').next().unwrap_or_default().to_string();
    let name = item.repo_name.clone().unwrap_or_else(|| short_name(&first));
    let fact = |n: &str| item.facts.get(n).and_then(|f| f.value.as_ref().ok());
    let text = |v: Option<&Value>, key: &str| {
        v.and_then(|v| v[key].as_str())
            .map(str::to_string)
            .filter(|s| !s.is_empty())
    };
    let mut cells = Cells {
        word: words::word(item.verb),
        who: None,
        repo: String::new(),
        reference: String::new(),
        ci: ci_mark(item),
        title: rest.clone(),
    };
    match item.kind {
        "forge.pr" => {
            let pull = fact("pull");
            let (repo, number) = subject.rsplit_once(" #").unwrap_or((subject.as_str(), ""));
            cells.repo = item.repo_name.clone().unwrap_or_else(|| short_name(repo));
            cells.reference = pull
                .and_then(|p| p["number"].as_u64())
                .map_or_else(|| format!("#{number}"), |n| format!("#{n}"));
            cells.who = pull.and_then(|p| {
                let yes = |key: &str| p[key] == Value::Bool(true);
                if yes("review_requested") {
                    Some(Who::Review)
                } else if yes("mine") {
                    Some(Who::Yours)
                } else if yes("agent") {
                    Some(Who::Agent)
                } else {
                    None
                }
            });
            let mut title = text(pull, "title").unwrap_or_else(|| without_parenthesis(&rest));
            if pull.is_some_and(|p| p["draft"] == Value::Bool(true)) {
                title.push_str(" (draft)");
            }
            if pull.is_some_and(|p| p["checked_out"] == Value::Bool(false)) {
                title.push_str(" (not checked out)");
            }
            cells.title = title;
        }
        "forge.ci" => {
            let ci = fact("ci");
            let (repo, branch) = subject.split_once(' ').unwrap_or((subject.as_str(), ""));
            cells.repo = item.repo_name.clone().unwrap_or_else(|| short_name(repo));
            cells.reference = text(ci, "branch").unwrap_or_else(|| branch.to_string());
            let failing: Vec<String> = match ci.and_then(|c| c["failing"].as_array()) {
                // Contexts, by name (or names, in an older fact).
                Some(names) => names
                    .iter()
                    .filter_map(|c| c["name"].as_str().or_else(|| c.as_str()))
                    .map(str::to_string)
                    .collect(),
                None => rest
                    .strip_prefix("CI failure")
                    .map(|r| r.trim().trim_start_matches('(').trim_end_matches(')'))
                    .filter(|r| !r.is_empty())
                    .map(|r| vec![r.to_string()])
                    .unwrap_or_default(),
            };
            cells.title = if failing.is_empty() {
                "failed".to_string()
            } else {
                format!("failed: {}", failing.join(", "))
            };
        }
        kind if kind.starts_with("git.") => {
            cells.repo = name;
            let branch = fact("branch").and_then(Value::as_str).map(str::to_string);
            let mut title = rest.clone();
            if let Some(branch) = &branch {
                title = title
                    .strip_prefix(&format!("{branch} "))
                    .map_or(title.clone(), str::to_string);
                cells.reference.clone_from(branch);
            }
            if let Some(place) = place {
                title = format!("{title} ({place})");
            }
            cells.title = title;
        }
        "run.review" | "run.stopped" => {
            cells.repo = name;
            if let Some(run) = fact("run").and_then(Value::as_str) {
                cells.reference = run.to_string();
                cells.title = rest
                    .strip_prefix(&format!("pot run {run} "))
                    .map_or(rest.clone(), str::to_string);
            }
        }
        "host.step" | "host.report" | "pot.doctor" | "forge.credential" => {
            cells.repo = item.repo_name.clone().unwrap_or_default();
            cells.reference = subject.strip_prefix("forge ").unwrap_or(&subject).to_string();
            cells.title = rest.strip_prefix("switch ").unwrap_or(&rest).to_string();
        }
        kind if kind.starts_with("plan.") => cells.title = full,
        "ask" => {
            cells.reference = "ask".to_string();
            cells.title = full;
        }
        _ if item.repo.is_some() => cells.repo = name,
        _ => cells.reference = subject,
    }
    cells
}

/// `name` for `owner/name` or `host/owner/name`.
fn short_name(repo: &str) -> String {
    repo.rsplit('/').next().unwrap_or(repo).to_string()
}

/// The title without its last parenthesis: `a change` for `a change (yours, CI success)`.
fn without_parenthesis(text: &str) -> String {
    match text.strip_suffix(')').and_then(|t| t.rsplit_once(" (")) {
        Some((title, _)) => title.to_string(),
        None => text.to_string(),
    }
}
