//! GitHub (REST, API version 2022-11-28; forge note §4). API base `https://api.github.com` for `github.com`, else
//! `URL/api/v3` (GitHub Enterprise Server, and the tests' fake forge). `Authorization: Bearer …`.
//!
//! - `me`: `GET /user`, cached a day.
//! - Open PRs: `GET /repos/{o}/{r}/pulls?state=open&per_page=100`, per repository (a 304 when nothing changed).
//! - Review requests: `GET /search/issues?q=is:pr+is:open+review-requested:@me+user:OWNER&per_page=100`, one per
//!   owner (the search bucket: 30 a minute).
//! - CI: `GET /repos/{o}/{r}/commits/{ref}/check-runs?per_page=100` (Actions) and `…/status` (other services),
//!   folded: any failure (`failure`, `timed_out`, `cancelled`, `action_required`, `startup_failure`, `stale`;
//!   status `failure`, `error`), else anything queued, in progress or pending, else any success (`success`,
//!   `neutral`, `skipped`), else none.
//! - For a merge candidate (reserved-steps note §1.2): `GET /repos/{o}/{r}` (`allow_merge_commit`, cached a day,
//!   with the default branch) and `GET /repos/{o}/{r}/pulls/{n}` for `mergeable` and `mergeable_state`, which the
//!   list does not carry (revalidated with its `ETag`). No branch protection is read: rules 2 and 3 do not apply.
//! - A commit's parents: `GET /repos/{o}/{r}/git/commits/{sha}`.
//! - Paging: the `Link` header's `rel="next"`, followed only on the same API base. Every entry keeps its `ETag`.

use std::collections::BTreeSet;
use std::time::Duration;

use serde::Deserialize;

use super::api::{
    self, Call, Ci, Context, Forge, Page, Protection, Pull, PullNow, PullRef, Read, RepoInfo, Review, Seen,
    State, encode, slug_path,
};
use super::http::Response;
use crate::config::ForgeKind;

const DAY: Duration = Duration::from_secs(86_400);

pub struct GitHub {
    /// The API base, to turn a `Link` URL back into a key.
    pub api: String,
}

#[derive(Deserialize)]
struct User {
    login: String,
}

#[derive(Deserialize)]
struct PullJson {
    number: u64,
    #[serde(default)]
    title: String,
    user: Option<User>,
    head: Branch,
    base: Branch,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    requested_reviewers: Option<Vec<User>>,
    #[serde(default)]
    html_url: String,
    updated_at: Option<String>,
    #[serde(default)]
    state: String,
    #[serde(default)]
    merged: bool,
    #[serde(default)]
    merge_commit_sha: Option<String>,
    #[serde(default)]
    mergeable: Option<bool>,
    #[serde(default)]
    mergeable_state: Option<String>,
}

#[derive(Deserialize)]
struct CommitJson {
    #[serde(default)]
    parents: Vec<Parent>,
}

#[derive(Deserialize)]
struct Parent {
    sha: String,
}

#[derive(Deserialize)]
struct Branch {
    #[serde(rename = "ref")]
    name: String,
    #[serde(default)]
    sha: String,
}

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    items: Vec<Issue>,
}

#[derive(Deserialize)]
struct Issue {
    number: u64,
    #[serde(default)]
    title: String,
    user: Option<User>,
    #[serde(default)]
    html_url: String,
    updated_at: Option<String>,
    #[serde(default)]
    repository_url: String,
}

#[derive(Deserialize)]
struct CheckRuns {
    #[serde(default)]
    check_runs: Vec<CheckRun>,
}

#[derive(Deserialize)]
struct CheckRun {
    #[serde(default)]
    name: String,
    #[serde(default)]
    status: String,
    conclusion: Option<String>,
    html_url: Option<String>,
    head_sha: Option<String>,
}

#[derive(Deserialize)]
struct Combined {
    sha: Option<String>,
    #[serde(default)]
    statuses: Vec<Status>,
}

#[derive(Deserialize)]
struct Status {
    #[serde(default)]
    context: String,
    #[serde(default)]
    state: String,
    target_url: Option<String>,
}

#[derive(Deserialize)]
struct Repository {
    default_branch: String,
    allow_merge_commit: Option<bool>,
}

