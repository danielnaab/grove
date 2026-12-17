//! Merge on a pull request (`docs/concepts/reserved-steps.md` §1): whose merge it is, whether it is ready, and the
//! steps that merge it through the forge's own tool, as argv.
//!
//! - **Whose** (`merger`, §1.1): `you` when the head is not `agent/*` (a person's or an upgrade bot's pull
//!   request), the base's protection requires approvals, its merge whitelist does not name the author, the head
//!   touches an authority path (or which paths it touches is unknown), or the protection could not be read. Otherwise `agent`: the lead or the
//!   agent that opened it may merge it. GitHub has no such gate in grove's model, so only the first and the
//!   authority rule apply there.
//! - **Ready** (§1.2): open, no draft, head known, CI `success` at the head, the forge says it merges cleanly, the
//!   required approvals at the head, and merge commits allowed (unknown counts as allowed: the forge refuses a
//!   disallowed style and nothing changes).
//! - **The steps** (§1.3), always a merge commit, never deleting the branch, run in the home directory so no tool
//!   touches a checkout. GitHub: `gh pr merge N --repo HOST/OWNER/NAME --merge --match-head-commit SHA` (class
//!   `merge`). Forgejo, whose `fj pr merge` has no head guard: `grove forge PATH --pr N --expect-head SHA` (read),
//!   `fj -H HOST pr merge OWNER/NAME#N --method merge` (merge), `grove forge PATH --pr N --expect-merged SHA` (read).

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::config::ForgeKind;
use crate::context::Context;
use crate::fact::Fact;
use crate::forge::read::{PullView, RepoView};
use crate::step::{Class, Step};

/// `why` words: the rules that make a merge yours.
pub const PERSON: &str = "a person's pull request";
/// An upgrade bot's (`patterns/upgrade`): not an agent's branch, so its merge is a person's, as `PERSON`'s.
pub const UPGRADE: &str = "an upgrade bot's pull request";
pub const PROTECTION_UNKNOWN: &str = "protection unknown";
pub const AUTHORITY: &str = "touches authority paths";
pub const AUTHORITY_UNKNOWN: &str = "authority paths unknown";
/// `blocked_by` word for approvals that could not be read.
pub const APPROVALS_UNKNOWN: &str = "approvals unknown";
/// `blocked_by` word for a repository that allows no merge commits.
pub const NO_MERGE_COMMITS: &str = "merge commits not allowed";

/// A candidate's merge: its `merge` fact and, when it is ready, its steps.
pub struct Merge {
    pub fact: Value,
    pub steps: Option<Vec<Step>>,
}

/// The merge of a candidate pull request (one with `merge` facts read), given the authority paths its head touches
/// (`None`: unknown). `None` when it is no candidate.
pub fn plan(
    ctx: &Context,
    kind: ForgeKind,
    host: &str,
    repo: &RepoView,
    p: &PullView,
    authority: Option<&[String]>,
) -> Option<Merge> {
    let gate = p.merge.as_ref()?;
    let pull = &p.pull;
    let mut why: Vec<String> = Vec::new();
    if p.upgrade {
        why.push(UPGRADE.into());
    } else if !pull.head.starts_with("agent/") {
        why.push(PERSON.into());
    }
    let mut required = 0;
    if let Some(protection) = &gate.protection {
        match &protection.value {
            Err(_) => why.push(PROTECTION_UNKNOWN.into()),
            Ok(None) if gate.rules.unwrap_or(0) > 0 => {
                why.push(format!("no protection rule matches {}", pull.base));
            }
            Ok(None) => {}
            Ok(Some(rule)) => {
                required = rule.required_approvals;
                if required > 0 {
                    why.push(format!("{} requires {}", pull.base, approvals(required)));
                }
                if let Some(names) = &rule.merge_whitelist
                    && !names.iter().any(|n| n.eq_ignore_ascii_case(&pull.author))
                {
                    why.push(format!("the merge whitelist does not name {}", pull.author));
                }
            }
        }
    }
    match authority {
        Some([]) => {}
        Some(_) => why.push(AUTHORITY.into()),
        None => why.push(AUTHORITY_UNKNOWN.into()),
    }
    let merger = if why.is_empty() { "agent" } else { "you" };

    let mut blocked_by: Vec<String> = Vec::new();
    if p.ci.state != "success" {
        blocked_by.push(format!("CI {}", p.ci.state));
    }
    match gate.mergeable {
        Some(true) => {}
        Some(false) => blocked_by.push("not mergeable".into()),
        None => blocked_by.push("mergeable unknown".into()),
    }
    let have = gate.approvals.as_ref().map(|f| f.value.clone());
    if required > 0 {
        match &have {
            Some(Ok(have)) if *have >= required => {}
            Some(Ok(have)) => blocked_by.push(format!("needs approval (requires {required}, has {have})")),
            _ => blocked_by.push(APPROVALS_UNKNOWN.into()),
        }
    }
    let allowed = gate.allow_merge_commits.get().copied().flatten();
    if allowed == Some(false) {
        blocked_by.push(NO_MERGE_COMMITS.into());
    }
    let ready = blocked_by.is_empty();
    let fact = json!({
        "merger": merger,
        "why": why,
        "ready": ready,
        "blocked_by": blocked_by,
        "mergeable": gate.mergeable,
        "ci": p.ci.state,
        "approvals": (required > 0).then(|| json!({
            "required": required,
            "have": have.and_then(Result::ok),
        })),
        "style": "merge",
        "allowed": allowed,
        "protection": gate.protection.as_ref().map_or_else(
            || json!({ "source": "none", "note": "no merge gate on this forge in grove's model" }),
            provenance,
        ),
    });
    let steps = ready.then(|| steps(ctx, kind, host, repo, p));
    Some(Merge { fact, steps })
}

