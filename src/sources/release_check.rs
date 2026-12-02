//! `tuteur release check -C REPO --json VERSION COMMIT`, contract `release-check/1` (tuteur's
//! `contracts/release-check-1.md`, copied into `tests/contracts/`): whether a commit may be tagged as release
//! VERSION, and the steps that tag it, as tuteur publishes them (the owner of a fact publishes its command).
//! grove's Land and tag shows those steps and gates them by the class tuteur gives each; it builds no tag command.
//!
//! grove reads, leniently: `version` (1), `commit` (must be the commit asked about), `result` (`pass`, `fail`,
//! `unknown`), `rules` (each `{status, reason}`; those that neither pass nor skip become the reasons), and `next`
//! (`{class, cwd, argv}`, used only when `result` is `pass`). A step's class is `read`, `local`, `push` or `sign`; a
//! step with any other class, no argv or a relative `cwd` becomes text for a person (it never runs). tuteur exits 0
//! only when the commit is ready (1 not ready, 2 usage, 3 unknown), also without `--json`, so its check as a step
//! stops a sequence before the tag.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::step::{Class, Step};

/// What tuteur said of a commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    /// tuteur's `result`: `pass`, `fail` or `unknown`.
    pub verdict: String,
    /// The rules that did not pass, `RULE STATUS: REASON`, for people.
    pub reasons: Vec<String>,
    /// The steps that tag the release, empty unless the result is `pass`.
    pub next: Vec<Step>,
}

impl Check {
    pub fn ok(&self) -> bool {
        self.verdict == "pass"
    }
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    version: Option<u64>,
    #[serde(default)]
    commit: Option<String>,
    #[serde(default)]
    result: String,
    #[serde(default)]
    rules: BTreeMap<String, RawRule>,
    #[serde(default)]
    next: Vec<RawStep>,
}

#[derive(Deserialize)]
struct RawRule {
    #[serde(default)]
    status: String,
    #[serde(default)]
    reason: Option<String>,
}

#[derive(Deserialize)]
struct RawStep {
    #[serde(default)]
    argv: Vec<String>,
    #[serde(default)]
    cwd: Option<PathBuf>,
    #[serde(default)]
    class: String,
}

/// Read tuteur's JSON for `sha`; steps without a `cwd` run in `checkout`.
pub fn parse(bytes: &[u8], sha: &str, checkout: &Path) -> Result<Check, String> {
    let raw: Raw = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if raw.version != Some(1) {
        return Err(format!(
            "not release-check/1 (version {})",
            raw.version.map_or_else(|| "missing".into(), |v| v.to_string())
        ));
    }
    let verdict = match raw.result.as_str() {
        "pass" | "fail" | "unknown" => raw.result.clone(),
        "" => return Err("no result".into()),
        other => format!("unknown ({other})"),
    };
    match raw.commit.as_deref() {
        Some(c) if c == sha => {}
        Some(c) => return Err(format!("it checked {c}, not {sha}")),
        None => return Err("no commit".into()),
    }
    let reasons = raw
        .rules
        .iter()
        .filter(|(_, r)| r.status != "pass" && r.status != "skip")
        .map(|(name, r)| match &r.reason {
            Some(reason) => format!("{name} {}: {reason}", r.status),
            None => format!("{name} {}", r.status),
        })
        .collect();
    let next = if verdict == "pass" {
        raw.next.into_iter().map(|s| step(s, checkout)).collect()
    } else {
        Vec::new()
    };
    Ok(Check {
        verdict,
        reasons,
        next,
    })
}

fn step(s: RawStep, checkout: &Path) -> Step {
    let class = match s.class.as_str() {
        "read" => Some(Class::Read),
        "local" => Some(Class::Local),
        "push" => Some(Class::Push),
        "sign" => Some(Class::Sign),
        _ => None,
    };
    let cwd = s.cwd.unwrap_or_else(|| checkout.to_path_buf());
    match class {
        Some(class) if !s.argv.is_empty() && cwd.is_absolute() => Step::run(s.argv, &cwd, class),
        _ => Step::manual(format!(
            "tuteur published a step grove does not run (class {:?}): {}",
            s.class,
            s.argv.join(" ")
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// tuteur's golden fixture, and the commit it checked.
    fn fixture(name: &str) -> (Vec<u8>, String) {
        let bytes = std::fs::read(format!(
            "{}/tests/contracts/release-check-1/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let commit = v["commit"].as_str().unwrap().to_string();
        (bytes, commit)
    }

    const REPO: &str = "/home/ada/src/page-rules";

    #[test]
    fn ready_gives_tuteurs_steps_with_their_classes() {
        let (bytes, commit) = fixture("ready.json");
        let check = parse(&bytes, &commit, Path::new(REPO)).unwrap();
        assert!(check.ok());
        assert_eq!(check.reasons, Vec::<String>::new());
        let cwd = Path::new(REPO);
        assert_eq!(
            check.next,
            [
                Step::run(
                    ["git", "tag", "-s", "-m", "page-rules v1.1.0", "v1.1.0", &commit],
                    cwd,
                    Class::Sign
                ),
                Step::run(["git", "tag", "-v", "v1.1.0"], cwd, Class::Read),
                Step::run(["git", "push", "origin", "refs/tags/v1.1.0"], cwd, Class::Push),
                Step::run(
                    ["tuteur", "release", "verify", "-C", REPO, "--json", "v1.1.0"],
                    cwd,
                    Class::Read
                ),
            ]
        );
    }

    #[test]
    fn not_ready_and_unknown_give_the_rules_that_did_not_pass_and_no_steps() {
        let (bytes, commit) = fixture("not-ready.json");
        let check = parse(&bytes, &commit, Path::new(REPO)).unwrap();
        assert!(!check.ok());
        assert_eq!(check.verdict, "fail");
        assert_eq!(check.reasons, ["docs fail: docs still name v1.0.0: USING.md:1"]);
        assert_eq!(check.next, []);

        let (bytes, commit) = fixture("unknown.json");
        let check = parse(&bytes, &commit, Path::new(REPO)).unwrap();
        assert_eq!(check.verdict, "unknown");
        assert_eq!(check.reasons.len(), 1);
        assert!(
            check.reasons[0].starts_with("tag unknown: can't list tags at"),
            "{:?}",
            check.reasons
        );
        assert_eq!(check.next, []);
    }

    #[test]
    fn another_commit_or_version_is_refused_and_odd_steps_never_run() {
        let (bytes, _) = fixture("ready.json");
        assert!(
            parse(&bytes, "abc", Path::new(REPO))
                .unwrap_err()
                .contains("not abc")
        );
        let v2 = br#"{"version": 2, "commit": "abc", "result": "pass"}"#;
        assert!(
            parse(v2, "abc", Path::new(REPO))
                .unwrap_err()
                .contains("version 2")
        );
        let odd = br#"{"version": 1, "commit": "abc", "result": "pass", "extra": true,
            "next": [{"class": "host", "cwd": "/r", "argv": ["rm", "-rf", "/"]},
                     {"class": "read", "cwd": "relative", "argv": ["x"]},
                     {"class": "push", "argv": ["git", "push", "origin", "refs/tags/v1.0.0"]}]}"#;
        let check = parse(odd, "abc", Path::new("/r")).unwrap();
        assert_eq!(check.next[0].class(), Class::Manual);
        assert_eq!(check.next[1].class(), Class::Manual);
        assert_eq!(
            check.next[2],
            Step::run(
                ["git", "push", "origin", "refs/tags/v1.0.0"],
                Path::new("/r"),
                Class::Push
            )
        );
    }
}
