//! The read-only adapter trait, the facts it returns, and `Call`: one refresh's requests against one forge,
//! through the cache (forge note §2, §7).
//!
//! - Every method is a GET. A `Call` either makes requests (a refresh) or only reads the cache (`offline`: a fresh
//!   cache, `--cached`, a rate limit); the adapters do not know which.
//! - Conditional requests: an entry with an `ETag` is revalidated with `If-None-Match`; a 304 keeps its facts and
//!   moves `checked_at`, its `observed_at`. Forgejo sends no `ETag`, so its entries are always re-read.
//! - A failed request serves the cached value with its old `observed_at`, and the failure is reported beside it.
//!   A 404 is the exception: the thing is gone (or out of reach), so its facts are unknown.
//! - A rate limit (403 or 429 with `X-RateLimit-Remaining: 0`, or a `Retry-After`) stops every further request to
//!   that forge in this refresh, and the cache records until when.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::cache::{Cache, Entry};
use super::http::{Http, Response};
use super::secret::Secret;
use crate::config::ForgeKind;
use crate::output;

/// The cap on pages of one list, so a misbehaving server cannot keep grove paging.
const MAX_PAGES: usize = 20;

/// One forge instance, read only. Every method is a GET; there is no method that writes.
pub trait Forge: Send + Sync {
    fn kind(&self) -> ForgeKind;
    /// The credential's login.
    fn me(&self, cx: &Call) -> Read<String>;
    /// Which repositories of `owner` have open pull requests, when the forge can say in one search (Forgejo).
    /// `None`: every repository's pulls are read (GitHub, where an unchanged list is a 304).
    fn repos_with_pulls(&self, cx: &Call, owner: &str) -> Option<Read<BTreeSet<String>>>;
    fn open_pulls(&self, cx: &Call, slug: &str) -> Read<Vec<Pull>>;
    /// Open pull requests that request the credential's review, in these owners' repositories.
    fn review_requests(&self, cx: &Call, owners: &[String]) -> Read<Vec<PullRef>>;
    /// CI at a branch name or a SHA.
    fn ci(&self, cx: &Call, slug: &str, at: &str) -> Read<Ci>;
    /// The repository's default branch and whether it allows merge commits (cached a day). Its default branch is
    /// read only when local git does not say.
    fn repo(&self, cx: &Call, slug: &str) -> Read<RepoInfo>;
    /// One pull request by number, open or not: its state, head, whether it merged and its merge commit.
    fn pull(&self, cx: &Call, slug: &str, number: u64) -> Read<PullNow>;
    /// The repository's branch protection rules (cached a day), when the forge has them in grove's model
    /// (Forgejo); `None` on a forge where grove reads no merge gate (GitHub, reserved-steps note §1.1).
    fn protections(&self, cx: &Call, slug: &str) -> Option<Read<Vec<Protection>>>;
    /// The pull request's reviews (Forgejo), to count the approvals at its head; `None` where grove reads none.
    fn reviews(&self, cx: &Call, slug: &str, number: u64) -> Option<Read<Vec<Review>>>;
    /// A commit's parents.
    fn parents(&self, cx: &Call, slug: &str, sha: &str) -> Read<Vec<String>>;
}

pub type Read<T> = Result<Seen<T>, ForgeError>;

/// A value and when it was current. A value confirmed by a 304 has the time of the 304.
#[derive(Debug, Clone)]
pub struct Seen<T> {
    pub value: T,
    pub observed_at: SystemTime,
    /// When the forge last sent this value (its last 200): a 304 confirms an older answer and does not move it. A
    /// closed record outranks an open list fetched before it (tiers note §5).
    pub fetched_at: SystemTime,
}

impl<T> Seen<T> {
    /// A value read at `at` (sent then, too).
    pub fn at(value: T, at: SystemTime) -> Seen<T> {
        Seen {
            value,
            observed_at: at,
            fetched_at: at,
        }
    }

