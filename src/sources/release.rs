//! `tuteur release verify -C REPO --json TAG`, contract `release/1` (tuteur 0.3.1; see `tests/contracts/`).
//!
//! grove keeps what the convergence view shows of a provider's latest release: tuteur's `result`, and of the
//! signature (its principal and class), the release branch and each mirror, the status and the reason. The NAR
//! hash is tuteur's to compare with a lock. A status grove does not know is `unknown`, as the contract says.

use serde::{Deserialize, Serialize};

/// A release tag, as tuteur checked it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Release {
    pub tag: String,
    pub result: String,
    pub signature: Signature,
    pub branch: Branch,
    pub mirrors: Mirrors,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signature {
    #[serde(default)]
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub principal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branch {
    #[serde(default)]
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mirrors {
    #[serde(default)]
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default)]
    pub remotes: Vec<Remote>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remote {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

pub const SOURCE: &str = "tuteur release verify";

impl Release {
    /// `pass (signed by daniel@person, on main, on every remote)`, else the result and each fact that did not
    /// pass, with tuteur's reason: `unknown (signature: no signers file; mirrors: origin: …)`.
    pub fn display(&self) -> String {
        if self.result == "pass" {
            let by = self.signature.principal.as_deref().unwrap_or("?");
            let on = self.branch.name.as_deref().unwrap_or("?");
            return format!("pass (signed by {by}, on {on}, on every remote)");
        }
        let facts: Vec<String> = [
            ("signature", &self.signature.status, &self.signature.reason),
            ("branch", &self.branch.status, &self.branch.reason),
            ("mirrors", &self.mirrors.status, &self.mirrors.reason),
        ]
        .into_iter()
        .filter(|(_, status, _)| status.as_str() != "pass")
        .map(|(fact, status, reason)| format!("{fact}: {}", reason.as_deref().unwrap_or(status)))
        .collect();
        if facts.is_empty() {
            self.result.clone()
        } else {
            format!("{} ({})", self.result, facts.join("; "))
        }
    }
}

#[derive(Deserialize)]
struct Document {
    version: u64,
    tag: String,
    commit: String,
    result: String,
    signature: Signature,
    branch: Branch,
    mirrors: Mirrors,
}

/// `pass`, `fail` and `unknown` as they are; any other status (a newer tuteur's) is `unknown`.
fn status(s: &mut String) {
    if !matches!(s.as_str(), "pass" | "fail" | "unknown") {
        *s = "unknown".into();
    }
}

/// Read `release/1` for `tag` at `commit`. A report about another tag or commit is not this release's.
pub fn parse(json: &[u8], tag: &str, commit: &str) -> Result<Release, String> {
    let mut doc: Document = serde_json::from_slice(json).map_err(|e| format!("not release/1 JSON: {e}"))?;
    if doc.version != 1 {
        return Err(format!(
            "release/{} is newer than grove reads (release/1)",
            doc.version
        ));
    }
    if doc.tag != tag || doc.commit != commit {
        return Err(format!(
            "tuteur checked {} at {}, not {tag} at {commit}",
            doc.tag,
            &doc.commit[..doc.commit.len().min(7)]
        ));
    }
    for s in [
        &mut doc.result,
        &mut doc.signature.status,
        &mut doc.branch.status,
        &mut doc.mirrors.status,
    ] {
        status(s);
    }
    for remote in &mut doc.mirrors.remotes {
        status(&mut remote.status);
    }
    Ok(Release {
        tag: doc.tag,
        result: doc.result,
        signature: doc.signature,
        branch: doc.branch,
        mirrors: doc.mirrors,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> (Vec<u8>, String, String) {
        let bytes = std::fs::read(format!(
            "{}/tests/contracts/release-1/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let (tag, commit) = (
            v["tag"].as_str().unwrap().into(),
            v["commit"].as_str().unwrap().into(),
        );
        (bytes, tag, commit)
    }

    #[test]
    fn golden_pass_fail_unknown() {
        let (json, tag, commit) = fixture("pass.json");
        let pass = parse(&json, &tag, &commit).unwrap();
        assert_eq!(pass.result, "pass");
        assert_eq!(pass.signature.principal.as_deref(), Some("daniel@person"));
        assert_eq!(pass.signature.class.as_deref(), Some("person"));
        assert_eq!(
            pass.display(),
            "pass (signed by daniel@person, on main, on every remote)"
        );

        let (json, tag, commit) = fixture("fail.json");
        let fail = parse(&json, &tag, &commit).unwrap();
        assert_eq!(fail.result, "fail");
        assert!(
            fail.display()
                .starts_with("fail (signature: v1.1.0 is annotated but unsigned; branch: ")
        );

        let (json, tag, commit) = fixture("unknown.json");
        let unknown = parse(&json, &tag, &commit).unwrap();
        assert_eq!(unknown.result, "unknown");
        assert_eq!(unknown.mirrors.remotes.len(), 2);
        assert!(
            unknown
                .display()
                .starts_with("unknown (signature: no signers file")
        );
        assert!(!unknown.display().contains("branch:"));
    }

    #[test]
    fn another_tag_or_commit_is_not_this_release() {
        let (json, tag, _) = fixture("pass.json");
        assert!(
            parse(&json, &tag, "0000000")
                .unwrap_err()
                .starts_with("tuteur checked ")
        );
        assert!(
            parse(&json, "v9.9.9", "x")
                .unwrap_err()
                .contains("not v9.9.9 at x")
        );
    }

    #[test]
    fn lenient_but_versioned() {
        let newer = br#"{"version": 1, "tag": "v1.0.0", "commit": "c", "result": "partial", "new": 1,
            "signature": {"status": "pass", "principal": "p", "class": "robot"},
            "branch": {"status": "pass", "name": "main"},
            "mirrors": {"status": "skipped", "reason": "offline", "remotes": []}}"#;
        let r = parse(newer, "v1.0.0", "c").unwrap();
        assert_eq!(
            (r.result.as_str(), r.mirrors.status.as_str()),
            ("unknown", "unknown")
        );
        assert_eq!(r.display(), "unknown (mirrors: offline)");
        let v2 = br#"{"version": 2, "tag": "v", "commit": "c", "result": "pass", "signature": {}, "branch": {}, "mirrors": {}}"#;
        assert_eq!(
            parse(v2, "v", "c").unwrap_err(),
            "release/2 is newer than grove reads (release/1)"
        );
    }
}
