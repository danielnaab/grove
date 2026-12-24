//! What an item says to a person (`docs/concepts/inbox.md` §13): a verb for what its `next` does (`Push`, `Grant`,
//! `Review run`), and one plain sentence of what happened and what you would do. The list shows the verb where it
//! showed the kind; the detail pane and `grove show` lead with the sentence and the command. Both derive from the
//! kind and the facts alone, so every view says the same, and `grove/1` carries them as `verb` and `sentence`.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::fact::Fact;

/// The verb for an item of `kind`: what running its `next` does, in a word or two.
pub fn verb(kind: &str) -> &'static str {
    match kind {
        "git.unpushed" => "Push",
        "git.behind" => "Fast-forward",
        "git.dirty" => "See changes",
        "git.worktrees" => "Clean up",
        "run.review" => "Review run",
        "run.stopped" | "runner.stopped" => "Grant",
        "pin.behind" => "Upgrade pin",
        "host.step" => "Switch",
        "host.report" => "Report",
        "pot.doctor" => "Fix",
        "release.unreleased" => "Prepare release",
        "plan.sign" => "Sign plan",
        "plan.land" => "Land plan",
        "forge.pr" => "Open PR",
        "forge.ci" => "Open CI",
        "forge.credential" => "Add token",
        "ask" => "Do",
        "task.review" => "Read task",
        "check.failed" => "See failed run",
        "check.unrun" => "Run check",
        "facts.unpushed" => "Push notes",
        _ => "Look",
    }
}

/// Each verb's short form, for the dashboard's verb column (`docs/concepts/inbox.md` §16): one word of at most six
/// characters, so the column stays narrow. The full verb is in the detail pane, the status line and `grove inbox`.
pub const WORDS: [(&str, &str); 28] = [
    ("Push", "Push"),
    ("Fast-forward", "Sync"),
    ("See changes", "Look"),
    ("Clean up", "Clean"),
    ("Review run", "Review"),
    ("Grant", "Grant"),
    ("Upgrade pin", "Bump"),
    ("Switch", "Switch"),
    ("Report", "Report"),
    ("Fix", "Fix"),
    ("Prepare release", "Prep"),
    ("Write plan", "Write"),
    ("Commit plan", "Commit"),
    ("Waiting on PR", "Wait"),
    ("Sign plan", "Sign"),
    ("Land plan", "Land"),
    ("Open PR", "Open"),
    ("Open CI", "Open"),
    ("Add token", "Token"),
    ("Land", "Land"),
    ("Land and tag", "Tag"),
    ("Merge", "Merge"),
    ("Do", "Do"),
    ("Read task", "Task"),
    ("See failed run", "Failed"),
    ("Run check", "Check"),
    ("Push notes", "Notes"),
    ("Look", "Look"),
];

/// A verb's short form (`WORDS`); a verb not in the table gives its first word.
pub fn word(verb: &str) -> &str {
    WORDS
        .iter()
        .find(|(v, _)| *v == verb)
        .map_or_else(|| verb.split(' ').next().unwrap_or(verb), |(_, w)| *w)
}

/// A fact's value, when grove could read it.
fn fact<'a>(facts: &'a BTreeMap<String, Fact<Value>>, name: &str) -> Option<&'a Value> {
    facts.get(name).and_then(|f| f.value.as_ref().ok())
}

fn text<'a>(facts: &'a BTreeMap<String, Fact<Value>>, name: &str) -> Option<&'a str> {
    fact(facts, name).and_then(Value::as_str)
}

fn number(facts: &BTreeMap<String, Fact<Value>>, name: &str) -> u64 {
    fact(facts, name).and_then(Value::as_u64).unwrap_or(0)
}

/// `1 commit`, `2 commits`.
fn count(n: u64, what: &str) -> String {
    crate::output::plural(usize::try_from(n).unwrap_or(usize::MAX), what)
}

