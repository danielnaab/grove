//! Items from releases: `release.unreleased` per provider (a repository with a signed `vX.Y.Z` tag) whose
//! `origin/main` has commits after its latest release, and that no open landing plan names.
//!
//! The facts are the release conventions (a `CHANGELOG.md` section per tag, signed `vX.Y.Z` tags, pot's
//! `release.json`; grove does not call them `release/1`, which is tuteur's `release verify` contract) and the
//! latest release as `tuteur release verify` (release/1) checks it:
//!
//! - `latest`: the highest signed `vX.Y.Z` tag, from local tags; `verified`: release/1 of it.
//! - `unreleased`: commits on `origin/main` (as of the last fetch) after it.
//! - `conventions`: whether `CHANGELOG.md` at the latest tag has its `## vX.Y.Z` section, `vX.Y.Z` tags that are
//!   not signed (not releases), and the version file `release.json` names at `origin/main`.
//! - `prepared`: remote `agent/release-X.Y.Z` branches above the latest release (one at or below it is a left-over;
//!   `agent/release-verify`, whose name is no version, is other work).
//! - `version`: what `{version}` is: the newest (first) `CHANGELOG.md` section at `origin/main`, when it is above
//!   the latest release and not already tagged, else the next patch after the latest release that is not already tagged (tags never
//!   move). Never the highest version tag: tuteur's history holds graft's v2.x tags under its own v0.4.
//!
//! The next step is `release.prepare` from grove.toml (Decision 3), class `push`, in the checkout. Without it, or
//! when a release branch is already prepared (one open release branch per repository), the step is manual:
//! choosing a version makes promises, so grove offers a prepare only on the person's key press.

use std::collections::BTreeMap;

use serde_json::json;

use super::{Alt, Draft, repo_identity, time};
use crate::commands::Setup;
use crate::context::Context;
use crate::error::Result;
use crate::estate::{Estate, Provider};
use crate::git;
use crate::pins;
use crate::sources::Sources;
use crate::sources::landing::Plan;
use crate::step::{Class, Step};

type Version = (u64, u64, u64);

pub fn items(ctx: &Context, setup: &Setup, sources: &Sources, plans: &[Plan]) -> Result<Vec<Draft>> {
    let estate = Estate::load(&setup.config, &setup.repos)?;
    let found = crate::parallel::map(&estate.providers, |p| unreleased(ctx, setup, sources, plans, p));
    found.into_iter().filter_map(Result::transpose).collect()
}

/// `origin/main`, else `origin/HEAD`: the branch a release is cut from, as of the last fetch.
fn main_ref(dir: &std::path::Path) -> Result<Option<(String, String)>> {
    for name in ["origin/main", "origin/HEAD"] {
        if let Some(sha) = git::rev_parse(dir, &format!("refs/remotes/{name}"))? {
            return Ok(Some((name.to_string(), sha)));
        }
    }
    Ok(None)
}