    /// Another value from this one, with its times.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Seen<U> {
        Seen {
            value: f(self.value),
            observed_at: self.observed_at,
            fetched_at: self.fetched_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForgeError {
    /// 401, or a 403 that is not a rate limit: the credential cannot read this.
    Refused {
        status: u16,
    },
    /// 404: no such repository, or no access (forges answer 404 for both).
    NotFound,
    /// A redirect (301, 302, 307, 308), which grove never follows: the repository was renamed or transferred.
    Moved {
        status: u16,
    },
    RateLimited {
        until: SystemTime,
    },
    /// 5xx, or a status grove does not expect.
    Server {
        status: u16,
    },
    /// DNS, TLS, a timeout; the message never holds a header.
    Transport(String),
    /// A body that did not parse.
    Contract(String),
    /// Not in the cache, and not read now.
    NotCached(String),
}

impl std::fmt::Display for ForgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ForgeError::Refused { status } => write!(f, "credential refused ({status})"),
            ForgeError::NotFound => f.write_str("not found (404)"),
            ForgeError::Moved { status } => write!(
                f,
                "moved ({status}): renamed or transferred on the forge; point this checkout's remote at the new name"
            ),
            ForgeError::RateLimited { until } => {
                write!(f, "rate limited until {}", output::timestamp(*until))
            }
            ForgeError::Server { status } => write!(f, "forge error ({status})"),
            ForgeError::Transport(why) => write!(f, "unreachable: {why}"),
            ForgeError::Contract(why) => write!(f, "unexpected response: {why}"),
            ForgeError::NotCached(why) => f.write_str(why),
        }
    }
}

impl ForgeError {
    /// About the forge as a whole (the refresh failed), not one repository.
    pub fn forge_wide(&self) -> bool {
        matches!(
            self,
            ForgeError::RateLimited { .. } | ForgeError::Transport(_) | ForgeError::Server { .. }
        ) || matches!(self, ForgeError::Refused { status: 401 })
    }
}

/// An open pull request, as the forge gives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pull {
    pub number: u64,
    pub title: String,
    pub author: String,
    pub head: String,
    pub head_sha: String,
    pub base: String,
    pub draft: bool,
    pub requested_reviewers: Vec<String>,
    pub updated_at: Option<String>,
    pub url: String,
    /// Whether the forge says it merges cleanly: Forgejo's list says; GitHub's only in the pull request itself
    /// (`PullNow`), so it is null here. An older cache entry has none (null).
    #[serde(default)]
    pub mergeable: Option<bool>,
}

/// One pull request as the forge has it now, open or not (`grove forge --pr N --expect-…`, and GitHub's
/// `mergeable` for a merge candidate).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullNow {
    pub number: u64,
    /// `open` or `closed`.
    pub state: String,
    pub merged: bool,
    pub merge_commit_sha: Option<String>,
    pub head: String,
    pub head_sha: String,
    pub base: String,
    pub draft: bool,
    /// The forge's `mergeable`: null while it has not computed it (GitHub computes it lazily).
    pub mergeable: Option<bool>,
    /// GitHub's `mergeable_state` (`clean`, `has_hooks`, `blocked`, `behind`, `dirty`, `unstable`, `unknown`).
    pub mergeable_state: Option<String>,
}

impl PullNow {
    /// Merges cleanly, as far as the forge says: `mergeable` true and, on GitHub, `mergeable_state` `clean` or
    /// `has_hooks`. Null while the forge has not said (GitHub's `null`, or its state `unknown`).
    pub fn merges_cleanly(&self) -> Option<bool> {
        match (self.mergeable, self.mergeable_state.as_deref()) {
            (None, _) | (Some(true), Some("unknown")) => None,
            (Some(true), None | Some("clean" | "has_hooks")) => Some(true),
            _ => Some(false),
        }
    }
}

/// A branch protection rule (Forgejo): the merge gate it sets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Protection {
    /// The branch (or pattern) it protects.
    pub rule: String,
    pub required_approvals: u64,
    /// Who may merge, when the merge whitelist is on; null when it is off.
    pub merge_whitelist: Option<Vec<String>>,
}

/// One review of a pull request (Forgejo).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    pub state: String,
    pub official: bool,
    pub stale: bool,
    pub dismissed: bool,
    pub commit_id: String,
}

/// Approvals that count at `head`: `APPROVED`, official, neither stale nor dismissed, and at the head commit.
pub fn approvals_at(reviews: &[Review], head: &str) -> u64 {
    let n = reviews
        .iter()
        .filter(|r| r.state == "APPROVED" && r.official && !r.stale && !r.dismissed && r.commit_id == head)
        .count();
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// What grove reads of a repository itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoInfo {
    pub default_branch: String,
    /// Forgejo's `allow_merge_commits`, GitHub's `allow_merge_commit`: null when the forge does not say.
    #[serde(default)]
    pub allow_merge_commits: Option<bool>,
}