fn login(user: Option<User>) -> String {
    user.map(|u| u.login).unwrap_or_default()
}

impl GitHub {
    /// The `Link` header's `rel="next"`, as a key under this API base; `None` for any other host.
    fn next(&self, response: &Response) -> Option<String> {
        let link = response.header("link")?;
        link.split(',').find_map(|part| {
            let (url, params) = part.split_once(';')?;
            if !params.split(';').any(|p| p.trim() == "rel=\"next\"") {
                return None;
            }
            let url = url.trim().strip_prefix('<')?.strip_suffix('>')?;
            let key = url.strip_prefix(&self.api)?;
            key.starts_with('/').then(|| key.to_string())
        })
    }
}

fn check_state(status: &str, conclusion: Option<&str>) -> State {
    if status != "completed" {
        return State::Pending;
    }
    match conclusion.unwrap_or_default() {
        "success" | "neutral" | "skipped" => State::Success,
        "failure" | "timed_out" | "cancelled" | "action_required" | "startup_failure" | "stale" => {
            State::Failure
        }
        _ => State::Pending,
    }
}

fn status_state(state: &str) -> State {
    match state {
        "success" => State::Success,
        "failure" | "error" => State::Failure,
        _ => State::Pending,
    }
}

impl Forge for GitHub {
    fn kind(&self) -> ForgeKind {
        ForgeKind::GitHub
    }

    fn me(&self, cx: &Call) -> Read<String> {
        cx.one("/user", Some(DAY), |r| api::json::<User>(r).map(|u| u.login))
    }

    fn repos_with_pulls(&self, _cx: &Call, _owner: &str) -> Option<Read<BTreeSet<String>>> {
        None
    }

    fn open_pulls(&self, cx: &Call, slug: &str) -> Read<Vec<Pull>> {
        let key = format!("/repos/{}/pulls?state=open&per_page=100", slug_path(slug));
        cx.list(&key, |_, _, response| {
            let found: Vec<PullJson> = api::json(response)?;
            let facts = found
                .into_iter()
                .map(|p| Pull {
                    number: p.number,
                    title: p.title,
                    author: login(p.user),
                    head: p.head.name,
                    head_sha: p.head.sha,
                    base: p.base.name,
                    draft: p.draft,
                    requested_reviewers: p
                        .requested_reviewers
                        .unwrap_or_default()
                        .into_iter()
                        .map(|u| u.login)
                        .collect(),
                    updated_at: p.updated_at,
                    url: p.html_url,
                    mergeable: None,
                })
                .collect();
            Ok(Page {
                facts,
                next: self.next(response),
            })
        })
    }

    fn review_requests(&self, cx: &Call, owners: &[String]) -> Read<Vec<PullRef>> {
        let mut all = Vec::new();
        let mut observed_at = cx.now;
        let mut fetched_at = cx.now;
        for owner in owners {
            let key = format!(
                "/search/issues?q=is:pr+is:open+review-requested:@me+user:{}&per_page=100",
                encode(owner)
            );
            let seen = cx.list(&key, |_, _, response| {
                let search: Search = api::json(response)?;
                let facts = search
                    .items
                    .into_iter()
                    .filter_map(|i| {
                        let mut parts = i.repository_url.rsplit('/');
                        let name = parts.next().filter(|n| !n.is_empty())?;
                        let owner = parts.next().filter(|o| !o.is_empty())?;
                        Some(PullRef {
                            slug: format!("{owner}/{name}"),
                            number: i.number,
                            title: i.title,
                            author: login(i.user),
                            updated_at: i.updated_at,
                            url: i.html_url,
                        })
                    })
                    .collect();
                Ok(Page {
                    facts,
                    next: self.next(response),
                })
            })?;
            all.extend(seen.value);
            observed_at = observed_at.min(seen.observed_at);
            fetched_at = fetched_at.min(seen.fetched_at);
        }
        Ok(Seen {
            value: all,
            observed_at,
            fetched_at,
        })
    }

