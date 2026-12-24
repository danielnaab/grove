//! Who acts first on an item: its tier (`docs/concepts/tiers.md` §1-3).
//!
//! The tier is a pure function of the item's kind, verb, facts and `where`, and the host grove runs on. It reads
//! nothing, so it is the same in `grove inbox`, `--json`, the saved inbox, `grove watch` and the dashboard. The
//! first rule that holds decides:
//!
//! 1. `where` is not this host: `elsewhere` (§3).
//! 2. The verb starts with `Waiting on`: `housekeeping` (inbox note §18).
//! 3. `git.*`, `pin.behind`, `check.unrun`, `facts.unpushed`: `housekeeping` (commit facts §5).
//! 4. `release.unreleased`: `agents` (§2.1).
//! 5. `forge.ci`: `agents` (§2.2).
//! 6. `forge.pr`: whose next step it is (§2.3, `pull`; an upgrade bot's is `agents`, §2.4).
//! 7. Every other kind (`task.review` among them): `needs_you`.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::fact::Fact;

/// Daniel decides or confirms: listed in full; exit 10, `blocked`.
pub const NEEDS_YOU: &str = "needs_you";
/// An agent acts first; Daniel's part, if any, comes later as a needs-you item: one line per repository; exit 11.
pub const AGENTS: &str = "agents";
/// Chores that can wait: one line per repository.
pub const HOUSEKEEPING: &str = "housekeeping";
/// The item runs on another host: one line per host here, in full on that host.
pub const ELSEWHERE: &str = "elsewhere";

/// The tiers, in the order the inbox shows them.
pub const TIERS: [&str; 4] = [NEEDS_YOU, AGENTS, ELSEWHERE, HOUSEKEEPING];

/// How a verb starts when the next step is someone else's (`Waiting on PR`): such an item is housekeeping.
pub const WAITING_ON: &str = "Waiting on";

/// The tier of an item of `kind` with `verb` and `facts`, whose steps run on `where_`, seen from `host`.
pub fn of(
    kind: &str,
    verb: &str,
    facts: &BTreeMap<String, Fact<Value>>,
    where_: &str,
    host: &str,
) -> &'static str {
    if where_ != host {
        ELSEWHERE
    } else if verb.starts_with(WAITING_ON)
        || kind.starts_with("git.")
        || matches!(kind, "pin.behind" | "check.unrun" | "facts.unpushed")
    {
        HOUSEKEEPING
    } else if kind == "release.unreleased" || kind == "forge.ci" {
        AGENTS
    } else if kind == "forge.pr" {
        pull(facts)
    } else {
        NEEDS_YOU
    }
}

/// A `forge.pr`'s tier, from its `pull`, `merge` and `land` facts (§2.3's table; the first row that holds).
fn pull(facts: &BTreeMap<String, Fact<Value>>) -> &'static str {
    let value = |name: &str| facts.get(name).and_then(|f| f.value.as_ref().ok());
    let Some(pull) = value("pull") else {
        return NEEDS_YOU;
    };
    // 1. Daniel was asked.
    if pull["review_requested"] == true {
        return NEEDS_YOU;
    }
    // An upgrade bot's (tuteur's `patterns/upgrade`): an agent checks it first, whoever merges (Daniel, 2026-12-16).
    if pull["upgrade"] == true {
        return AGENTS;
    }
    // 2. his own (the head is not `agent/*`).
    if pull["agent"] != true {
        return NEEDS_YOU;
    }
    // 3. still a draft; 4. waiting on CI, or CI to fix.
    if pull["draft"] == true
        || matches!(
            pull.pointer("/ci/state").and_then(Value::as_str),
            Some("failure" | "pending")
        )
    {
        return AGENTS;
    }
    let merge = value("merge");
    let blocked_by = |word: &str| {
        merge
            .and_then(|m| m["blocked_by"].as_array())
            .is_some_and(|b| b.iter().any(|w| w == word))
    };
    // 5. a conflict: a rebase is the agent's.
    if blocked_by("not mergeable") {
        return AGENTS;
    }
    // 6, 7. a release branch lands through a plan, which Daniel signs, unless it needs a rebase first.
    let release = pull["head"]
        .as_str()
        .is_some_and(|h| super::land::release_version(h).is_some());
    if release {
        let rebase = value("land").is_some_and(|l| l["fast_forward"] == false);
        return if rebase { AGENTS } else { NEEDS_YOU };
    }
    // A repository that allows no merge commits: grove offers no merge, so it is Daniel's to merge in the browser
    // (§2.3: `merge commits not allowed` keeps row 9), even where an agent may merge.
    if blocked_by(super::merge::NO_MERGE_COMMITS) {
        return NEEDS_YOU;
    }
    // 8. an agent may merge it; 9. his merge or his approval; 10. no merge fact: grove cannot say an agent may.
    match merge.and_then(|m| m["merger"].as_str()) {
        Some("agent") => AGENTS,
        _ => NEEDS_YOU,
    }
}

