//! A pot runner's status (`pot-runner-status/1`, homelab's contract: `docs/contracts/pot-runner-status-1.md` in
//! homelab): a file a root service on the runner's host writes every 5 minutes from the runner's `pot runs --json`,
//! world-readable, so grove learns of a runner's stops with no privilege (reserved-steps note §2.2, option A).
//!
//! Read leniently: unknown fields are ignored, and a state or reason grove does not know is one it does not act on.
//! The file is data, never a command: grove builds every argv from its own reads. A file that is missing, does not
//! parse, is not `pot-runner-status/1`, was observed more than an hour ago or more than 5 minutes ahead, or is not a
//! regular file only root may write (`read`) is an error (the inbox's `runner` source is unknown, exit 3).

use std::path::Path;
use std::time::{Duration, SystemTime};

use serde::Deserialize;

/// The schema this reader reads.
pub const SCHEMA: &str = "pot-runner-status/1";

/// A status older than this is stale: the timer runs every 5 minutes.
pub const STALE: Duration = Duration::from_secs(3600);

/// A status this far ahead of this host's clock is not trusted either.
pub const AHEAD: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunnerStatus {
    /// The runner's user, as the status names it.
    pub runner: String,
    /// The host the runner and its grants are on.
    pub host: String,
    pub observed_at: SystemTime,
    /// The `observed_at` text, as written (UTC).
    pub observed_text: String,
    pub pot: Option<String>,
    pub repos: Vec<RunnerRepo>,
}

/// One repository the runner may grant for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunnerRepo {
    /// The name `pot-runner-grant grant NAME` takes (not yet checked against the pattern).
    pub name: String,
    /// The URL the runner's job checks out from.
    pub url: String,
    pub newest: Option<Newest>,
    pub stop: Option<RunnerStop>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Newest {
    pub run: String,
    pub state: String,
    pub started: Option<String>,
}

/// The newest run's stop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunnerStop {
    pub run: String,
    pub reason: String,
    pub granted_since: bool,
    pub fix: Option<String>,
    /// What it waited for: `ID DIGEST` per kit, then `tree TREE` when the source has one.
    pub wanted: Vec<String>,
}

#[derive(Deserialize)]
struct Raw {
    schema: Option<String>,
    runner: Option<String>,
    host: Option<String>,
    observed_at: Option<String>,
    pot: Option<String>,
    #[serde(default)]
    repos: Vec<RawRepo>,
}

#[derive(Deserialize)]
struct RawRepo {
    name: Option<String>,
    url: Option<String>,
    newest: Option<RawNewest>,
    stop: Option<RawStop>,
}

#[derive(Deserialize)]
struct RawNewest {
    run: Option<String>,
    state: Option<String>,
    started: Option<String>,
}

#[derive(Deserialize)]
struct RawStop {
    run: Option<String>,
    reason: Option<String>,
    granted_since: Option<bool>,
    fix: Option<String>,
    #[serde(default)]
    kits: Vec<RawKit>,
}

#[derive(Deserialize)]
struct RawKit {
    id: Option<String>,
    digest: Option<String>,
    source: Option<RawSource>,
}

#[derive(Deserialize)]
struct RawSource {
    tree: Option<String>,
}

/// Read the status file at `path`, as of `now`. The error says why it is unknown, in words for `? runner: …`.
///
/// Only a file root writes is trusted: a regular file, not a symlink, owned by root, that neither its group nor others
/// may write. It is opened without following a symlink, and judged by the open file's own metadata.
pub fn read(path: &Path, now: SystemTime) -> Result<RunnerStatus, String> {
    use std::io::Read;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

    let unreadable = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::NotFound => "no status file (is the runner's status timer deployed?)".to_string(),
        _ => format!("cannot read it: {e}"),
    };
    let link = std::fs::symlink_metadata(path).map_err(unreadable)?;
    if link.file_type().is_symlink() {
        return Err(SYMLINK.into());
    }
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(i32::try_from(rustix::fs::OFlags::NOFOLLOW.bits()).expect("O_NOFOLLOW fits an int"))
        .open(path)
        .map_err(|e| {
            if e.raw_os_error() == Some(rustix::io::Errno::LOOP.raw_os_error()) {
                SYMLINK.into()
            } else {
                unreadable(e)
            }
        })?;
    let meta = file.metadata().map_err(unreadable)?;
    if !meta.is_file() {
        return Err("not a regular file".into());
    }
    let owner = trusted_owner();
    if meta.uid() != owner {
        return Err(if owner == 0 {
            format!(
                "owned by uid {}, not root: only a root-owned status is trusted",
                meta.uid()
            )
        } else {
            format!("owned by uid {}, not {owner}", meta.uid())
        });
    }
    if meta.mode() & 0o022 != 0 {
        return Err(format!(
            "writable by group or others (mode {:o}): only a status root alone may write is trusted",
            meta.mode() & 0o7777
        ));
    }
    let mut text = String::new();
    file.read_to_string(&mut text).map_err(unreadable)?;
    parse(&text, now)
}

const SYMLINK: &str = "a symlink: only the regular file the runner's host writes is trusted";

/// The uid a status file must be owned by: root. Built with the `test-hooks` feature (tests only, never a package),
/// `GROVE_TEST_RUNNER_OWNER` names another, since a test cannot make a root-owned file.
fn trusted_owner() -> u32 {
    #[cfg(feature = "test-hooks")]
    if let Some(uid) = std::env::var("GROVE_TEST_RUNNER_OWNER")
        .ok()
        .and_then(|u| u.parse().ok())
    {
        return uid;
    }
    0
}