    fn ci(&self, cx: &Call, slug: &str, at: &str) -> Read<Ci> {
        let base = format!("/repos/{}/commits/{}", slug_path(slug), encode(at));
        let checks = cx.list(&format!("{base}/check-runs?per_page=100"), |_, _, response| {
            let runs: CheckRuns = api::json(response)?;
            let facts: Vec<(Option<String>, Context)> = runs
                .check_runs
                .into_iter()
                .map(|r| {
                    let context = Context {
                        state: check_state(&r.status, r.conclusion.as_deref()),
                        name: r.name,
                        url: r.html_url,
                    };
                    (r.head_sha, context)
                })
                .collect();
            Ok(Page {
                facts,
                next: self.next(response),
            })
        })?;
        let statuses = cx.one(&format!("{base}/status"), None, |response| {
            let combined: Combined = api::json(response)?;
            Ok(Ci {
                sha: combined.sha.filter(|s| !s.is_empty()),
                contexts: combined
                    .statuses
                    .into_iter()
                    .map(|s| Context {
                        state: status_state(&s.state),
                        name: s.context,
                        url: s.target_url.filter(|u| !u.is_empty()),
                    })
                    .collect(),
            })
        })?;
        let sha = statuses
            .value
            .sha
            .clone()
            .or_else(|| checks.value.iter().find_map(|(sha, _)| sha.clone()));
        let mut contexts: Vec<Context> = checks.value.into_iter().map(|(_, c)| c).collect();
        contexts.extend(statuses.value.contexts);
        Ok(Seen {
            value: Ci { sha, contexts },
            observed_at: checks.observed_at.min(statuses.observed_at),
            fetched_at: checks.fetched_at.min(statuses.fetched_at),
        })
    }

    fn repo(&self, cx: &Call, slug: &str) -> Read<RepoInfo> {
        cx.one(&format!("/repos/{}", slug_path(slug)), Some(DAY), |r| {
            api::json::<Repository>(r).map(|r| RepoInfo {
                default_branch: r.default_branch,
                allow_merge_commits: r.allow_merge_commit,
            })
        })
    }

    fn pull(&self, cx: &Call, slug: &str, number: u64) -> Read<PullNow> {
        cx.one(&format!("/repos/{}/pulls/{number}", slug_path(slug)), None, |r| {
            api::json::<PullJson>(r).map(|p| PullNow {
                number: p.number,
                state: p.state,
                merged: p.merged,
                merge_commit_sha: p.merge_commit_sha.filter(|s| !s.is_empty()),
                head: p.head.name,
                head_sha: p.head.sha,
                base: p.base.name,
                draft: p.draft,
                mergeable: p.mergeable,
                mergeable_state: p.mergeable_state,
            })
        })
    }

    fn protections(&self, _cx: &Call, _slug: &str) -> Option<Read<Vec<Protection>>> {
        None
    }

    fn reviews(&self, _cx: &Call, _slug: &str, _number: u64) -> Option<Read<Vec<Review>>> {
        None
    }

    fn parents(&self, cx: &Call, slug: &str, sha: &str) -> Read<Vec<String>> {
        let key = format!("/repos/{}/git/commits/{}", slug_path(slug), encode(sha));
        cx.one(&key, None, |r| {
            api::json::<CommitJson>(r).map(|c| c.parents.into_iter().map(|p| p.sha).collect())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_states() {
        let gh = GitHub {
            api: "https://api.github.com".into(),
        };
        let resp = |link: &str| Response {
            status: 200,
            headers: vec![("link".into(), link.into())],
            body: String::new(),
        };
        let link = "<https://api.github.com/repositories/1/pulls?page=2>; rel=\"next\", \
                    <https://api.github.com/repositories/1/pulls?page=3>; rel=\"last\"";
        assert_eq!(
            gh.next(&resp(link)).as_deref(),
            Some("/repositories/1/pulls?page=2")
        );
        assert_eq!(
            gh.next(&resp("<https://elsewhere.example/x?page=2>; rel=\"next\"")),
            None
        );
        assert_eq!(check_state("in_progress", None), State::Pending);
        assert_eq!(check_state("completed", Some("skipped")), State::Success);
        assert_eq!(check_state("completed", Some("timed_out")), State::Failure);
        assert_eq!(status_state("error"), State::Failure);
    }
}