/// The words a tier's heading and its item's class line use: `for agents`, `elsewhere`, `housekeeping`; none for
/// `needs_you`.
pub fn heading(tier: &str) -> Option<&'static str> {
    match tier {
        AGENTS => Some("for agents"),
        ELSEWHERE => Some("elsewhere"),
        HOUSEKEEPING => Some(HOUSEKEEPING),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::SystemTime;

    fn facts(pairs: &[(&str, Value)]) -> BTreeMap<String, Fact<Value>> {
        pairs
            .iter()
            .map(|(k, v)| {
                (
                    (*k).to_string(),
                    Fact::known(v.clone(), "test", SystemTime::UNIX_EPOCH),
                )
            })
            .collect()
    }

    fn agents_pull(ci: &str) -> Value {
        json!({ "agent": true, "review_requested": false, "draft": false, "head": "agent/docs", "ci": { "state": ci } })
    }

    fn pr(pairs: &[(&str, Value)]) -> &'static str {
        of("forge.pr", "Open PR", &facts(pairs), "here", "here")
    }

    #[test]
    fn rules_before_the_kind() {
        let none = BTreeMap::new();
        assert_eq!(of("host.step", "Switch", &none, "mac", "here"), ELSEWHERE);
        assert_eq!(of("git.dirty", "See changes", &none, "mac", "here"), ELSEWHERE);
        assert_eq!(
            of("release.unreleased", "Waiting on PR", &none, "here", "here"),
            HOUSEKEEPING
        );
        assert_eq!(of("git.unpushed", "Push", &none, "here", "here"), HOUSEKEEPING);
        assert_eq!(of("pin.behind", "Bump", &none, "here", "here"), HOUSEKEEPING);
        assert_eq!(
            of("check.unrun", "Run check", &none, "here", "here"),
            HOUSEKEEPING
        );
        assert_eq!(
            of("facts.unpushed", "Push notes", &none, "here", "here"),
            HOUSEKEEPING
        );
        assert_eq!(
            of("release.unreleased", "Prepare release", &none, "here", "here"),
            AGENTS
        );
        assert_eq!(of("forge.ci", "Open CI", &none, "here", "here"), AGENTS);
        for kind in [
            "plan.sign",
            "plan.land",
            "run.review",
            "run.stopped",
            "host.step",
            "pot.doctor",
            "ask",
            "task.review",
            "check.failed",
        ] {
            assert_eq!(of(kind, "Do", &none, "here", "here"), NEEDS_YOU, "{kind}");
        }
    }

    #[test]
    fn whose_pull_request_it_is() {
        // 1. review requested, even an agent's; 2. Daniel's own, even with red CI.
        let mut asked = agents_pull("failure");
        asked["review_requested"] = json!(true);
        assert_eq!(pr(&[("pull", asked)]), NEEDS_YOU);
        assert_eq!(
            pr(&[("pull", json!({ "review_requested": true, "checked_out": false }))]),
            NEEDS_YOU
        );
        let mut own = agents_pull("failure");
        own["agent"] = json!(false);
        assert_eq!(pr(&[("pull", own.clone())]), NEEDS_YOU);
        // An upgrade bot's: for agents, even green with the merge Daniel's; unless he was asked to review it.
        let mut upgrade = own;
        upgrade["upgrade"] = json!(true);
        upgrade["ci"]["state"] = json!("success");
        let yours = json!({ "merger": "you", "blocked_by": [] });
        assert_eq!(pr(&[("pull", upgrade.clone()), ("merge", yours)]), AGENTS);
        upgrade["review_requested"] = json!(true);
        assert_eq!(pr(&[("pull", upgrade)]), NEEDS_YOU);
        // 3. draft; 4. CI pending or failing.
        let mut draft = agents_pull("success");
        draft["draft"] = json!(true);
        assert_eq!(pr(&[("pull", draft)]), AGENTS);
        assert_eq!(pr(&[("pull", agents_pull("pending"))]), AGENTS);
        assert_eq!(pr(&[("pull", agents_pull("failure"))]), AGENTS);
        // 5. not mergeable, whoever merges.
        let conflict = json!({ "merger": "you", "blocked_by": ["not mergeable"] });
        assert_eq!(
            pr(&[("pull", agents_pull("success")), ("merge", conflict)]),
            AGENTS
        );
        // 8, 9, 10: merger agent, merger you (also blocked only by mergeable unknown), no merge fact.
        let agent = json!({ "merger": "agent", "blocked_by": [] });
        assert_eq!(
            pr(&[("pull", agents_pull("success")), ("merge", agent.clone())]),
            AGENTS
        );
        // Merge commits not allowed: Daniel's, even where an agent may merge (§2.3's bullet).
        let no_merge_commits = json!({ "merger": "agent", "blocked_by": ["merge commits not allowed"] });
        assert_eq!(
            pr(&[("pull", agents_pull("success")), ("merge", no_merge_commits)]),
            NEEDS_YOU
        );
        let you = json!({ "merger": "you", "blocked_by": ["mergeable unknown"] });
        assert_eq!(pr(&[("pull", agents_pull("success")), ("merge", you)]), NEEDS_YOU);
        assert_eq!(pr(&[("pull", agents_pull("none"))]), NEEDS_YOU);
        // 6, 7: a release branch, fast-forward or not, even where an agent may merge.
        let mut release = agents_pull("success");
        release["head"] = json!("agent/release-0.4.2");
        let ff = |v: bool| json!({ "fast_forward": v });
        assert_eq!(
            pr(&[
                ("pull", release.clone()),
                ("merge", agent.clone()),
                ("land", ff(true))
            ]),
            NEEDS_YOU
        );
        assert_eq!(pr(&[("pull", release.clone()), ("land", ff(false))]), AGENTS);
        // Whether it is a fast-forward unknown (null), or no land fact at all: never moved to an agent.
        assert_eq!(
            pr(&[
                ("pull", release.clone()),
                ("merge", agent.clone()),
                ("land", json!({ "fast_forward": null }))
            ]),
            NEEDS_YOU
        );
        assert_eq!(pr(&[("pull", release), ("merge", agent)]), NEEDS_YOU);
    }
}
