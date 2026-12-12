//! Items from releases: `release.unreleased` per provider (a repository with a signed `vX.Y.Z` tag) whose
//! `origin/main` has commits after its latest release, and that no open landing plan names (a plan whose every
//! entry is settled is not open: tiers note §4). A plan that landed in
//! full and tagged a newer release at a commit holding `origin/main` ends it too: the tag landed, and the checkout has
//! not fetched it yet.
//!
//! The facts are the release conventions (a `CHANGELOG.md` section per tag, signed `vX.Y.Z` tags, pot's
//! `release.json`; grove does not call them `release/1`, which is tuteur's `release verify` contract) and the
//! latest release as `tuteur release verify` (release/1) checks it:
//!
//! - `latest`: the highest signed `vX.Y.Z` tag, from local tags; `verified`: release/1 of it.
//! - `unreleased`: non-merge commits on `origin/main` (as of the last fetch) after it.
//! - `conventions`: whether `CHANGELOG.md` at the latest tag has its `## vX.Y.Z` section, `vX.Y.Z` tags that are
//!   not signed (not releases), and the version file `release.json` names at `origin/main`.
//! - `prepared`: remote `agent/release-X.Y.Z` branches above the latest release (one at or below it is a left-over;
//!   `agent/release-verify`, whose name is no version, is other work).
//! - `version`: what `{version}` is: the newest (first) `CHANGELOG.md` section at `origin/main`, when it is above
//!   the latest release and not already tagged, else the next patch after the latest release that is not already tagged (tags never
//!   move). Never the highest version tag: tuteur's history holds graft's v2.x tags under its own v0.4.
//!
//! The next step is `release.prepare` from grove.toml (Decision 3), class `push`, in the checkout. Without it, the
//! step is manual: choosing a version makes promises, so grove offers a prepare only on the person's key press.
//!
//! When a release branch is already prepared (one open release branch per repository), the release is handed off
//! (`hand_off`, after the forges are read; `docs/concepts/inbox.md` §18): **Write plan**, `asst land plan
//! OWNER/NAME#PR OWNER/NAME@vX.Y.Z --id DATE-NAME-vX.Y.Z --out PLANS/YYYY-MM` (local), with the branch's open pull
//! request from the forge facts and `release.plans`; **Commit plan** (manual) once that file is written and not yet
//! committed (plans are read at `HEAD`); **Waiting on PR** (manual, housekeeping) while the forge has no open pull
//! request from the branch. Without the forge's facts or `release.plans`, Write plan is manual text with the command.

use std::collections::BTreeMap;

use serde_json::json;

use super::forge::OpenPulls;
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

/// A release item, and the open landing plans that name its repository: while one of them stays, the plan's items
/// carry the release from here and this item is not shown (`unheld`).
pub struct Held {
    pub draft: Draft,
    pub plans: Vec<String>,
}

pub fn items(ctx: &Context, setup: &Setup, sources: &Sources, plans: &[Plan]) -> Result<Vec<Held>> {
    let estate = Estate::load(&setup.config, &setup.repos)?;
    let found = crate::parallel::map(&estate.providers, |p| unreleased(ctx, setup, sources, plans, p));
    found.into_iter().filter_map(Result::transpose).collect()
}

