//! `pot doctor --json`, contract `doctor/1` (pot 0.7.0; see `tests/contracts/`).
//!
//! grove keeps what a host report needs: the pot version the root was built with, the root, whether pot is on
//! (`active`), whether `pot doctor` marks nothing (`ok`), the backend `pot CMD` runs under, and each backend's
//! name, whether it works and whether the root selects it, and each row `pot doctor` marks (its `text`, and the
//! binding's `fix` when pot gives one), for the inbox's `pot.doctor` items. The rest of the document is the host's
//! own business. Fields grove does not know are ignored.
//!
//! A marked binding with no file (an ssh agent's `SSH_AUTH_SOCK`, `nix` on `PATH`) is a fact about the shell that
//! ran `pot doctor`, not about the host: grove's shell may lack what the person's has (pot review finding 16), so
//! such a mark says so (`shell`).

use serde::{Deserialize, Serialize};

/// A host's pot, as a host report carries it: known facts, or `unknown` with the reason.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostPot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<Root>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs_under: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub backends: Vec<Backend>,
    /// The rows `pot doctor` marks (`!`). A report from grove 0.3.0 has none, even with `ok: false`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Mark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unknown: Option<String>,
    pub source: String,
    pub observed_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Root {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub manifest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backend {
    pub name: String,
    #[serde(default)]
    pub works: bool,
    #[serde(default)]
    pub selected: bool,
}

/// One row `pot doctor` marks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    /// Which row: `launcher`, `grants`, `resources`, `state`, `workspace`, `backends/NAME`,
    /// `bindings/CAPABILITY/SELECTOR`.
    pub check: String,
    /// pot's text for people.
    pub text: String,
    /// What makes it right, when pot says (a binding's refresh, `chmod 600 PATH`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// It depends on the environment of the shell that ran `pot doctor` (a binding with no file).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shell: bool,
}

pub const SOURCE: &str = "pot doctor --json";

impl HostPot {
    pub fn unknown(reason: impl Into<String>, observed_at: String) -> HostPot {
        HostPot {
            version: None,
            root: None,
            active: None,
            ok: None,
            runs_under: None,
            backends: Vec::new(),
            marks: Vec::new(),
            unknown: Some(reason.into()),
            source: SOURCE.into(),
            observed_at,
        }
    }

    /// `pot 0.7.0, on, runs under bubblewrap`, plus `, pot doctor marks a row` when it does.
    pub fn display(&self) -> String {
        let mut line = format!("pot {}", self.version.as_deref().unwrap_or("?"));
        match self.active {
            Some(true) => line.push_str(", on"),
            Some(false) => line.push_str(", off"),
            None => {}
        }
        match &self.runs_under {
            Some(backend) => {
                line.push_str(", runs under ");
                line.push_str(backend);
            }
            None => line.push_str(", no backend selected"),
        }
        if self.ok == Some(false) {
            line.push_str(", pot doctor marks a row");
        }
        line
    }
}

#[derive(Deserialize)]
struct Document {
    version: u64,
    #[serde(default)]
    pot: Option<String>,
    #[serde(default)]
    root: Option<Root>,
    #[serde(default)]
    active: Option<bool>,
    #[serde(default)]
    ok: Option<bool>,
    #[serde(default)]
    backends: Vec<Backend>,
    #[serde(default, rename = "runsUnder")]
    runs_under: Option<RunsUnder>,
}

#[derive(Deserialize)]
struct RunsUnder {
    #[serde(default)]
    backend: Option<String>,
}