/// What happened, and what you would do, in one or two plain sentences. Paths are as the facts hold them
/// (absolute); views show them with `~`.
#[allow(clippy::too_many_lines)] // one arm per kind, each a sentence
pub fn sentence(kind: &str, title: &str, facts: &BTreeMap<String, Fact<Value>>) -> String {
    let get = |name: &str| text(facts, name);
    let short = |sha: &str| sha.chars().take(7).collect::<String>();
    match kind {
        "git.unpushed" => {
            let branch = get("branch").unwrap_or("the branch");
            match get("upstream") {
                Some(up) => format!(
                    "{} on {branch} {} not on {up} yet. Push {}.",
                    count(number(facts, "ahead"), "commit"),
                    if number(facts, "ahead") == 1 { "is" } else { "are" },
                    if number(facts, "ahead") == 1 { "it" } else { "them" },
                ),
                None => format!("{branch} has no upstream yet. Push it, and set one."),
            }
        }
        "git.behind" => format!(
            "{} is clean and {} behind {}. Fast-forward it.",
            get("branch").unwrap_or("The branch"),
            count(number(facts, "behind"), "commit"),
            get("upstream").unwrap_or("its upstream"),
        ),
        "git.dirty" => {
            let n = fact(facts, "changed")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            format!(
                "{} changed and not committed. Committing them is yours (or an agent's) to do; look first.",
                if n == 1 {
                    "1 file is".to_string()
                } else {
                    format!("{n} files are")
                }
            )
        }
        "git.worktrees" => {
            let n = fact(facts, "worktrees")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            format!(
                "{} merged into {} and only behind it now. Remove {} when you have looked.",
                if n == 1 {
                    "1 worktree was".to_string()
                } else {
                    format!("{n} worktrees were")
                },
                get("default_branch").unwrap_or("the default branch"),
                if n == 1 { "it" } else { "them" },
            )
        }
        "run.review" => {
            let run = get("run").unwrap_or("?");
            let commits = fact(facts, "commits")
                .and_then(|c| c["total"].as_u64())
                .map_or_else(|| "its work".to_string(), |n| count(n, "commit"));
            format!(
                "pot run {run} ended with {commits} waiting for review. Fetch them into your checkout to look at them \
                 (pot review)."
            )
        }
        "run.stopped" => {
            let run = get("run").unwrap_or("?");
            let reason = get("reason").filter(|r| !r.is_empty()).unwrap_or("permission");
            format!(
                "pot run {run} stopped: it needs a {reason}. Grant it if you want it to run, then start it again."
            )
        }
        "runner.stopped" => {
            let run = get("run").unwrap_or("?");
            let runner = fact(facts, "runner")
                .and_then(|r| r["name"].as_str())
                .unwrap_or("the runner");
            format!(
                "{runner}'s pot run {run} stopped: it needs a grant. Grant its kits as {runner} from your checkout \
                 here (pot asks you on this terminal); its next scheduled job then starts."
            )
        }
        "pin.behind" => {
            let latest = fact(facts, "latest");
            let provider = latest
                .and_then(|l| l["provider"].as_str())
                .unwrap_or("its provider");
            let tag = latest
                .and_then(|l| l["tag"].as_str())
                .unwrap_or("a newer release");
            let pin = fact(facts, "pin");
            let at = pin
                .and_then(|p| p["tag"].as_str().map(str::to_string))
                .or_else(|| pin.and_then(|p| p["commit"].as_str()).map(short))
                .unwrap_or_else(|| "an older commit".into());
            format!("The pin of {provider} is at {at}; {provider} has released {tag}. Upgrade the pin.")
        }
        "host.step" => {
            let activated = get("activated").map_or_else(|| "?".into(), short);
            let head = get("head").map_or_else(|| "?".into(), short);
            format!("The host activated {activated}, but HEAD is {head}. Switch, to activate HEAD.")
        }
        "host.report" => {
            "This host's report is not verified, or is old. Make a fresh one on that host.".to_string()
        }
        "pot.doctor" => "pot doctor marks a check. Do what it says, then it clears.".to_string(),
        "release.unreleased" if fact(facts, "hand_off").is_some() => {
            let hand_off = fact(facts, "hand_off").unwrap_or(&Value::Null);
            let branch = hand_off["branch"].as_str().unwrap_or("its release branch");
            let plan = hand_off["plan"].as_str().unwrap_or("its plan");
            match (hand_off["state"].as_str(), hand_off["pull"].as_u64()) {
                (Some("commit"), _) => format!(
                    "Its landing plan {plan} is written. Commit it in the plans checkout; then sign it and land it."
                ),
                (Some("waiting"), _) => format!(
                    "{branch} is prepared; its pull request is not open yet. Nothing to do until it is."
                ),
                (_, Some(n)) => format!(
                    "{branch} is prepared as pull request #{n}. Write its landing plan; then sign it and land it."
                ),
                _ => format!(
                    "{branch} is prepared. Write its landing plan from its pull request; then sign it and land it."
                ),
            }
        }
        "release.unreleased" => {
            let commits = fact(facts, "unreleased")
                .and_then(|u| u["commits"].as_u64())
                .unwrap_or(0);
            let latest = fact(facts, "latest")
                .and_then(|l| l["tag"].as_str())
                .unwrap_or("the latest release");
            let version = fact(facts, "version").and_then(|v| v["version"].as_str());
            match version {
                Some(v) => format!(
                    "{} on main since {latest}. Prepare release {v}.",
                    count(commits, "commit")
                ),
                None => format!(
                    "{} on main since {latest}. Prepare a release.",
                    count(commits, "commit")
                ),
            }
        }
        "plan.sign" => "A landing plan is not signed yet. Read its entries, then sign it.".to_string(),
        "plan.land" => "A landing plan is signed and has not landed. Land it.".to_string(),
        "forge.pr" => {
            let pull = fact(facts, "pull");
            let n = pull.and_then(|p| p["number"].as_u64()).unwrap_or(0);
            let ci = pull.and_then(|p| p["ci"]["state"].as_str()).unwrap_or("unknown");
            let whose = match pull {
                Some(p) if p["review_requested"] == Value::Bool(true) => "requests your review",
                Some(p) if p["upgrade"] == Value::Bool(true) => "is an upgrade bot's",
                Some(p) if p["mine"] == Value::Bool(true) => "is yours",
                Some(p) if p["agent"] == Value::Bool(true) => "is an agent's",
                _ => "is open",
            };
            if pull.is_some_and(|p| p["checked_out"] == Value::Bool(false)) {
                format!(
                    "Pull request #{n} {whose}, in a repository with no checkout here. Open it in a browser."
                )
            } else if let Some((merge, pull)) = fact(facts, "merge").zip(pull) {
                merge_sentence(n, whose, pull, merge, fact(facts, "land"))
            } else if let Some(land) = fact(facts, "land") {
                land_sentence(n, whose, land)
            } else {
                format!("Pull request #{n} {whose}; CI is {ci}. Open it to review.")
            }
        }
        "forge.credential" => {
            let c = fact(facts, "credential");
            let forge = c.and_then(|c| c["forge"].as_str()).unwrap_or("?");
            let why = c.and_then(|c| c["why"].as_str()).unwrap_or("no credential");
            format!(
                "grove cannot read forge {forge}: {why}. Make a read-only token and save it where the credential \
                 command reads it; its pull requests and CI come back on the next refresh."
            )
        }
        "forge.ci" => {
            let ci = fact(facts, "ci");
            let branch = ci
                .and_then(|c| c["branch"].as_str())
                .unwrap_or("the default branch");
            format!("CI failed on {branch}. Open the CI runs to see why.")
        }
        "ask" => {
            use crate::asks::quoted;
            let ask = fact(facts, "ask");
            let why = ask.and_then(|a| a["why"].as_str()).unwrap_or_default();
            let from = ask
                .and_then(|a| a["requested_by"]["agent"].as_str())
                .map(|a| {
                    format!(
                        " It claims to come from agent {}; grove did not check that.",
                        quoted(a)
                    )
                })
                .unwrap_or_default();
            format!(
                "An agent asks you to run its steps. In its words: title {}, why {}.{from} Read every argument; run \
                 it only if you agree, or decline it (grove ask rm).",
                quoted(title),
                quoted(why)
            )
        }
        "task.review" => task_sentence(facts),
        "check.failed" => super::checks::failed_sentence(title, facts),
        "check.unrun" => super::checks::unrun_sentence(title, facts),
        "facts.unpushed" => super::notes::sentence(title, facts),
        _ => format!("{title}."),
    }
}