/// A pull request found by a search: enough to name it and link to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRef {
    /// `owner/name`.
    pub slug: String,
    pub number: u64,
    pub title: String,
    pub author: String,
    pub updated_at: Option<String>,
    pub url: String,
}

/// CI at one commit: its contexts (checks and statuses), each folded to `success`, `pending` or `failure`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ci {
    pub sha: Option<String>,
    pub contexts: Vec<Context>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Context {
    pub name: String,
    pub state: State,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    None,
    Success,
    Pending,
    Failure,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::None => "none",
            State::Success => "success",
            State::Pending => "pending",
            State::Failure => "failure",
        }
    }
}

impl Ci {
    /// Any failure, else anything pending, else any success, else none (forge note §4).
    pub fn state(&self) -> State {
        self.contexts.iter().map(|c| c.state).max().unwrap_or(State::None)
    }
}

/// One page's facts and the key of the next page.
pub struct Page<T> {
    pub facts: T,
    pub next: Option<String>,
}

/// One refresh's requests to one forge (or, `offline`, its cache alone).
pub struct Call<'a> {
    pub http: &'a dyn Http,
    /// The API base: `https://git.example.org/api/v1`, `https://api.github.com`.
    pub api: String,
    pub auth: Option<(&'static str, &'a Secret)>,
    pub headers: Vec<(&'static str, &'static str)>,
    /// Send `If-None-Match` for entries with an `ETag`.
    pub conditional: bool,
    pub offline: bool,
    pub now: SystemTime,
    pub deadline: Instant,
    pub cache: Mutex<Cache>,
    pub requests: AtomicUsize,
    pub not_modified: AtomicUsize,
    /// Keys used by this refresh (the others are pruned after a successful one).
    pub touched: Mutex<BTreeSet<String>>,
    /// Failures about the whole forge, in order.
    pub failures: Mutex<Vec<ForgeError>>,
    pub blocked: Mutex<Option<SystemTime>>,
    /// The forge did not answer (a transport error): no more requests to it in this refresh.
    pub down: std::sync::atomic::AtomicBool,
}

