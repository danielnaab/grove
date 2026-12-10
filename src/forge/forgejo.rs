//! Forgejo (measured against 11.0.1; forge note §3). API base `URL/api/v1`, `Authorization: token …`.
//!
//! - `me`: `GET /user` (needs `read:user`), cached a day.
//! - Which repositories have open PRs: `GET /repos/issues/search?type=pulls&state=open&owner=OWNER&limit=50`, one
//!   search per owner; only those repositories get a pulls call.
//! - Review requests: `GET /repos/issues/search?type=pulls&state=open&review_requested=true&limit=50`.
//! - Open PRs: `GET /repos/{o}/{r}/pulls?state=open&limit=50`.
//! - CI: `GET /repos/{o}/{r}/commits/{ref}/status`, the combined status (Forgejo Actions writes commit statuses).
//! - For a merge candidate (reserved-steps note §1.1, §1.2): `GET /repos/{o}/{r}` (`allow_merge_commits`, cached a
//!   day, with the default branch), `GET /repos/{o}/{r}/branch_protections` (cached a day) and, when the base's rule
//!   requires approvals, `GET /repos/{o}/{r}/pulls/{n}/reviews`. A pull request's `mergeable` comes with the list.
//! - One pull request: `GET /repos/{o}/{r}/pulls/{n}`; a commit's parents: `GET /repos/{o}/{r}/git/commits/{sha}`.
//! - Paging: `X-Total-Count`, with `&page=N`. Forgejo sends no `ETag`, so every refresh re-reads.
//! - States: `success`, `warning` → success; `pending` → pending; `failure`, `error` → failure.

use std::collections::BTreeSet;
use std::time::Duration;

use serde::Deserialize;

use super::api::{
    self, Call, Ci, Context, Forge, Page, Protection, Pull, PullNow, PullRef, Read, RepoInfo, Review, State,
    encode, slug_path,
};
use super::http::Response;
use crate::config::ForgeKind;

const DAY: Duration = Duration::from_secs(86_400);
const LIMIT: usize = 50;

pub struct Forgejo;

#[derive(Deserialize)]
struct User {
    login: String,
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
    repository: Option<IssueRepo>,
}

#[derive(Deserialize)]
struct IssueRepo {
    full_name: String,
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
    mergeable: Option<bool>,
    #[serde(default)]
    state: String,
    #[serde(default)]
    merged: bool,
    #[serde(default)]
    merge_commit_sha: Option<String>,
}