fn approvals(n: u64) -> String {
    if n == 1 {
        "1 approval".into()
    } else {
        format!("{n} approvals")
    }
}

/// `{source, observed_at}` of the protection read, with `unknown` when it failed.
fn provenance<T>(fact: &Fact<T>) -> Value {
    let mut value = json!({
        "source": fact.source,
        "observed_at": crate::output::timestamp(fact.observed_at),
    });
    if let Err(why) = &fact.value {
        value["unknown"] = json!(why);
    }
    value
}

/// The steps that merge it with a merge commit, guarded by the head SHA, in the home directory.
fn steps(ctx: &Context, kind: ForgeKind, host: &str, repo: &RepoView, p: &PullView) -> Vec<Step> {
    let home: &Path = &ctx.home;
    let n = p.pull.number.to_string();
    let sha = p.pull.head_sha.as_str();
    match kind {
        ForgeKind::GitHub => vec![Step::run(
            [
                "gh",
                "pr",
                "merge",
                &n,
                "--repo",
                &repo.id,
                "--merge",
                "--match-head-commit",
                sha,
            ],
            home,
            Class::Merge,
        )],
        ForgeKind::Forgejo => {
            let path = repo.path.display().to_string();
            vec![
                Step::run(
                    ["grove", "forge", &path, "--pr", &n, "--expect-head", sha],
                    home,
                    Class::Read,
                ),
                Step::run(
                    [
                        "fj".to_string(),
                        "-H".into(),
                        host.to_string(),
                        "pr".into(),
                        "merge".into(),
                        format!("{}#{n}", repo.slug),
                        "--method".into(),
                        "merge".into(),
                    ],
                    home,
                    Class::Merge,
                ),
                Step::run(
                    ["grove", "forge", &path, "--pr", &n, "--expect-merged", sha],
                    home,
                    Class::Read,
                ),
            ]
        }
    }
}

/// Whether a `merge` fact makes Merge Enter's action (§1.4): yours, ready, no authority rule, and no release
/// branch (Land and tag stays Enter's there).
pub fn enter_merges(merge: &Value, head: &str) -> bool {
    let why = words(&merge["why"]);
    merge["merger"] == "you"
        && merge["ready"] == true
        && !why.iter().any(|w| *w == AUTHORITY || *w == AUTHORITY_UNKNOWN)
        && super::land::release_version(head).is_none()
}

/// Whether the merge waits on approvals the base requires, missing or unreadable (§1.4: "needs your approval in the
/// browser first"): Enter then opens the pull request.
pub fn needs_approval(merge: &Value) -> bool {
    merge["merger"] == "you"
        && words(&merge["blocked_by"])
            .iter()
            .any(|w| w.starts_with("needs approval") || *w == APPROVALS_UNKNOWN)
}

fn words(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// What a merging step merges, shown before it runs (the `merges` block, as `signs` for a signing step).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Merges {
    /// The repository's identity: `HOST/OWNER/NAME`.
    pub repo: String,
    pub number: u64,
    pub base: String,
    pub head_sha: String,
    /// Always `merge commit`.
    pub style: String,
    pub ci: String,
    pub mergeable: Option<bool>,
    /// `{required, have}` when the base requires approvals.
    pub approvals: Value,
    pub merger: String,
    pub why: Vec<String>,
}

/// The `merges` block of a `forge.pr` whose steps merge, from its `pull` and `merge` facts.
pub fn merges(
    kind: &str,
    facts: &std::collections::BTreeMap<String, Fact<Value>>,
    next: &[Step],
) -> Option<Merges> {
    if kind != "forge.pr" || !next.iter().any(|s| s.class() == Class::Merge) {
        return None;
    }
    let pull = facts.get("pull")?.value.as_ref().ok()?;
    let merge = facts.get("merge")?.value.as_ref().ok()?;
    Some(Merges {
        repo: pull["repo"].as_str()?.to_string(),
        number: pull["number"].as_u64()?,
        base: pull["base"].as_str().unwrap_or_default().to_string(),
        head_sha: pull["head_sha"].as_str().unwrap_or_default().to_string(),
        style: "merge commit".into(),
        ci: merge["ci"].as_str().unwrap_or("unknown").to_string(),
        mergeable: merge["mergeable"].as_bool(),
        approvals: merge["approvals"].clone(),
        merger: merge["merger"].as_str().unwrap_or("you").to_string(),
        why: words(&merge["why"]).into_iter().map(str::to_string).collect(),
    })
}

/// The `merges` block in lines, for the confirm dialog and `grove do`.
pub fn lines(m: &Merges) -> Vec<String> {
    let approvals = match (m.approvals["required"].as_u64(), m.approvals["have"].as_u64()) {
        (Some(required), Some(have)) => format!(", approvals {have} of {required}"),
        (Some(required), None) => format!(", approvals unknown of {required}"),
        _ => String::new(),
    };
    let mergeable = match m.mergeable {
        Some(true) => "yes",
        Some(false) => "no",
        None => "unknown",
    };
    let why = if m.why.is_empty() {
        "no gate".to_string()
    } else {
        m.why.join(", ")
    };
    vec![
        format!("{} #{} into {} at {}", m.repo, m.number, m.base, m.head_sha),
        format!("style {}, CI {}, mergeable {mergeable}{approvals}", m.style, m.ci),
        format!("merger {}: {why}", m.merger),
    ]
}