impl<'a> Call<'a> {
    pub fn new(
        http: &'a dyn Http,
        api: String,
        cache: Cache,
        now: SystemTime,
        deadline: Instant,
    ) -> Call<'a> {
        Call {
            http,
            api,
            auth: None,
            headers: Vec::new(),
            conditional: false,
            offline: true,
            now,
            deadline,
            cache: Mutex::new(cache),
            requests: AtomicUsize::new(0),
            not_modified: AtomicUsize::new(0),
            touched: Mutex::new(BTreeSet::new()),
            failures: Mutex::new(Vec::new()),
            blocked: Mutex::new(None),
            down: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn entry(&self, key: &str) -> Option<Entry> {
        self.cache.lock().expect("cache lock").entries.get(key).cloned()
    }

    fn store(&self, key: &str, entry: Entry) {
        self.cache
            .lock()
            .expect("cache lock")
            .entries
            .insert(key.to_string(), entry);
    }

    fn touch(&self, key: &str) {
        self.touched.lock().expect("touched lock").insert(key.to_string());
    }

    fn fail(&self, error: &ForgeError) {
        if error.forge_wide() {
            let mut failures = self.failures.lock().expect("failures lock");
            if !failures.contains(error) {
                failures.push(error.clone());
            }
        }
        match error {
            ForgeError::RateLimited { until } => *self.blocked.lock().expect("blocked lock") = Some(*until),
            ForgeError::Transport(_) => self.down.store(true, Ordering::Relaxed),
            _ => {}
        }
    }

    /// One resource: its facts from the cache when fresh enough (`ttl`) or offline, else from the forge.
    pub fn one<T: Serialize + DeserializeOwned>(
        &self,
        key: &str,
        ttl: Option<Duration>,
        parse: impl Fn(&Response) -> Result<T, String>,
    ) -> Read<T> {
        self.page(key, ttl, |r| parse(r).map(|facts| Page { facts, next: None }))
            .map(|(seen, _)| seen)
    }

    /// A list, page by page: each page is its own entry (and its own `ETag`), and `parse` names the next page's key.
    /// `parse` gets the page's key, how many items the pages before it held, and the response.
    pub fn list<T: Serialize + DeserializeOwned>(
        &self,
        key: &str,
        parse: impl Fn(&str, usize, &Response) -> Result<Page<Vec<T>>, String>,
    ) -> Read<Vec<T>> {
        let mut all = Vec::new();
        let mut observed_at = self.now;
        let mut fetched_at = self.now;
        let mut key = key.to_string();
        for _ in 0..MAX_PAGES {
            let before = all.len();
            let (seen, next) = self.page(&key, None, |r| parse(&key, before, r))?;
            all.extend(seen.value);
            observed_at = observed_at.min(seen.observed_at);
            fetched_at = fetched_at.min(seen.fetched_at);
            match next {
                Some(next) if next != key => key = next,
                _ => break,
            }
        }
        Ok(Seen {
            value: all,
            observed_at,
            fetched_at,
        })
    }

    #[allow(clippy::too_many_lines)] // one request through the cache, in order
    fn page<T: Serialize + DeserializeOwned>(
        &self,
        key: &str,
        ttl: Option<Duration>,
        parse: impl Fn(&Response) -> Result<Page<T>, String>,
    ) -> Result<(Seen<T>, Option<String>), ForgeError> {
        self.touch(key);
        let cached = self.entry(key);
        let from_cache = |entry: &Entry| -> Option<(Seen<T>, Option<String>)> {
            let value = serde_json::from_value(entry.facts.clone()?).ok()?;
            let observed_at = output::parse_timestamp(&entry.checked_at)?;
            let fetched_at = entry
                .fetched_at
                .as_deref()
                .and_then(output::parse_timestamp)
                .unwrap_or(observed_at);
            Some((
                Seen {
                    value,
                    observed_at,
                    fetched_at,
                },
                entry.next.clone(),
            ))
        };
        // An entry whose facts no longer parse (an older shape) is not fresh: it is read again.
        let fresh = ttl.is_some_and(|ttl| {
            cached
                .as_ref()
                .and_then(|e| output::parse_timestamp(&e.checked_at))
                .is_some_and(|at| self.now.duration_since(at).unwrap_or_default() < ttl)
        }) && cached.as_ref().and_then(from_cache).is_some();
        let blocked = *self.blocked.lock().expect("blocked lock");
        let down = self.down.load(Ordering::Relaxed);
        if self.offline || fresh || blocked.is_some() || down {
            if let Some(found) = cached.as_ref().and_then(from_cache) {
                return Ok(found);
            }
            if let Some(until) = blocked {
                return Err(ForgeError::RateLimited { until });
            }
            if down && !self.offline {
                return Err(ForgeError::NotCached("not read: the forge did not answer".into()));
            }
            let why = cached
                .and_then(|e| e.error)
                .unwrap_or_else(|| "not read yet (grove forge --refresh)".into());
            return Err(ForgeError::NotCached(why));
        }

        let etag = cached
            .as_ref()
            .filter(|e| self.conditional && e.facts.is_some())
            .and_then(|e| e.etag.clone());
        let mut headers = self.headers.clone();
        if let Some(etag) = &etag {
            headers.push(("If-None-Match", etag));
        }
        self.requests.fetch_add(1, Ordering::Relaxed);
        let url = format!("{}{key}", self.api);
        let result = self
            .http
            .get(&url, self.auth, &headers, self.deadline)
            .map_err(|t| ForgeError::Transport(t.0))
            .and_then(|r| self.classify(r));
        let checked_at = output::timestamp(self.now);
        let response = match result {
            Ok(response) => response,
            Err(error) => {
                self.fail(&error);
                let kept = cached.as_ref().filter(|_| error != ForgeError::NotFound);
                if let Some(found) = kept.and_then(from_cache) {
                    let mut entry = cached.clone().expect("kept is cached");
                    entry.error = Some(error.to_string());
                    self.store(key, entry);
                    return Ok(found);
                }
                self.store(
                    key,
                    Entry {
                        etag: None,
                        fetched_at: None,
                        checked_at,
                        status: status_of(&error),
                        facts: None,
                        next: None,
                        error: Some(error.to_string()),
                    },
                );
                return Err(error);
            }
        };
        if response.status == 304 {
            if let Some(mut entry) = cached.filter(|e| e.facts.is_some()) {
                self.not_modified.fetch_add(1, Ordering::Relaxed);
                entry.checked_at = checked_at;
                entry.status = 304;
                entry.error = None;
                self.store(key, entry.clone());
                if let Some(found) = from_cache(&entry) {
                    return Ok(found);
                }
            }
            return Err(ForgeError::Contract(
                "304 for a request that was not conditional".into(),
            ));
        }
        let page = match parse(&response) {
            Ok(page) => page,
            Err(why) => {
                let error = ForgeError::Contract(why);
                self.store(
                    key,
                    Entry {
                        etag: None,
                        fetched_at: None,
                        checked_at,
                        status: response.status,
                        facts: None,
                        next: None,
                        error: Some(error.to_string()),
                    },
                );
                return Err(error);
            }
        };
        let facts = serde_json::to_value(&page.facts).expect("facts serialize");
        self.store(
            key,
            Entry {
                etag: response.header("etag").map(str::to_string),
                fetched_at: Some(checked_at.clone()),
                checked_at,
                status: response.status,
                facts: Some(facts),
                next: page.next.clone(),
                error: None,
            },
        );
        Ok((Seen::at(page.facts, self.now), page.next))
    }

    /// 2xx and 304 pass; everything else is a `ForgeError`.
    fn classify(&self, response: Response) -> Result<Response, ForgeError> {
        let status = response.status;
        if (200..300).contains(&status) || status == 304 {
            return Ok(response);
        }
        if let Some(until) = rate_limit(&response, self.now) {
            return Err(ForgeError::RateLimited { until });
        }
        Err(match status {
            401 | 403 => ForgeError::Refused { status },
            404 => ForgeError::NotFound,
            301 | 302 | 307 | 308 => ForgeError::Moved { status },
            _ => ForgeError::Server { status },
        })
    }
}

fn status_of(error: &ForgeError) -> u16 {
    match error {
        ForgeError::Refused { status } | ForgeError::Server { status } | ForgeError::Moved { status } => {
            *status
        }
        ForgeError::NotFound => 404,
        ForgeError::RateLimited { .. } => 429,
        _ => 0,
    }
}

/// A 403 or 429 that says the rate limit is spent, and until when.
fn rate_limit(response: &Response, now: SystemTime) -> Option<SystemTime> {
    if !matches!(response.status, 403 | 429) {
        return None;
    }
    if let Some(secs) = response
        .header("retry-after")
        .and_then(|v| v.trim().parse::<u64>().ok())
    {
        return Some(now + Duration::from_secs(secs));
    }
    let spent = response.header("x-ratelimit-remaining").map(str::trim) == Some("0");
    if spent {
        let reset = response
            .header("x-ratelimit-reset")
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(|secs| SystemTime::UNIX_EPOCH + Duration::from_secs(secs));
        return Some(
            reset
                .filter(|r| *r > now)
                .unwrap_or(now + Duration::from_secs(60)),
        );
    }
    (response.status == 429).then(|| now + Duration::from_secs(60))
}

/// A JSON body as `T`, or why not.
pub fn json<T: DeserializeOwned>(response: &Response) -> Result<T, String> {
    serde_json::from_str(&response.body).map_err(|e| format!("a body that is not the expected JSON ({e})"))
}

/// `owner/name` for a path, each part encoded.
pub fn slug_path(slug: &str) -> String {
    slug.split('/').map(encode).collect::<Vec<_>>().join("/")
}

/// Percent-encode one path segment or query value (RFC 3986 unreserved characters pass).
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(char::from(b));
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(state: State) -> Context {
        Context {
            name: "c".into(),
            state,
            url: None,
        }
    }