fn unreleased(
    ctx: &Context,
    setup: &Setup,
    sources: &Sources,
    plans: &[Plan],
    provider: &Provider,
) -> Result<Option<Draft>> {
    let repo = &setup.repos[provider.repo];
    let path = &provider.path;
    let latest = &provider.latest;
    let Some((branch, main)) = main_ref(path)? else {
        return Ok(None);
    };
    let Some(count) = git::count(path, &format!("{}..{main}", latest.commit))?.filter(|n| *n > 0) else {
        return Ok(None);
    };
    let identity = repo_identity(ctx, repo);
    // A plan for it exists: the plan's items carry it from here.
    if plans
        .iter()
        .any(|p| !p.complete() && !p.expired(ctx.now) && p.entries.iter().any(|e| e.repo == identity))
    {
        return Ok(None);
    }

    let Conventions {
        changelog,
        unsigned,
        version,
        version_from,
        release_json,
    } = conventions(path, &latest.tag, &main)?;
    let prepared = prepared(path, &latest.tag)?;

    let commit = git::commit(path, &main)?;
    let now = ctx.now;
    let mut facts = BTreeMap::new();
    facts.insert(
        "latest".into(),
        Draft::fact(
            json!({ "tag": latest.tag, "commit": latest.commit }),
            "git tags",
            now,
        ),
    );
    let verified = sources.release(ctx, path, &latest.tag, &latest.commit);
    facts.insert(
        "verified".into(),
        crate::fact::Fact {
            value: verified.value.map(|r| json!(r.display())),
            source: verified.source,
            observed_at: verified.observed_at,
        },
    );
    facts.insert(
        "unreleased".into(),
        Draft::fact(
            json!({ "commits": count, "branch": branch, "head": main }),
            "git",
            now,
        ),
    );
    facts.insert(
        "conventions".into(),
        Draft::fact(
            json!({
                "changelog": changelog,
                "unsigned_tags": unsigned,
                "version_file": release_json,
            }),
            "release conventions",
            now,
        ),
    );
    facts.insert("prepared".into(), Draft::fact(&prepared, "git", now));
    facts.insert(
        "version".into(),
        Draft::fact(json!({ "version": version, "from": version_from }), "grove", now),
    );

    let next = prepare(setup, &repo.name, &identity, path, &version, &prepared);
    Ok(Some(Draft {
        host: None,
        kind: "release.unreleased",
        group: "release",
        id: identity.clone(),
        title: format!(
            "{}: {} since {}",
            repo.name,
            crate::output::plural(usize::try_from(count).unwrap_or(usize::MAX), "unreleased commit"),
            latest.tag
        ),
        repo: Some(identity),
        at: commit.map(|c| time(c.time)),
        rev: json!({ "head": main, "latest": latest.tag }),
        facts,
        next: vec![next],
        verb: None,
        also: vec![see_commits(path, &latest.tag, &branch)],
        blocked: setup
            .groups
            .is_production(provider.repo)
            .then(|| format!("{} is production on {}: observed only", repo.name, ctx.host)),
        signs: None,
        signer: None,
        ends_when: "a landing plan for it exists, or its release tag lands",
    }))
}

/// The commits since the latest release, as an alternative: `git log --oneline vX.Y.Z..origin/main` (read).
fn see_commits(path: &std::path::Path, tag: &str, branch: &str) -> Alt {
    Alt::new(
        "log",
        "See commits",
        vec![Step::run(
            [
                "git".to_string(),
                "-C".into(),
                path.display().to_string(),
                "log".into(),
                "--oneline".into(),
                format!("{tag}..{branch}"),
            ],
            path,
            Class::Read,
        )],
    )
}

/// Remote `agent/release-X.Y.Z` branches still to land: a branch whose version is at or below the latest release
/// was released (or passed over) and is a left-over, not a release in preparation. A branch whose name is not a
/// version (`agent/release-verify`, work on the release tooling) is not a prepared release either.
fn prepared(path: &std::path::Path, latest: &str) -> Result<Vec<String>> {
    let latest = pins::version(latest).unwrap_or_default();
    Ok(git::refs(path, "refs/remotes/origin/agent/release-*")?
        .into_iter()
        .filter(|branch| {
            branch
                .rsplit_once("release-")
                .and_then(|(_, v)| pins::version(&format!("v{}", v.trim_start_matches('v'))))
                .is_some_and(|v| v > latest)
        })
        .collect())
}

/// The step that prepares the release: `release.prepare` filled in (push); manual without it, or when a release
/// branch is already prepared.
fn prepare(
    setup: &Setup,
    name: &str,
    identity: &str,
    path: &std::path::Path,
    version: &str,
    prepared: &[String],
) -> Step {
    if let Some(branch) = prepared.first() {
        return Step::manual(format!("{branch} is prepared: ask the lead for its landing plan"));
    }
    let Some(argv) = &setup.config.prepare else {
        return Step::manual(format!(
            "prepare {name} {version} by hand, or set [release] prepare in grove.toml"
        ));
    };
    let path_text = path.display().to_string();
    let fill = |word: &String| {
        word.replace("{repo}", identity)
            .replace("{path}", &path_text)
            .replace("{version}", version)
    };
    Step::run(argv.iter().map(fill), path, Class::Push)
}