/// A `task.review` (repository facts §5): which date has come, and what to do; or that its path is no file at
/// `HEAD`, so there is nothing to run. Text from the document is already escaped in the facts (`facts::shown`).
fn task_sentence(facts: &BTreeMap<String, Fact<Value>>) -> String {
    let get = |name: &str| text(facts, name);
    // Already escaped (`facts::shown`): quoted as it is, not escaped again.
    let title = format!("\"{}\"", get("title").unwrap_or_default());
    let status = get("status").map(|s| format!(" ({s})")).unwrap_or_default();
    let surface_on = get("surface_on");
    let late = facts
        .get("overdue_days")
        .and_then(|f| f.get())
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let ago = match late {
        0 => String::new(),
        1 => ", 1 day ago".into(),
        n => format!(", {n} days ago"),
    };
    let date = if get("review_on").is_some() && get("review_on") == surface_on {
        let review_on = get("review_on").unwrap_or_default();
        if late == 0 {
            format!("its review date, {review_on}, has come")
        } else {
            format!("its review date was {review_on}{ago}")
        }
    } else if get("due").is_some() && get("due") == surface_on {
        let due = get("due").unwrap_or_default();
        if late == 0 {
            format!("it is due today, {due}")
        } else {
            format!("it was due {due}{ago}")
        }
    } else {
        format!("it surfaces on {}{ago}", surface_on.unwrap_or("?"))
    };
    let lead = format!("The task {title}{status} asks to be looked at: {date}.");
    if get("path").is_some() {
        format!("{lead} Read it; then work on it, re-date it or close it in its notebook.")
    } else {
        format!(
            "{lead} Its path, {}, is not a file at HEAD, so grove has nothing to run: look at the notebook's tasks.",
            get("tree_path").unwrap_or("?")
        )
    }
}