    #[test]
    fn folding() {
        let ci = |states: &[State]| Ci {
            sha: None,
            contexts: states.iter().map(|s| ctx(*s)).collect(),
        };
        assert_eq!(ci(&[]).state(), State::None);
        assert_eq!(ci(&[State::Success, State::Pending]).state(), State::Pending);
        assert_eq!(
            ci(&[State::Pending, State::Failure, State::Success]).state(),
            State::Failure
        );
        assert_eq!(ci(&[State::Success]).state(), State::Success);
    }

    #[test]
    fn rate_limits() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        let resp = |status, headers: &[(&str, &str)]| Response {
            status,
            headers: headers.iter().map(|(n, v)| ((*n).into(), (*v).into())).collect(),
            body: String::new(),
        };
        let spent = resp(
            403,
            &[("x-ratelimit-remaining", "0"), ("x-ratelimit-reset", "4600")],
        );
        assert_eq!(
            rate_limit(&spent, now),
            Some(SystemTime::UNIX_EPOCH + Duration::from_secs(4600))
        );
        assert_eq!(
            rate_limit(&resp(429, &[("retry-after", "30")]), now),
            Some(now + Duration::from_secs(30))
        );
        assert_eq!(rate_limit(&resp(403, &[]), now), None);
        assert_eq!(encode("a b/c"), "a%20b%2Fc");
    }
}