/// The release items no open plan holds: a plan that ended because every entry is settled (tiers note §4), by git
/// or by the forge's pull requests, no longer holds its repository's release.
pub fn unheld(held: Vec<Held>, ended: &std::collections::BTreeSet<String>) -> Vec<Draft> {
    held.into_iter()
        .filter(|h| h.plans.iter().all(|p| ended.contains(p)))
        .map(|h| h.draft)
        .collect()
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

#[allow(clippy::too_many_lines)] // the item's facts, side by side
fn unreleased(
    ctx: &Context,
    setup: &Setup,
    sources: &Sources,
    plans: &[Plan],
    provider: &Provider,
) -> Result<Option<Held>> {
    let repo = &setup.repos[provider.repo];
    let path = &provider.path;
    let latest = &provider.latest;
    let Some((branch, main)) = main_ref(path)? else {
        return Ok(None);
    };
    // Merge commits are not counted (Daniel, 2026-12-10): only merges since the tag is nothing to release.
    let Some(count) = git::count_no_merges(path, &format!("{}..{main}", latest.commit))?.filter(|n| *n > 0)
    else {
        return Ok(None);
    };
    let identity = repo_identity(ctx, repo);
    // The plans for it: while one stays, the plan's items carry it from here (`unheld`).
    let holding: Vec<String> = plans
        .iter()
        .filter(|p| !p.complete() && !p.expired(ctx.now) && p.entries.iter().any(|e| e.repo == identity))
        .map(|p| p.id.clone())
        .collect();

    // A plan that landed in full tagged a release newer than this checkout's tags: the lander's outcome says the tag
    // landed, and the checkout has not fetched since. When everything on `origin/main` here is in the tagged commit,
    // nothing grove can see is unreleased (2026-12-09: grove v0.10.1, tagged hours before a fetch brought it).
    if landed_since(path, plans, &identity, latest, &main)? {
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
    let draft = Draft {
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
    };
    Ok(Some(Held {
        draft,
        plans: holding,
    }))
}

/// Whether a landing plan that landed in full (its outcome) tagged this repository at a version above its latest
/// local release, at a commit this checkout has that holds `main`. A tagged commit git does not have says nothing.
fn landed_since(
    path: &std::path::Path,
    plans: &[Plan],
    identity: &str,
    latest: &crate::estate::Release,
    main: &str,
) -> Result<bool> {
    let latest = pins::version(&latest.tag).unwrap_or_default();
    for plan in plans.iter().filter(|p| p.complete()) {
        for (tag, sha) in plan
            .entries
            .iter()
            .filter(|e| e.repo == identity)
            .filter_map(|e| e.tags.as_ref())
        {
            if pins::version(tag).is_some_and(|v| v > latest)
                && git::has_commit(path, sha)?
                && git::is_ancestor(path, main, sha)?
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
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
        // `hand_off` replaces it, once the forge's pull requests are known.
        return Step::manual(format!("{branch} is prepared: write its landing plan"));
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

/// Hand a prepared release on (module docs): set each prepared release's next step, verb, `hand_off` fact and rev
/// from its branch's pull request (`open`, the forge facts; a repository missing from it is unknown) and
/// `release.plans`.
#[allow(clippy::too_many_lines)] // the hand-off's four cases, side by side
pub fn hand_off(ctx: &Context, setup: &Setup, drafts: &mut [Draft], open: &OpenPulls) {
    for draft in drafts.iter_mut() {
        let branch = draft
            .facts
            .get("prepared")
            .and_then(|f| f.value.as_ref().ok())
            .and_then(serde_json::Value::as_array)
            .and_then(|a| a.first())
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        let (Some(branch), Some(identity)) = (branch, draft.repo.clone()) else {
            continue;
        };
        let Some(repo) = setup.repos.iter().find(|r| repo_identity(ctx, r) == identity) else {
            continue;
        };
        let head = branch.strip_prefix("origin/").unwrap_or(&branch).to_string();
        let version = head
            .rsplit_once("release-")
            .map(|(_, v)| v.trim_start_matches('v').to_string())
            .unwrap_or_default();
        let slug = identity
            .split_once('/')
            .map_or(identity.as_str(), |(_, s)| s)
            .to_string();
        let name = slug.rsplit('/').next().unwrap_or(&slug).to_string();
        let today = time(ctx.now);
        let (day, month) = (&today[..10], &today[..7]);
        let plan = format!("{day}-{name}-v{version}");
        let plans = setup.config.plans.as_deref().map(|p| ctx.expand(p));
        let out = plans.as_ref().map(|p| p.join(month));
        let shown_out = out.as_ref().map_or_else(
            || format!("PLANS/{month} (set [release] plans in grove.toml)"),
            |o| ctx.tilde(o),
        );
        // None: the forge's pull requests for it are unknown; Some(None): known, none from the branch.
        let pull: Option<Option<u64>> = open
            .get(&identity)
            .map(|pulls| pulls.pulls.iter().find(|(h, _)| *h == head).map(|(_, n)| *n));
        let written = plans.as_deref().and_then(|p| written_plan(p, &name, &version));
        let command =
            |pr: &str| format!("asst land plan {slug}#{pr} {slug}@v{version} --id {plan} --out {shown_out}");

        let (state, verb, step) = match (&written, pull, &out) {
            (Some(file), _, _) => (
                "commit",
                "Commit plan",
                Step::manual(format!(
                    "commit {} in its checkout; then Sign plan offers it",
                    ctx.tilde(file)
                )),
            ),
            (None, Some(Some(n)), Some(out)) => (
                "write",
                "Write plan",
                Step::run(
                    [
                        "asst".to_string(),
                        "land".into(),
                        "plan".into(),
                        format!("{slug}#{n}"),
                        format!("{slug}@v{version}"),
                        "--id".into(),
                        plan.clone(),
                        "--out".into(),
                        out.display().to_string(),
                    ],
                    &repo.path,
                    Class::Local,
                ),
            ),
            (None, Some(Some(n)), None) => (
                "write",
                "Write plan",
                Step::manual(format!(
                    "set [release] plans in grove.toml, then write its landing plan: {}",
                    command(&n.to_string())
                )),
            ),
            (None, Some(None), _) => (
                "waiting",
                "Waiting on PR",
                Step::manual(format!(
                    "waiting on a pull request from {head} (whoever prepared it opens it)"
                )),
            ),
            (None, None, _) => (
                "write",
                "Write plan",
                Step::manual(format!(
                    "write its landing plan with {head}'s pull request number as PR: {}",
                    command("PR")
                )),
            ),
        };
        let pull_number = pull.flatten();
        let source = if pull.is_some() { "forge" } else { "git" };
        draft.facts.insert(
            "hand_off".into(),
            Draft::fact(
                json!({
                    "state": state,
                    "branch": head,
                    "pull": pull_number,
                    "plan": plan,
                    "file": written,
                }),
                source,
                ctx.now,
            ),
        );
        draft.rev["hand_off"] = json!({ "state": state, "pull": pull_number });
        draft.verb = Some(verb);
        draft.next = vec![step];
    }
}

/// A plan for NAME vVERSION already written under the plans directory (`MONTH/DATE-NAME-vVERSION.md`), whatever its
/// day: Write plan wrote it, and it waits to be committed (plans are read at `HEAD`, where it would end the item).
fn written_plan(plans: &std::path::Path, name: &str, version: &str) -> Option<std::path::PathBuf> {
    let pattern = format!(
        "{}/*/*-{}-v{}.md",
        glob::Pattern::escape(&plans.display().to_string()),
        glob::Pattern::escape(name),
        glob::Pattern::escape(version)
    );
    glob::glob(&pattern).ok()?.filter_map(Result::ok).max()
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
