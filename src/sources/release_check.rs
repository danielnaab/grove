//! `tuteur release check -C REPO --json VERSION SHA`: whether a commit may be tagged as release VERSION, and the
//! steps that tag it, as tuteur publishes them (the owner of a fact publishes its command). grove's Land and tag
//! shows those steps and gates them by the class tuteur gives each; it builds no tag command of its own.
//!
//! The shape grove expects (`release-check/1`, being built in tuteur in parallel; reconciled by the lead):
//!
//! ```json
//! { "schema": "release-check/1", "version": "0.4.2", "tag": "v0.4.2", "sha": "<40 hex>",
//!   "verdict": "ok",
//!   "reasons": [ { "rule": "changelog", "ok": true, "detail": "CHANGELOG.md has a v0.4.2 section" } ],
//!   "next": [ { "argv": ["git", "-C", "/abs", "tag", "-s", "v0.4.2", "<sha>", "-m", "v0.4.2"], "cwd": "/abs", "class": "sign" },
//!             { "argv": ["git", "-C", "/abs", "push", "origin", "v0.4.2"], "cwd": "/abs", "class": "push" } ] }
//! ```
//!
//! Read leniently, as every contract: unknown fields are ignored; a reason may be a plain string; `verdict` is
//! `ok`, `fail` or `unknown`; a step's `class` is `read`, `local`, `push` or `sign`, and a step with any other class,
//! or no argv, becomes text for a person (it never runs). `next` counts only when the verdict is `ok` and `sha`, when
//! given, is the commit asked about.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::step::{Class, Step};

/// What tuteur said of a commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    /// `ok`, `fail` or `unknown`.
    pub verdict: String,
    /// Each rule's finding, for people.
    pub reasons: Vec<String>,
    /// The steps that tag the release, empty unless the verdict is `ok`.
    pub next: Vec<Step>,
}

impl Check {
    pub fn ok(&self) -> bool {
        self.verdict == "ok"
    }
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    verdict: String,
    #[serde(default)]
    sha: Option<String>,
    #[serde(default)]
    reasons: Vec<RawReason>,
    #[serde(default)]
    next: Vec<RawStep>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawReason {
    Text(String),
    Rule {
        #[serde(default)]
        rule: Option<String>,
        #[serde(default)]
        ok: Option<bool>,
        #[serde(default)]
        detail: Option<String>,
        #[serde(default)]
        message: Option<String>,
    },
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
    let verdict = match raw.verdict.as_str() {
        "ok" | "fail" | "unknown" => raw.verdict.clone(),
        "" => return Err("no verdict".into()),
        other => format!("unknown ({other})"),
    };
    let reasons = raw
        .reasons
        .into_iter()
        .map(|r| match r {
            RawReason::Text(text) => text,
            RawReason::Rule {
                rule,
                ok,
                detail,
                message,
            } => {
                let text = detail.or(message).unwrap_or_default();
                let mark = match ok {
                    Some(true) => "ok",
                    Some(false) => "no",
                    None => "?",
                };
                match rule {
                    Some(rule) => format!("{rule} {mark}: {text}"),
                    None => format!("{mark}: {text}"),
                }
            }
        })
        .collect();
    if let Some(said) = raw.sha.filter(|s| !s.is_empty() && s != sha) {
        return Err(format!("it checked {said}, not {sha}"));
    }
    let next = if verdict == "ok" {
        raw.next
            .into_iter()
            .map(|s| {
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
            })
            .collect()
    } else {
        Vec::new()
    };
    Ok(Check {
        verdict,
        reasons,
        next,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_verdict_reasons_and_steps() {
        let json = br#"{"schema": "release-check/1", "verdict": "ok", "sha": "abc", "extra": 1,
            "reasons": ["plain", {"rule": "changelog", "ok": true, "detail": "has v1.0.0"}],
            "next": [{"argv": ["git", "tag", "-s", "v1.0.0", "abc", "-m", "v1.0.0"], "cwd": "/r", "class": "sign"},
                     {"argv": ["git", "push", "origin", "v1.0.0"], "class": "push"},
                     {"argv": ["rm", "-rf", "/"], "cwd": "/r", "class": "host"}]}"#;
        let check = parse(json, "abc", Path::new("/r")).unwrap();
        assert!(check.ok());
        assert_eq!(check.reasons, ["plain", "changelog ok: has v1.0.0"]);
        assert_eq!(check.next[0].class(), Class::Sign);
        assert_eq!(
            check.next[1],
            Step::run(["git", "push", "origin", "v1.0.0"], Path::new("/r"), Class::Push)
        );
        assert_eq!(check.next[2].class(), Class::Manual);
    }

    #[test]
    fn steps_count_only_when_ok_and_for_the_commit_asked() {
        let fail = br#"{"verdict": "fail", "reasons": ["no changelog section"], "next": [{"argv": ["x"], "class": "read"}]}"#;
        let check = parse(fail, "abc", Path::new("/r")).unwrap();
        assert!(!check.ok());
        assert_eq!(check.next, []);
        let other = br#"{"verdict": "ok", "sha": "def"}"#;
        assert!(parse(other, "abc", Path::new("/r")).unwrap_err().contains("def"));
        assert!(parse(b"{}", "abc", Path::new("/r")).is_err());
    }
}