/// The marked rows of a doctor/1 document, in a stable order (by `check`).
fn marks(doc: &serde_json::Value) -> Vec<Mark> {
    use serde_json::Value;
    let text = |row: &Value| row["text"].as_str().unwrap_or_default().to_string();
    let marked = |row: &Value| row["marked"].as_bool() == Some(true);
    let mut marks = Vec::new();
    for name in ["launcher", "grants", "resources", "state", "workspace"] {
        if marked(&doc[name]) {
            marks.push(Mark {
                check: name.into(),
                text: text(&doc[name]),
                fix: None,
                shell: false,
            });
        }
    }
    for row in doc["backends"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| marked(r))
    {
        marks.push(Mark {
            check: format!("backends/{}", row["name"].as_str().unwrap_or("?")),
            text: text(row),
            fix: None,
            shell: false,
        });
    }
    for row in doc["bindings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| marked(r))
    {
        marks.push(Mark {
            check: format!(
                "bindings/{}/{}",
                row["capability"].as_str().unwrap_or("?"),
                row["selector"].as_str().unwrap_or("?")
            ),
            text: text(row),
            fix: row["fix"].as_str().map(str::to_string),
            shell: row["file"].is_null(),
        });
    }
    marks.sort_by(|a, b| a.check.cmp(&b.check));
    marks
}

/// Read `doctor/1`.
pub fn parse(json: &[u8], observed_at: String) -> Result<HostPot, String> {
    let doc: Document = serde_json::from_slice(json).map_err(|e| format!("not doctor/1 JSON: {e}"))?;
    let value: serde_json::Value =
        serde_json::from_slice(json).map_err(|e| format!("not doctor/1 JSON: {e}"))?;
    if doc.version != 1 {
        return Err(format!(
            "doctor/{} is newer than grove reads (doctor/1)",
            doc.version
        ));
    }
    Ok(HostPot {
        version: doc.pot,
        root: doc.root,
        active: doc.active,
        ok: doc.ok,
        runs_under: doc.runs_under.and_then(|r| r.backend),
        backends: doc.backends,
        marks: marks(&value),
        unknown: None,
        source: SOURCE.into(),
        observed_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!(
            "{}/tests/contracts/doctor-1/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    #[test]
    fn golden_on_and_off() {
        let on = parse(&fixture("on.json"), "t".into()).unwrap();
        assert_eq!(on.version.as_deref(), Some("0.7.0"));
        assert_eq!(
            on.root.as_ref().and_then(|r| r.name.as_deref()),
            Some("home-manager")
        );
        assert_eq!((on.active, on.ok), (Some(true), Some(true)));
        assert_eq!(on.runs_under.as_deref(), Some("bubblewrap"));
        assert_eq!(
            on.backends,
            vec![
                Backend {
                    name: "bubblewrap".into(),
                    works: true,
                    selected: true
                },
                Backend {
                    name: "container".into(),
                    works: false,
                    selected: false
                },
            ]
        );
        assert_eq!(on.display(), "pot 0.7.0, on, runs under bubblewrap");
        let off = parse(&fixture("off.json"), "t".into()).unwrap();
        assert_eq!((off.active, off.ok), (Some(false), Some(false)));
        assert_eq!(
            off.display(),
            "pot 0.7.0, off, runs under bubblewrap, pot doctor marks a row"
        );
    }

    #[test]
    fn marked_rows() {
        let off = parse(&fixture("off.json"), "t".into()).unwrap();
        assert_eq!(
            off.marks,
            vec![Mark {
                check: "bindings/credential/api.missing.example".into(),
                text:
                    "credential api.missing.example: file ~/gone is missing: make-token, saved with mode 600"
                        .into(),
                fix: Some("make-token, saved with mode 600".into()),
                shell: false,
            }]
        );
        let on = parse(&fixture("on.json"), "t".into()).unwrap();
        assert_eq!(on.marks, []);
        // A binding with no file (pot probes this shell's environment for it) depends on the shell grove ran in.
        let agent = br#"{"version": 1, "ok": false, "launcher": {"text": "launcher", "marked": true},
            "backends": [{"name": "container", "text": "container: no engine", "marked": true}],
            "bindings": [{"capability": "git.fetch", "selector": "forge", "file": null, "fix": null,
                          "text": "git.fetch forge: ssh agent (SSH_AUTH_SOCK unset: fetches fail)", "marked": true}]}"#;
        let marks = parse(agent, "t".into()).unwrap().marks;
        let checks: Vec<(&str, bool)> = marks.iter().map(|m| (m.check.as_str(), m.shell)).collect();
        assert_eq!(
            checks,
            [
                ("backends/container", false),
                ("bindings/git.fetch/forge", true),
                ("launcher", false)
            ]
        );
    }

    #[test]
    fn lenient_but_versioned() {
        let newer =
            br#"{"version": 1, "pot": "0.9.0", "new": {"x": 1}, "backends": [{"name": "b", "kind": "new"}]}"#;
        let pot = parse(newer, "t".into()).unwrap();
        assert_eq!(pot.version.as_deref(), Some("0.9.0"));
        assert_eq!(pot.display(), "pot 0.9.0, no backend selected");
        assert_eq!(
            parse(br#"{"version": 2}"#, "t".into()).unwrap_err(),
            "doctor/2 is newer than grove reads (doctor/1)"
        );
    }
}