#[derive(Deserialize)]
struct ProtectionJson {
    #[serde(default)]
    rule_name: String,
    /// Older Forgejo names the rule's branch here.
    #[serde(default)]
    branch_name: String,
    #[serde(default)]
    required_approvals: u64,
    #[serde(default)]
    enable_merge_whitelist: bool,
    #[serde(default)]
    merge_whitelist_usernames: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct ReviewJson {
    #[serde(default)]
    state: String,
    #[serde(default)]
    official: bool,
    #[serde(default)]
    stale: bool,
    #[serde(default)]
    dismissed: bool,
    #[serde(default)]
    commit_id: String,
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
struct Combined {
    sha: Option<String>,
    #[serde(default)]
    statuses: Option<Vec<Status>>,
}

#[derive(Deserialize)]
struct Status {
    #[serde(default)]
    context: String,
    #[serde(rename = "status")]
    value: Option<String>,
    state: Option<String>,
    target_url: Option<String>,
}

#[derive(Deserialize)]
struct Repository {
    default_branch: String,
    allow_merge_commits: Option<bool>,
}

fn login(user: Option<User>) -> String {
    user.map(|u| u.login).unwrap_or_default()
}

/// The next page's key from `X-Total-Count`.
fn next(key: &str, before: usize, len: usize, response: &Response) -> Option<String> {
    let total: usize = response.header("x-total-count")?.trim().parse().ok()?;
    if len == 0 || before + len >= total {
        return None;
    }
    let (base, page) = match key.split_once("&page=") {
        Some((base, page)) => (base, page.parse::<usize>().ok()?),
        None => (key, 1),
    };
    Some(format!("{base}&page={}", page + 1))
}

fn issues(key: &str, before: usize, response: &Response) -> Result<Page<Vec<PullRef>>, String> {
    let found: Vec<Issue> = api::json(response)?;
    let len = found.len();
    let facts = found
        .into_iter()
        .filter_map(|i| {
            Some(PullRef {
                slug: i.repository?.full_name,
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
        next: next(key, before, len, response),
    })
}

fn state(text: &str) -> State {
    match text {
        "success" | "warning" => State::Success,
        "failure" | "error" => State::Failure,
        _ => State::Pending,
    }
}

impl Forge for Forgejo {
    fn kind(&self) -> ForgeKind {
        ForgeKind::Forgejo
    }

    fn me(&self, cx: &Call) -> Read<String> {
        cx.one("/user", Some(DAY), |r| api::json::<User>(r).map(|u| u.login))
    }

    fn repos_with_pulls(&self, cx: &Call, owner: &str) -> Option<Read<BTreeSet<String>>> {
        let key = format!(
            "/repos/issues/search?type=pulls&state=open&owner={}&limit={LIMIT}",
            encode(owner)
        );
        Some(cx.list(&key, issues).map(|seen| api::Seen {
            value: seen.value.into_iter().map(|p| p.slug).collect(),
            observed_at: seen.observed_at,
        }))
    }

    fn open_pulls(&self, cx: &Call, slug: &str) -> Read<Vec<Pull>> {
        let key = format!("/repos/{}/pulls?state=open&limit={LIMIT}", slug_path(slug));
        cx.list(&key, |key, before, response| {
            let found: Vec<PullJson> = api::json(response)?;
            let len = found.len();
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
                    mergeable: p.mergeable,
                })
                .collect();
            Ok(Page {
                facts,
                next: next(key, before, len, response),
            })
        })
    }

    fn review_requests(&self, cx: &Call, _owners: &[String]) -> Read<Vec<PullRef>> {
        let key = format!("/repos/issues/search?type=pulls&state=open&review_requested=true&limit={LIMIT}");
        cx.list(&key, issues)
    }

    fn ci(&self, cx: &Call, slug: &str, at: &str) -> Read<Ci> {
        let key = format!("/repos/{}/commits/{}/status", slug_path(slug), encode(at));
        cx.one(&key, None, |response| {
            let combined: Combined = api::json(response)?;
            Ok(Ci {
                sha: combined.sha.filter(|s| !s.is_empty()),
                contexts: combined
                    .statuses
                    .unwrap_or_default()
                    .into_iter()
                    .map(|s| Context {
                        state: state(s.value.as_deref().or(s.state.as_deref()).unwrap_or("pending")),
                        name: s.context,
                        url: s.target_url.filter(|u| !u.is_empty()),
                    })
                    .collect(),
            })
        })
    }

    fn repo(&self, cx: &Call, slug: &str) -> Read<RepoInfo> {
        cx.one(&format!("/repos/{}", slug_path(slug)), Some(DAY), |r| {
            api::json::<Repository>(r).map(|r| RepoInfo {
                default_branch: r.default_branch,
                allow_merge_commits: r.allow_merge_commits,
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
                mergeable_state: None,
            })
        })
    }

    fn protections(&self, cx: &Call, slug: &str) -> Option<Read<Vec<Protection>>> {
        let key = format!("/repos/{}/branch_protections", slug_path(slug));
        Some(cx.one(&key, Some(DAY), |r| {
            api::json::<Vec<ProtectionJson>>(r).map(|rules| {
                rules
                    .into_iter()
                    .map(|p| Protection {
                        rule: if p.rule_name.is_empty() {
                            p.branch_name
                        } else {
                            p.rule_name
                        },
                        required_approvals: p.required_approvals,
                        merge_whitelist: p
                            .enable_merge_whitelist
                            .then(|| p.merge_whitelist_usernames.unwrap_or_default()),
                    })
                    .collect()
            })
        }))
    }

    fn reviews(&self, cx: &Call, slug: &str, number: u64) -> Option<Read<Vec<Review>>> {
        let key = format!("/repos/{}/pulls/{number}/reviews?limit={LIMIT}", slug_path(slug));
        Some(cx.list(&key, |key, before, response| {
            let found: Vec<ReviewJson> = api::json(response)?;
            let len = found.len();
            let facts = found
                .into_iter()
                .map(|r| Review {
                    state: r.state,
                    official: r.official,
                    stale: r.stale,
                    dismissed: r.dismissed,
                    commit_id: r.commit_id,
                })
                .collect();
            Ok(Page {
                facts,
                next: next(key, before, len, response),
            })
        }))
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
    fn pages_by_total_count() {
        let resp = |total: &str| Response {
            status: 200,
            headers: vec![("x-total-count".into(), total.into())],
            body: String::new(),
        };
        assert_eq!(
            next("/x?limit=2", 0, 2, &resp("3")).as_deref(),
            Some("/x?limit=2&page=2")
        );
        assert_eq!(next("/x?limit=2&page=2", 2, 1, &resp("3")), None);
        assert_eq!(next("/x?limit=2", 0, 0, &resp("3")), None);
        assert_eq!(state("warning"), State::Success);
        assert_eq!(state("error"), State::Failure);
    }
}