/// What the release conventions say of a provider: `CHANGELOG.md` at its latest tag, the version tags above it
/// that are not signed, the version to prepare, and the version file `release.json` names at `main`.
struct Conventions {
    changelog: String,
    unsigned: Vec<String>,
    version: String,
    version_from: &'static str,
    release_json: Option<String>,
}

fn conventions(path: &std::path::Path, tag: &str, main: &str) -> Result<Conventions> {
    let tags = git::tags(path)?;
    let latest_version = pins::version(tag).unwrap_or_default();
    let mut unsigned: Vec<(Version, String)> = tags
        .iter()
        .filter(|t| !t.signed)
        .filter_map(|t| Some((pins::version(&t.name)?, t.name.clone())))
        .filter(|(v, _)| *v > latest_version)
        .collect();
    unsigned.sort();
    let taken: std::collections::BTreeSet<Version> =
        tags.iter().filter_map(|t| pins::version(&t.name)).collect();

    let changelog_at_tag = git::show(path, tag, "CHANGELOG.md")?;
    let changelog = match &changelog_at_tag {
        None => format!("no CHANGELOG.md at {tag}"),
        Some(text) if changelog_versions(text).contains(&latest_version) => {
            format!("CHANGELOG.md has a section for {tag} at the tag")
        }
        Some(_) => format!("CHANGELOG.md at {tag} has no section for it"),
    };
    let changelog_main = git::show(path, main, "CHANGELOG.md")?;
    // From the latest signed release, never the highest version tag: a repository's history can hold tags that are
    // no release of it (graft's v2.x under tuteur's v0.4). A version already tagged is passed over: tags never move.
    let (version, version_from) = changelog_main
        .as_deref()
        .and_then(|text| {
            // The newest section is the first in the file; older ones below it (graft's, in tuteur's file) never
            // name the next version.
            changelog_versions(text)
                .into_iter()
                .next()
                .filter(|v| *v > latest_version && !taken.contains(v))
        })
        .map_or_else(
            || {
                let (x, y, mut z) = latest_version;
                z += 1;
                while taken.contains(&(x, y, z)) {
                    z += 1;
                }
                ((x, y, z), "the patch after the latest release")
            },
            |v| (v, "a CHANGELOG.md section at origin/main"),
        );
    let version = format!("{}.{}.{}", version.0, version.1, version.2);
    let release_json = git::show(path, main, "release.json")?.map(|text| {
        serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v["version"]["file"].as_str().map(str::to_string))
            .map_or_else(
                || "release.json does not name a version file".to_string(),
                |file| format!("release.json names {file}"),
            )
    });
    Ok(Conventions {
        changelog,
        unsigned: unsigned.into_iter().map(|(_, t)| t).collect(),
        version,
        version_from,
        release_json,
    })
}

/// The versions of a changelog's `## vX.Y.Z` sections (also `## [X.Y.Z]` and `## X.Y.Z`), as tuteur's publish
/// check finds them.
fn changelog_versions(text: &str) -> Vec<Version> {
    text.lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("## ")?;
            let rest = rest.strip_prefix('[').unwrap_or(rest);
            let rest = rest.strip_prefix('v').unwrap_or(rest);
            let end = rest.find([' ', ']']).unwrap_or(rest.len());
            pins::version(&format!("v{}", &rest[..end]))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changelog_sections() {
        let text = "# Changelog\n\n## Unreleased\n\n## v1.2.0 - 2026-11-30\n\n### Upgrading\n\n## [1.1.0] - x\n\
                    ## 1.0.0\n## v1.0.0-rc1\n### v9.9.9\n";
        assert_eq!(changelog_versions(text), [(1, 2, 0), (1, 1, 0), (1, 0, 0)]);
    }
}