/// The status in `text`, as of `now`.
pub fn parse(text: &str, now: SystemTime) -> Result<RunnerStatus, String> {
    let raw: Raw = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    if raw.schema.as_deref() != Some(SCHEMA) {
        return Err(format!(
            "not {SCHEMA} (schema {})",
            raw.schema.as_deref().unwrap_or("missing")
        ));
    }
    let observed_text = raw.observed_at.unwrap_or_default();
    let observed_at = crate::output::parse_timestamp(&observed_text)
        .ok_or_else(|| format!("observed_at is not a UTC time: {observed_text:?}"))?;
    if observed_at.duration_since(now).is_ok_and(|ahead| ahead > AHEAD) {
        return Err(format!(
            "observed_at is in the future ({observed_text}), more than 5 minutes ahead of this host's clock"
        ));
    }
    if now.duration_since(observed_at).is_ok_and(|age| age > STALE) {
        return Err(format!(
            "stale: observed {} ({observed_text}), more than an hour ago",
            crate::output::age(now, observed_at)
        ));
    }
    let repos = raw
        .repos
        .into_iter()
        .filter_map(|r| {
            Some(RunnerRepo {
                name: r.name?,
                url: r.url?,
                newest: r.newest.map(|n| Newest {
                    run: n.run.unwrap_or_default(),
                    state: n.state.unwrap_or_default(),
                    started: n.started,
                }),
                stop: r.stop.map(|s| RunnerStop {
                    run: s.run.unwrap_or_default(),
                    reason: s.reason.unwrap_or_default(),
                    granted_since: s.granted_since.unwrap_or(false),
                    fix: s.fix,
                    wanted: s
                        .kits
                        .into_iter()
                        .map(|k| {
                            let mut words = vec![k.id.unwrap_or_else(|| "?".into())];
                            words.extend(k.digest);
                            if let Some(tree) = k.source.and_then(|s| s.tree) {
                                words.push(format!("tree {tree}"));
                            }
                            words.join(" ")
                        })
                        .collect(),
                }),
            })
        })
        .collect();
    Ok(RunnerStatus {
        runner: raw.runner.unwrap_or_default(),
        host: raw.host.unwrap_or_default(),
        observed_at,
        observed_text,
        pot: raw.pot,
        repos,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/contracts/pot-runner-status-1")
            .join(name);
        std::fs::read_to_string(path).expect("the golden fixture")
    }

    /// Just after the fixtures' `observed_at`.
    fn soon() -> SystemTime {
        crate::output::parse_timestamp("2026-12-09T15:10:00Z").unwrap()
    }

    #[test]
    fn a_grant_stop_from_the_golden_fixture() {
        let status = parse(&fixture("stopped.json"), soon()).unwrap();
        assert_eq!(status.runner, "pot-runner");
        assert_eq!(status.host, "platform-vm");
        assert_eq!(status.pot.as_deref(), Some("0.11.1"));
        let [repo] = status.repos.as_slice() else {
            panic!("one repository")
        };
        assert_eq!(repo.name, "meetings");
        assert_eq!(repo.url, "http://10.0.0.5:9001/daniel/meetings");
        let stop = repo.stop.as_ref().unwrap();
        assert_eq!((stop.run.as_str(), stop.reason.as_str()), ("8b3f", "grant"));
        assert!(!stop.granted_since);
        assert_eq!(stop.fix.as_deref(), Some("pot grant meetings"));
        assert_eq!(
            stop.wanted[0],
            "repo:10.0.0.5:9001/daniel/meetings sha256-4f0aea7a9c1d tree 4b1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b7c8d9e"
        );
    }

    #[test]
    fn the_other_fixtures() {
        let granted = parse(&fixture("granted-since.json"), soon()).unwrap();
        assert!(granted.repos[0].stop.as_ref().unwrap().granted_since);
        let running = parse(&fixture("running.json"), soon()).unwrap();
        assert_eq!(running.repos[0].stop, None);
        assert_eq!(running.repos[0].newest.as_ref().unwrap().state, "running");
        let none = parse(&fixture("none.json"), soon()).unwrap();
        assert_eq!(none.repos[0].newest, None);
    }

    #[test]
    fn unknown_when_stale_or_not_the_contract() {
        let late = crate::output::parse_timestamp("2026-12-09T16:05:01Z").unwrap();
        let err = parse(&fixture("stopped.json"), late).unwrap_err();
        assert!(
            err.starts_with("stale: observed 1h ago (2026-12-09T15:05:00Z)"),
            "{err}"
        );
        assert!(
            parse(
                &fixture("stopped.json"),
                crate::output::parse_timestamp("2026-12-09T16:05:00Z").unwrap()
            )
            .is_ok()
        );
        assert_eq!(
            parse(r#"{"schema": "pot-runner-status/2"}"#, soon()).unwrap_err(),
            "not pot-runner-status/1 (schema pot-runner-status/2)"
        );
        assert!(parse("{", soon()).unwrap_err().starts_with("not JSON"));
        assert!(
            parse(
                r#"{"schema": "pot-runner-status/1", "observed_at": "today"}"#,
                soon()
            )
            .unwrap_err()
            .starts_with("observed_at is not a UTC time")
        );
    }
}