/// A merge candidate (reserved-steps note §1.4): Merge when it is Enter's, else Land's sentence (or the plain one)
/// and what the merge waits on, or that an agent may merge it.
fn merge_sentence(n: u64, whose: &str, pull: &Value, merge: &Value, land: Option<&Value>) -> String {
    use std::fmt::Write;
    let head = pull["head"].as_str().unwrap_or_default();
    let sha: String = pull["head_sha"].as_str().unwrap_or("?").chars().take(7).collect();
    let base = pull["base"].as_str().unwrap_or("main");
    let ci = merge["ci"].as_str().unwrap_or("unknown");
    let why: Vec<&str> = merge["why"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let blocked: Vec<&str> = merge["blocked_by"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if super::merge::enter_merges(merge, head) {
        let mut out = format!(
            "Pull request #{n} {whose}; CI is {ci} at {sha} and the forge says it merges cleanly. It is yours to \
             merge ({}). Merge makes a merge commit of {sha} on {base}, refused if the head moved.",
            why.join(", ")
        );
        if land.is_some_and(|l| l["fast_forward"] != Value::Bool(false)) {
            out.push_str(" Land is in the menu (.).");
        }
        return out;
    }
    let mut out = match land {
        Some(land) => land_sentence(n, whose, land),
        None => format!("Pull request #{n} {whose}; CI is {ci}. Open it to review."),
    };
    let approval = blocked.iter().find(|b| b.starts_with("needs approval"));
    if merge["merger"] == "agent" {
        out.push_str(" An agent may merge this");
        out.push_str(if merge["ready"] == true {
            "; Merge is in the menu (.)."
        } else {
            "."
        });
    } else if approval.is_some() {
        let required = merge["approvals"]["required"].as_u64().unwrap_or(1);
        let _ = write!(
            out,
            " It needs your approval in the browser first (requires {required})."
        );
    } else if blocked.contains(&super::merge::APPROVALS_UNKNOWN) {
        let required = merge["approvals"]["required"].as_u64().unwrap_or(1);
        let _ = write!(
            out,
            " Its approvals could not be read (requires {required}): look in the browser first."
        );
    } else if blocked.contains(&super::merge::NO_MERGE_COMMITS) {
        out.push_str(" This repository allows no merge commits: merge in the browser.");
    } else if merge["ready"] == true {
        out.push_str(" Merge is in the menu (.): read it first.");
    } else if !blocked.is_empty() {
        let _ = write!(out, " Merge waits: {}.", blocked.join(", "));
    }
    out
}

/// A pull request grove can land: CI at its head, whether it is a fast-forward and touches authority paths, what
/// Land does (and that the forge then marks it merged), and what tuteur's release check said.
fn land_sentence(n: u64, whose: &str, land: &Value) -> String {
    use std::fmt::Write;
    let sha: String = land["head_sha"].as_str().unwrap_or("?").chars().take(7).collect();
    let base = land["base"].as_str().unwrap_or("main");
    let ci = land["ci"].as_str().unwrap_or("unknown");
    let mut out = format!("Pull request #{n} {whose}; CI is {ci} at {sha}. ");
    let ff = land["fast_forward"].as_bool();
    let authority: Option<Vec<&str>> = land["authority_paths"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect());
    match ff {
        Some(true) => {
            let _ = write!(out, "It is a fast-forward of {base}");
        }
        Some(false) => {
            let _ = write!(
                out,
                "It is not a fast-forward of {base} (as of the last fetch): rebase it first; git would refuse the push."
            );
            return out;
        }
        None => {
            out.push_str(
                "Whether it is a fast-forward is unknown until a fetch brings its head (grove sync)",
            );
        }
    }
    match &authority {
        Some(paths) if paths.is_empty() => out.push_str(" and touches no authority path. "),
        Some(paths) => {
            let _ = write!(
                out,
                " and touches authority paths ({}): read them before it lands. ",
                paths.join(", ")
            );
        }
        None => out.push_str("; the authority paths it touches are unknown. "),
    }
    let _ = write!(
        out,
        "Land pushes {sha} to {base}; the forge marks the pull request merged when its commit reaches {base}."
    );
    let release = &land["release"];
    if let Some(version) = release["version"].as_str() {
        let _ = match release["verdict"].as_str() {
            Some("pass") => write!(
                out,
                " tuteur release check says {sha} may be v{version}: Land and tag then signs and pushes the tag."
            ),
            Some("unavailable") => write!(
                out,
                " Land and tag v{version} needs tuteur release check, which is not available ({}): Land only.",
                release["why"].as_str().unwrap_or("?")
            ),
            _ => {
                let reasons: Vec<&str> = release["reasons"]
                    .as_array()
                    .map(|r| r.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                write!(
                    out,
                    " tuteur release check says {sha} is not yet v{version} ({}): Land only.",
                    reasons.join("; ")
                )
            }
        };
    }
    let ready = ci == "success" && ff == Some(true) && authority.as_ref().is_some_and(Vec::is_empty);
    if !ready {
        out.push_str(" Enter opens it; Land is in the menu (.).");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(pairs: &[(&str, Value)]) -> BTreeMap<String, Fact<Value>> {
        pairs
            .iter()
            .map(|(k, v)| {
                (
                    (*k).to_string(),
                    Fact::known(v.clone(), "test", std::time::SystemTime::UNIX_EPOCH),
                )
            })
            .collect()
    }

    #[test]
    fn sentences() {
        use serde_json::json;
        let unpushed = facts(&[
            ("branch", json!("main")),
            ("upstream", json!("origin/main")),
            ("ahead", json!(2)),
        ]);
        assert_eq!(
            sentence("git.unpushed", "", &unpushed),
            "2 commits on main are not on origin/main yet. Push them."
        );
        let none = facts(&[("branch", json!("feature")), ("upstream", Value::Null)]);
        assert_eq!(
            sentence("git.unpushed", "", &none),
            "feature has no upstream yet. Push it, and set one."
        );
        assert_eq!(sentence("odd.kind", "a title", &facts(&[])), "a title.");
        assert_eq!(verb("odd.kind"), "Look");
    }

    #[test]
    fn every_verb_has_a_short_word() {
        for kind in [
            "git.unpushed",
            "git.behind",
            "git.dirty",
            "git.worktrees",
            "run.review",
            "run.stopped",
            "runner.stopped",
            "pin.behind",
            "host.step",
            "host.report",
            "pot.doctor",
            "release.unreleased",
            "plan.sign",
            "plan.land",
            "forge.pr",
            "forge.ci",
            "forge.credential",
            "ask",
            "task.review",
            "check.failed",
            "check.unrun",
            "facts.unpushed",
            "odd.kind",
        ] {
            let verb = verb(kind);
            assert!(WORDS.iter().any(|(v, _)| *v == verb), "{verb} has no word");
        }
        for (_, word) in WORDS {
            assert!(word.chars().count() <= 6, "{word}");
        }
        assert_eq!(word("Land and tag"), "Tag");
        assert_eq!(word("Discard run"), "Discard");
    }
}
