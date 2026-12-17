//! A forge read: which repositories, a refresh (or the cache alone), and the facts it gives (forge note §5, §7,
//! §11, §12). `grove forge` prints them; the inbox's `forge.pr` and `forge.ci` items are made from them.
//!
//! - **Which repositories:** a repository is on a forge when its primary remote's host is the forge's (or one of
//!   its `hosts`), its owner is one of the forge's `owners`, and no `skip` address names it.
//! - **When to refresh:** serve the cache when the last refresh is younger than 5 minutes, else refresh (blocking,
//!   up to 8 requests in flight per forge); `--refresh` refreshes now, `--cached` never touches the network. A rate
//!   limit blocks every request to that forge until its reset.
//! - **Refresh order:** the credential command; then `me`, the open-PR search per owner (Forgejo), the review
//!   requests, the default branch's CI per repository and (GitHub) the pulls list per repository; then the pulls of
//!   each Forgejo repository with open PRs; then the CI of each open PR's head SHA. 30 seconds per refresh.
//! - **Inside a pot run** (`POT_POLICY` set) grove runs no credential command and reads no cache: every forge fact
//!   is unknown, and that is not partial.
//! - **Unknown is a result:** a failed refresh serves the cache with its ages and says why beside it; a forge
//!   without its credential command (not on `PATH`) is unknown and not partial; anything else unknown is partial.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime};

use serde::Serialize;

use super::api::{self, Call, ForgeError, Pull, PullRef, Read, Seen};
use super::cache::{self, Cache, Locked};
use super::forgejo::Forgejo;
use super::github::GitHub;
use super::http::Http;
use super::secret::{self, Missing};
use crate::commands::Setup;
use crate::config::{ForgeConfig, ForgeKind};
use crate::context::Context;
use crate::fact::Fact;
use crate::output;
use crate::sources::State;

/// How long a refresh's facts are served without asking the forge again.
pub const TTL: Duration = Duration::from_secs(300);
const REFRESH_DEADLINE: Duration = Duration::from_secs(30);
const INSIDE_POT: &str = "inside a pot run (POT_POLICY is set): grove reads no forge";
/// The cache's `refresh.result` when the credential command is not configured or not on `PATH` (not partial)...
const CREDENTIAL_ABSENT: &str = "no-credential";
/// ...and when it failed (a missing file, say).
const CREDENTIAL_FAILED: &str = "credential";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The cache when fresh, else a refresh.
    Auto,
    Refresh,
    Cached,
}

/// Every configured forge's facts, and the repositories on them.
#[derive(Debug, Serialize)]
pub struct Report {
    pub forges: Vec<ForgeView>,
    pub repos: Vec<RepoView>,
}

#[derive(Debug, Serialize)]
pub struct ForgeView {
    pub name: String,
    pub kind: &'static str,
    pub url: String,
    pub me: Fact<String>,
    /// `ok`, or unknown with why the last refresh failed; its `observed_at` is when it ran.
    pub refresh: Fact<String>,
    pub requests: Requests,
    /// Open pull requests that request your review in the owners' repositories.
    pub review_requested: Fact<Vec<ReviewHit>>,
    /// `ok`, `absent` (no credential command, inside a pot run) or `failed`: what the exit code is made of.
    #[serde(skip)]
    pub state: State,
    /// Why the forge's read credential is missing, when the last attempt to get one failed (the command is not
    /// configured, not on `PATH`, or failed: a missing file). The inbox makes it a `forge.credential` item.
    #[serde(skip)]
    pub credential: Option<String>,
}

/// This invocation's HTTP requests to a forge (0 when served from the cache).
#[derive(Debug, Default, Clone, Copy, Serialize)]
pub struct Requests {
    pub total: usize,
    pub not_modified: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReviewHit {
    /// The repository's canonical identity: `FORGE_HOST/OWNER/NAME`.
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub author: String,
    pub updated_at: Option<String>,
    pub url: String,
    /// Whether grove has a checkout of the repository.
    pub checked_out: bool,
}

#[derive(Debug, Serialize)]
pub struct RepoView {
    /// The canonical identity: `FORGE_HOST/OWNER/NAME`.
    pub id: String,
    pub name: String,
    pub forge: String,
    pub slug: String,
    pub url: String,
    pub default_branch: Fact<String>,
    pub ci: Fact<CiView>,
    pub pulls: Fact<Vec<PullView>>,
    /// The main checkout.
    #[serde(skip)]
    pub path: PathBuf,
    /// Open pull requests in `pulls` that grove read closed after its list was fetched (the forge cache's closed
    /// records, tiers note §5): the inbox drops them. grove's state, not `grove/1`.
    #[serde(skip)]
    pub closed: BTreeSet<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CiView {
    #[serde(rename = "ref")]
    pub reference: String,
    pub sha: Option<String>,
    pub state: api::State,
    pub contexts: Vec<api::Context>,
}

/// The branch tuteur's weekly upgrade workflow force-pushes and opens its pull request from (`BRANCH:
/// patterns/upgrade` in tuteur's `tuteur-upgrade.yaml`, since tuteur 0.3.0). Who opens it is the owner of the
/// repository's `TUTEUR_PR_TOKEN`, which varies, so the branch is what grove recognises.
pub const UPGRADE_BRANCH: &str = "patterns/upgrade";

/// Whether `head` is an upgrade bot's branch: tuteur's ([`UPGRADE_BRANCH`]), or one grove.toml names in `[inbox]
/// upgrade_branches` (another bot's; tiers note §2.4).
pub fn is_upgrade(config: &crate::config::Config, head: &str) -> bool {
    head == UPGRADE_BRANCH || config.upgrade_branches.iter().any(|b| b == head)
}

#[derive(Debug, Clone, Serialize)]
#[allow(clippy::struct_excessive_bools)] // independent facts about whose it is, each a `grove forge --json` field
pub struct PullView {
    #[serde(flatten)]
    pub pull: Pull,
    /// The author is the credential's login.
    pub mine: bool,
    /// The head branch starts with `agent/`.
    pub agent: bool,
    /// The head branch is an upgrade bot's ([`is_upgrade`]): tuteur's, or one grove.toml names.
    pub upgrade: bool,
    /// You are a requested reviewer, or the review search found it.
    pub review_requested: bool,
    pub ci: PullCi,
    /// What a merge needs, read only for a merge candidate (reserved-steps note §1.2): an open pull request that is
    /// yours, an agent's, an upgrade bot's or requests your review, no draft, with CI `success` at its head. Absent
    /// otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merge: Option<MergeView>,
}

/// The forge's merge gate for a candidate, as read (reserved-steps note §1.1, §1.2).
#[derive(Debug, Clone, Serialize)]
pub struct MergeView {
    /// The base branch's protection rule (Forgejo): null when the base has none. Absent on a forge where grove
    /// reads no merge gate (GitHub).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protection: Option<Fact<Option<api::Protection>>>,
    /// How many protection rules the repository has, when they were read: some, none of which protects the base,
    /// makes the merge yours (it fails closed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rules: Option<usize>,
    /// Official approvals at the head that are neither stale nor dismissed: read only when the rule requires some.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approvals: Option<Fact<u64>>,
    /// Whether the repository allows merge commits; null when the forge does not say.
    pub allow_merge_commits: Fact<Option<bool>>,
    /// Whether the forge says it merges cleanly; null while it has not said.
    pub mergeable: Option<bool>,
}

/// A pull request's CI at its head: a state (`unknown` with a reason when it could not be read) and contexts.
#[derive(Debug, Clone, Serialize)]
pub struct PullCi {
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unknown: Option<String>,
    pub contexts: Vec<api::Context>,
}

impl Report {
    /// The forge source's state: `failed` when anything is partial, else `absent` when a forge could not be read
    /// at all for a reason that is not a failure, else `ok`.
    pub fn state(&self) -> State {
        let failed: Vec<String> = self
            .forges
            .iter()
            .filter_map(|f| match &f.state {
                State::Failed(why) => Some(format!("{}: {why}", f.name)),
                _ => None,
            })
            .collect();
        if !failed.is_empty() {
            return State::Failed(failed.join("; "));
        }
        let absent: Vec<String> = self
            .forges
            .iter()
            .filter_map(|f| match &f.state {
                State::Absent(why) => Some(format!("{}: {why}", f.name)),
                _ => None,
            })
            .collect();
        if absent.is_empty() {
            State::Ok
        } else {
            State::Absent(absent.join("; "))
        }
    }
}

/// A repository grove reads on a forge.
struct Target {
    index: usize,
    name: String,
    slug: String,
    id: String,
    url: String,
    path: PathBuf,
    /// From `refs/remotes/REMOTE/HEAD`.
    local_branch: Option<String>,
}

/// Read every configured forge, for the repositories `which` names (`None`: all of them).
pub fn read(ctx: &Context, setup: &Setup, which: Option<&[usize]>, mode: Mode) -> Report {
    let http = super::http::Ureq::new();
    read_with(ctx, setup, which, mode, &http)
}

pub fn read_with(
    ctx: &Context,
    setup: &Setup,
    which: Option<&[usize]>,
    mode: Mode,
    http: &dyn Http,
) -> Report {
    let inside_pot = std::env::var_os("POT_POLICY").is_some();
    let views = crate::parallel::map(&setup.config.forges, |forge| {
        let targets = targets(setup, forge, which);
        if inside_pot {
            return inert(ctx, forge, &targets);
        }
        one_forge(ctx, setup, forge, &targets, which.is_some(), mode, http)
    });
    let mut forges = Vec::new();
    let mut repos = Vec::new();
    for (forge, forge_repos) in views {
        forges.push(forge);
        repos.extend(forge_repos);
    }
    repos.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    Report { forges, repos }
}

/// Whether `skip` names repository `index` (`@tag`, a name, `owner/name`) or a slug (`owner/name`).
fn skipped(setup: &Setup, forge: &ForgeConfig, index: Option<usize>, slug: &str) -> bool {
    forge.skip.iter().any(|s| {
        if let Some(tag) = s.strip_prefix('@') {
            return index.is_some_and(|i| {
                setup
                    .groups
                    .tags
                    .iter()
                    .any(|(name, _, members)| name == tag && members.contains(&i))
            });
        }
        s.eq_ignore_ascii_case(slug) || index.is_some_and(|i| setup.repos[i].name == *s)
    })
}

fn targets(setup: &Setup, forge: &ForgeConfig, which: Option<&[usize]>) -> Vec<Target> {
    let indices: Vec<usize> = which.map_or_else(|| (0..setup.repos.len()).collect(), <[usize]>::to_vec);
    indices
        .into_iter()
        .filter_map(|index| {
            let repo = &setup.repos[index];
            let f = repo.forge.as_ref()?;
            if f.configured.as_deref() != Some(forge.name.as_str())
                || !forge.reads_owner(f.owner())
                || skipped(setup, forge, Some(index), &f.slug)
            {
                return None;
            }
            let local_branch = repo
                .primary_remote()
                .and_then(|r| crate::git::remote_head(&repo.path, &r.name).ok().flatten());
            Some(Target {
                index,
                name: repo.name.clone(),
                slug: f.slug.clone(),
                id: f.id().to_string(),
                url: f.url.clone(),
                path: repo.path.clone(),
                local_branch,
            })
        })
        .collect()
}

/// Inside a pot run: every fact unknown, no command run, no cache read.
fn inert(ctx: &Context, forge: &ForgeConfig, targets: &[Target]) -> (ForgeView, Vec<RepoView>) {
    let source = forge.kind.name();
    let now = ctx.now;
    let view = ForgeView {
        name: forge.name.clone(),
        kind: source,
        url: forge.url.clone(),
        me: unknown(source, now),
        refresh: unknown(source, now),
        requests: Requests::default(),
        review_requested: unknown(source, now),
        state: State::Absent(INSIDE_POT.into()),
        credential: None,
    };
    let repos = targets
        .iter()
        .map(|t| RepoView {
            id: t.id.clone(),
            name: t.name.clone(),
            forge: forge.name.clone(),
            slug: t.slug.clone(),
            url: t.url.clone(),
            default_branch: t
                .local_branch
                .clone()
                .map_or_else(|| unknown(source, now), |b| Fact::known(b, "git", now)),
            ci: unknown(source, now),
            pulls: unknown(source, now),
            path: t.path.clone(),
            closed: BTreeSet::new(),
        })
        .collect();
    (view, repos)
}

fn unknown<T>(source: &str, now: SystemTime) -> Fact<T> {
    Fact::unknown(INSIDE_POT, source, now)
}

/// The API base: `URL/api/v1` (Forgejo), `https://api.github.com` (github.com) or `URL/api/v3` (GitHub
/// Enterprise Server, and the tests' fake forge).
fn api_base(forge: &ForgeConfig) -> String {
    match forge.kind {
        ForgeKind::Forgejo => format!("{}/api/v1", forge.url),
        ForgeKind::GitHub if forge.host == "github.com" => "https://api.github.com".into(),
        ForgeKind::GitHub => format!("{}/api/v3", forge.url),
    }
}

/// Why a forge is not being refreshed now.
enum Offline {
    /// The cache is fresh (or `--cached`).
    Cache,
    Blocked(SystemTime),
    Busy,
    Credential(Missing),
}

#[allow(clippy::too_many_lines)] // one refresh, in order; the steps read best together
fn one_forge(
    ctx: &Context,
    setup: &Setup,
    forge: &ForgeConfig,
    targets: &[Target],
    narrowed: bool,
    mode: Mode,
    http: &dyn Http,
) -> (ForgeView, Vec<RepoView>) {
    let state_dir = ctx.state_dir();
    let now = ctx.now;
    let source = forge.kind.name();
    let mut cache = Cache::load(&state_dir, &forge.name);
    let seen_refresh = cache.refreshed_at.clone();
    let blocked = cache.blocked_until().filter(|t| *t > now);
    let expired = cache
        .refreshed_at()
        .is_none_or(|at| now.duration_since(at).unwrap_or_default() >= TTL);
    let deadline = Instant::now() + REFRESH_DEADLINE;

    let mut lock = None;
    let mut offline = Offline::Cache;
    let mut credential = None;
    let wanted = match mode {
        Mode::Cached => false,
        Mode::Refresh => true,
        Mode::Auto => expired,
    };
    if let Some(until) = blocked {
        offline = Offline::Blocked(until);
    } else if wanted {
        match cache::lock(&state_dir, &forge.name, deadline) {
            Locked::Free(l) => {
                // As it is now that it is ours: a closed record may have been written since it was loaded.
                cache = Cache::load(&state_dir, &forge.name);
                lock = Some(l);
            }
            Locked::Waited(l) => {
                cache = Cache::load(&state_dir, &forge.name);
                // Another refresh finished while we waited: its facts serve, unless this is a narrowed refresh (read
                // your writes) and it started before this read did (its `refreshed_at` is its start): a read of
                // what a step wrote must begin after the step (tiers note §5).
                let served = cache.refreshed_at != seen_refresh
                    && (!narrowed || cache.refreshed_at().is_some_and(|at| at >= now));
                if !served {
                    lock = Some(l);
                }
            }
            Locked::Busy => offline = Offline::Busy,
        }
        if lock.is_some() {
            match secret::obtain(ctx, forge.credential.as_deref()) {
                Ok(s) => credential = Some(s),
                Err(missing) => {
                    // Kept in the cache (never the credential: there is none), so a read of the cache alone, as
                    // the dashboard's, still knows the credential is missing. The next refresh tries again.
                    cache.refresh = cache::Refresh {
                        result: match missing {
                            Missing::Failed(_) => CREDENTIAL_FAILED,
                            _ => CREDENTIAL_ABSENT,
                        }
                        .into(),
                        error: Some(missing.reason()),
                        blocked_until: None,
                    };
                    let _ = cache.save(&state_dir, &forge.name);
                    offline = Offline::Credential(missing);
                }
            }
        }
    }
    let online = credential.is_some();

    let mut cx = Call::new(http, api_base(forge), cache, now, deadline);
    cx.offline = !online;
    if let Some(secret) = &credential {
        cx.auth = Some(match forge.kind {
            ForgeKind::Forgejo => ("token", secret),
            ForgeKind::GitHub => ("Bearer", secret),
        });
    }
    cx.headers = match forge.kind {
        ForgeKind::Forgejo => vec![("Accept", "application/json")],
        ForgeKind::GitHub => vec![
            ("Accept", "application/vnd.github+json"),
            ("X-GitHub-Api-Version", "2022-11-28"),
        ],
    };
    cx.conditional = forge.kind == ForgeKind::GitHub;
    let adapter: Box<dyn api::Forge> = match forge.kind {
        ForgeKind::Forgejo => Box::new(Forgejo),
        ForgeKind::GitHub => Box::new(GitHub { api: cx.api.clone() }),
    };
    let gathered = gather(adapter.as_ref(), &cx, forge, targets, &setup.config);

    // What the refresh was, and how the cache records it.
    let failures = cx.failures.lock().expect("failures lock").clone();
    let blocked_now = *cx.blocked.lock().expect("blocked lock");
    let mut cache = cx.cache.into_inner().expect("cache lock");
    // The closed records that outrank each repository's open list; then those a list fetched after them decides.
    let closed: Vec<BTreeSet<u64>> = targets
        .iter()
        .zip(&gathered.pulls)
        .map(|(t, pulls)| {
            pulls
                .as_ref()
                .map(|seen| cache.closed_since(&t.slug, seen.fetched_at, now))
                .unwrap_or_default()
        })
        .collect();
    if online {
        for (t, pulls) in targets.iter().zip(&gathered.pulls) {
            if let Ok(seen) = pulls {
                let open: Vec<u64> = seen.value.iter().map(|p| p.number).collect();
                cache.prune_closed(&t.slug, seen.fetched_at, &open);
            }
        }
        cache.expire_closed(now);
    }
    let credential_missing = (!online
        && matches!(
            cache.refresh.result.as_str(),
            CREDENTIAL_ABSENT | CREDENTIAL_FAILED
        ))
    .then(|| {
        cache
            .refresh
            .error
            .clone()
            .unwrap_or_else(|| "no credential".into())
    });
    let refresh: Fact<String>;
    let state: State;
    if online {
        let failed = failures.first().map(ToString::to_string);
        // A refresh of some repositories (an address) is not a refresh of the forge: it neither makes the cache
        // fresh nor prunes the others' entries. A rate limit is recorded either way.
        if !narrowed {
            cache.refreshed_at = Some(output::timestamp(now));
            cache.refresh = cache::Refresh {
                result: if failed.is_some() { "failed" } else { "ok" }.into(),
                error: failed.clone(),
                blocked_until: None,
            };
            if failed.is_none() {
                let touched = cx.touched.lock().expect("touched lock");
                cache.entries.retain(|k, _| touched.contains(k));
            }
        }
        cache.refresh.blocked_until = blocked_now.map(output::timestamp);
        let _ = cache.save(&state_dir, &forge.name);
        refresh = match &failed {
            None => Fact::known("ok".to_string(), source, now),
            Some(why) => Fact::unknown(why.clone(), source, now),
        };
        state = failed.map_or(State::Ok, State::Failed);
    } else {
        let at = cache.refreshed_at().unwrap_or(now);
        (refresh, state) = match offline {
            Offline::Credential(Missing::Failed(why)) => {
                (Fact::unknown(why.clone(), source, now), State::Failed(why))
            }
            Offline::Credential(missing) => {
                let why = missing.reason();
                (Fact::unknown(why.clone(), source, now), State::Absent(why))
            }
            Offline::Blocked(until) => {
                let why = ForgeError::RateLimited { until }.to_string();
                (Fact::unknown(why.clone(), source, at), State::Failed(why))
            }
            Offline::Busy => {
                let why = "another grove holds the forge cache's lock".to_string();
                (Fact::unknown(why.clone(), source, now), State::Failed(why))
            }
            Offline::Cache => match (cache.refresh.result.as_str(), &cache.refresh.error) {
                ("ok", _) => (Fact::known("ok".to_string(), source, at), State::Ok),
                (CREDENTIAL_ABSENT, error) => {
                    let why = error.clone().unwrap_or_else(|| "no credential".into());
                    (Fact::unknown(why.clone(), source, now), State::Absent(why))
                }
                ("", _) => {
                    let why = "never refreshed (grove forge --refresh)".to_string();
                    (Fact::unknown(why.clone(), source, now), State::Failed(why))
                }
                (_, error) => {
                    let why = error.clone().unwrap_or_else(|| "the last refresh failed".into());
                    (Fact::unknown(why.clone(), source, at), State::Failed(why))
                }
            },
        };
    }
    drop(lock);

    let requests = Requests {
        total: cx.requests.load(Ordering::Relaxed),
        not_modified: cx.not_modified.load(Ordering::Relaxed),
    };
    let (view, mut repos) = assemble(ctx, setup, forge, targets, gathered, narrowed, refresh, requests);
    for (repo, closed) in repos.iter_mut().zip(closed) {
        repo.closed = closed;
    }
    let unknown = view.me.get().is_none()
        || view.review_requested.get().is_none()
        || repos
            .iter()
            .any(|r| r.pulls.get().is_none() || r.ci.get().is_none());
    let state = match state {
        State::Ok if unknown => State::Failed("some forge facts are unknown".into()),
        other => other,
    };
    (
        ForgeView {
            state,
            credential: credential_missing,
            ..view
        },
        repos,
    )
}

/// What a refresh (or the cache) gave, per request.
struct Gathered {
    me: Read<String>,
    reviews: Read<Vec<PullRef>>,
    branch: Vec<Read<String>>,
    ci: Vec<Option<Read<api::Ci>>>,
    pulls: Vec<Read<Vec<Pull>>>,
    /// CI per head SHA, keyed `slug@sha`.
    pull_ci: BTreeMap<String, Read<api::Ci>>,
    /// Per repository: what grove read of the repository itself (its default branch, merge commits allowed).
    info: Vec<Option<Read<api::RepoInfo>>>,
    /// Per repository with a merge candidate: its branch protection rules (Forgejo).
    protections: Vec<Option<Read<Vec<api::Protection>>>>,
    /// Per merge candidate, keyed `slug#N`: the pull request itself (GitHub) and its reviews (Forgejo, when its
    /// base's rule requires approvals).
    candidates: BTreeMap<String, Candidate>,
}

#[derive(Default)]
struct Candidate {
    now: Option<Read<api::PullNow>>,
    reviews: Option<Read<Vec<api::Review>>>,
}

/// The protection rule for `base` among `rules`, as Forgejo picks it: the rule named exactly for the branch, else
/// the first whose name is a glob that matches it (`*` does not cross `/`). A name that is no valid glob matches
/// nothing; a repository with rules none of which matches makes the merge yours (`inbox::merge`), so a glob grove
/// reads differently fails closed.
fn rule_for<'r>(rules: &'r [api::Protection], base: &str) -> Option<&'r api::Protection> {
    let options = glob::MatchOptions {
        case_sensitive: true,
        require_literal_separator: true,
        require_literal_leading_dot: false,
    };
    rules.iter().find(|r| r.rule == base).or_else(|| {
        rules
            .iter()
            .find(|r| glob::Pattern::new(&r.rule).is_ok_and(|p| p.matches_with(base, options)))
    })
}

enum Task<'t> {
    Me,
    Search(&'t str),
    Reviews,
    Repo(usize),
}

enum Out {
    Me(Read<String>),
    Search(String, Option<Read<BTreeSet<String>>>),
    Reviews(Read<Vec<PullRef>>),
    Repo(
        usize,
        Read<String>,
        Option<Read<api::RepoInfo>>,
        Option<Read<api::Ci>>,
        Option<Read<Vec<Pull>>>,
    ),
}

#[allow(clippy::too_many_lines)] // the refresh's reads, in the order they depend on each other
fn gather(
    adapter: &dyn api::Forge,
    cx: &Call,
    forge: &ForgeConfig,
    targets: &[Target],
    config: &crate::config::Config,
) -> Gathered {
    let owners: BTreeSet<String> = targets
        .iter()
        .map(|t| t.slug.split('/').next().unwrap_or_default().to_ascii_lowercase())
        .collect();
    let mut tasks = vec![Task::Me, Task::Reviews];
    tasks.extend(owners.iter().map(|o| Task::Search(o.as_str())));
    tasks.extend((0..targets.len()).map(Task::Repo));
    let outs = crate::parallel::map(&tasks, |task| match task {
        Task::Me => Out::Me(adapter.me(cx)),
        Task::Reviews => Out::Reviews(adapter.review_requests(cx, &forge.owners)),
        Task::Search(owner) => Out::Search((*owner).to_string(), adapter.repos_with_pulls(cx, owner)),
        Task::Repo(i) => {
            let t = &targets[*i];
            let (branch, info) = if let Some(b) = &t.local_branch {
                let local = Seen::at(b.clone(), cx.now);
                (Ok(local), None)
            } else {
                let info = adapter.repo(cx, &t.slug);
                let branch = info.clone().map(|s| s.map(|v| v.default_branch));
                (branch, Some(info))
            };
            let ci = branch.as_ref().ok().map(|b| adapter.ci(cx, &t.slug, &b.value));
            let pulls = (adapter.kind() == ForgeKind::GitHub).then(|| adapter.open_pulls(cx, &t.slug));
            Out::Repo(*i, branch, info, ci, pulls)
        }
    });

    let mut me = Err(ForgeError::NotCached("not read".into()));
    let mut reviews = Err(ForgeError::NotCached("not read".into()));
    let mut searches: BTreeMap<String, Read<BTreeSet<String>>> = BTreeMap::new();
    let mut branch: Vec<Read<String>> = (0..targets.len())
        .map(|_| Err(ForgeError::NotCached("not read".into())))
        .collect();
    let mut ci: Vec<Option<Read<api::Ci>>> = (0..targets.len()).map(|_| None).collect();
    let mut info: Vec<Option<Read<api::RepoInfo>>> = (0..targets.len()).map(|_| None).collect();
    let mut pulls: Vec<Option<Read<Vec<Pull>>>> = (0..targets.len()).map(|_| None).collect();
    for out in outs {
        match out {
            Out::Me(r) => me = r,
            Out::Reviews(r) => reviews = r,
            Out::Search(owner, Some(r)) => {
                searches.insert(owner, r);
            }
            Out::Search(_, None) => {}
            Out::Repo(i, read_branch, read_info, read_ci, read_pulls) => {
                branch[i] = read_branch;
                info[i] = read_info;
                ci[i] = read_ci;
                pulls[i] = read_pulls;
            }
        }
    }

    // Forgejo: the pulls of the repositories the searches found; the others have none, as of the search.
    let need: Vec<usize> = (0..targets.len()).filter(|&i| pulls[i].is_none()).collect();
    let read_pulls = crate::parallel::map(&need, |&i| {
        let t = &targets[i];
        let owner = t.slug.split('/').next().unwrap_or_default().to_ascii_lowercase();
        match searches.get(&owner) {
            Some(Ok(found)) if !found.value.iter().any(|s| s.eq_ignore_ascii_case(&t.slug)) => {
                Ok(found.clone().map(|_| Vec::new()))
            }
            Some(Err(e)) => Err(e.clone()),
            _ => adapter.open_pulls(cx, &t.slug),
        }
    });
    for (i, r) in need.into_iter().zip(read_pulls) {
        pulls[i] = Some(r);
    }
    let pulls: Vec<Read<Vec<Pull>>> = pulls
        .into_iter()
        .map(|p| p.unwrap_or_else(|| Err(ForgeError::NotCached("not read".into()))))
        .collect();

    // CI of each open PR's head.
    let heads: Vec<(String, String)> = targets
        .iter()
        .zip(&pulls)
        .filter_map(|(t, p)| p.as_ref().ok().map(|p| (t, p)))
        .flat_map(|(t, p)| {
            p.value
                .iter()
                .filter(|pull| !pull.head_sha.is_empty())
                .map(|pull| (t.slug.clone(), pull.head_sha.clone()))
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let read_ci = crate::parallel::map(&heads, |(slug, sha)| adapter.ci(cx, slug, sha));
    let pull_ci: BTreeMap<String, Read<api::Ci>> = heads
        .into_iter()
        .zip(read_ci)
        .map(|((slug, sha), r)| (format!("{slug}@{sha}"), r))
        .collect();

    let (protections, candidates) = merge_reads(
        adapter, cx, targets, &me, &reviews, &pulls, &pull_ci, &mut info, config,
    );
    Gathered {
        me,
        reviews,
        branch,
        ci,
        pulls,
        pull_ci,
        info,
        protections,
        candidates,
    }
}

type MergeReads = (
    Vec<Option<Read<Vec<api::Protection>>>>,
    BTreeMap<String, Candidate>,
);

/// The merge reads of the merge candidates (reserved-steps note §1.2): an open pull request that is yours, an
/// agent's, an upgrade bot's or requests your review, no draft, with CI `success` at its head. Only they cost these
/// reads: the repository (when not read already), its branch protection, and per candidate the pull request itself
/// (GitHub) or its reviews (Forgejo, when the base's rule requires approvals).
#[allow(clippy::too_many_arguments)] // what the refresh read so far, by reference
fn merge_reads(
    adapter: &dyn api::Forge,
    cx: &Call,
    targets: &[Target],
    me: &Read<String>,
    reviews: &Read<Vec<PullRef>>,
    pulls: &[Read<Vec<Pull>>],
    pull_ci: &BTreeMap<String, Read<api::Ci>>,
    info: &mut [Option<Read<api::RepoInfo>>],
    config: &crate::config::Config,
) -> MergeReads {
    let login = me.as_ref().ok().map(|m| m.value.to_ascii_lowercase());
    let requested: BTreeSet<(String, u64)> = reviews
        .as_ref()
        .map(|seen| {
            seen.value
                .iter()
                .map(|p| (p.slug.to_ascii_lowercase(), p.number))
                .collect()
        })
        .unwrap_or_default();
    let wanted: Vec<(usize, &Pull)> = targets
        .iter()
        .enumerate()
        .zip(pulls)
        .filter_map(|((i, t), p)| p.as_ref().ok().map(|p| (i, t, p)))
        .flat_map(|(i, t, p)| p.value.iter().map(move |pull| (i, t, pull)))
        .filter(|(_, t, pull)| {
            let ci_green = pull_ci
                .get(&format!("{}@{}", t.slug, pull.head_sha))
                .and_then(|r| r.as_ref().ok())
                .is_some_and(|c| c.value.state() == api::State::Success);
            let me = |name: &str| login.as_deref() == Some(name.to_ascii_lowercase().as_str());
            let whose = me(&pull.author)
                || pull.head.starts_with("agent/")
                || is_upgrade(config, &pull.head)
                || pull.requested_reviewers.iter().any(|r| me(r))
                || requested.contains(&(t.slug.to_ascii_lowercase(), pull.number));
            whose && !pull.draft && !pull.head_sha.is_empty() && ci_green
        })
        .map(|(i, _, pull)| (i, pull))
        .collect();
    let repos: Vec<usize> = wanted
        .iter()
        .map(|(i, _)| *i)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let repo_reads = crate::parallel::map(&repos, |&i| {
        let t = &targets[i];
        let info = info[i].is_none().then(|| adapter.repo(cx, &t.slug));
        (info, adapter.protections(cx, &t.slug))
    });
    let mut protections: Vec<Option<Read<Vec<api::Protection>>>> = (0..targets.len()).map(|_| None).collect();
    for (&i, (read, rules)) in repos.iter().zip(repo_reads) {
        if read.is_some() {
            info[i] = read;
        }
        protections[i] = rules;
    }
    let pull_reads = crate::parallel::map(&wanted, |(i, pull)| {
        let t = &targets[*i];
        let now = (adapter.kind() == ForgeKind::GitHub).then(|| adapter.pull(cx, &t.slug, pull.number));
        let gated = protections[*i]
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .and_then(|rules| rule_for(&rules.value, &pull.base))
            .is_some_and(|rule| rule.required_approvals > 0);
        let reviews = if gated {
            adapter.reviews(cx, &t.slug, pull.number)
        } else {
            None
        };
        (format!("{}#{}", t.slug, pull.number), Candidate { now, reviews })
    });
    (protections, pull_reads.into_iter().collect())
}

fn fact<T, U>(read: Read<T>, source: &str, now: SystemTime, map: impl FnOnce(T) -> U) -> Fact<U> {
    match read {
        Ok(seen) => Fact::known(map(seen.value), source, seen.observed_at),
        Err(e) => Fact::unknown(e.to_string(), source, now),
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)] // one forge's facts, assembled in one place
fn assemble(
    ctx: &Context,
    setup: &Setup,
    forge: &ForgeConfig,
    targets: &[Target],
    gathered: Gathered,
    narrowed: bool,
    refresh: Fact<String>,
    requests: Requests,
) -> (ForgeView, Vec<RepoView>) {
    let now = ctx.now;
    let source = forge.kind.name();
    let me = fact(gathered.me, source, now, |m| m);
    let login = me.get().cloned();
    let is_me = |name: &str| login.as_deref().is_some_and(|m| m.eq_ignore_ascii_case(name));

    let by_slug: BTreeMap<String, usize> = targets
        .iter()
        .enumerate()
        .map(|(i, t)| (t.slug.to_ascii_lowercase(), i))
        .collect();
    // Hits in the owners' repositories, not skipped, and (with an address) only in the named repositories.
    let reviews: Read<Vec<PullRef>> = gathered.reviews.map(|seen| {
        seen.map(|v| {
            v.into_iter()
                .filter(|p| {
                    let owner = p.slug.split('/').next().unwrap_or_default();
                    let target = by_slug.get(&p.slug.to_ascii_lowercase());
                    forge.reads_owner(owner)
                        && !skipped(setup, forge, target.map(|&i| targets[i].index), &p.slug)
                        && (!narrowed || target.is_some())
                })
                .collect()
        })
    });
    let review_keys: BTreeSet<(String, u64)> = reviews
        .as_ref()
        .map(|seen| {
            seen.value
                .iter()
                .map(|p| (p.slug.to_ascii_lowercase(), p.number))
                .collect()
        })
        .unwrap_or_default();
    let review_requested = fact(reviews, source, now, |hits| {
        hits.into_iter()
            .map(|p| ReviewHit {
                repo: format!("{}/{}", forge.host, p.slug),
                checked_out: by_slug.contains_key(&p.slug.to_ascii_lowercase()),
                number: p.number,
                title: p.title,
                author: p.author,
                updated_at: p.updated_at,
                url: p.url,
            })
            .collect()
    });

    let mut repos = Vec::new();
    let pull_ci = gathered.pull_ci;
    let mut candidates = gathered.candidates;
    for (((((t, branch), ci), pulls), info), protections) in targets
        .iter()
        .zip(gathered.branch)
        .zip(gathered.ci)
        .zip(gathered.pulls)
        .zip(gathered.info)
        .zip(gathered.protections)
    {
        let branch_source = if t.local_branch.is_some() { "git" } else { source };
        let default_branch = fact(branch, branch_source, now, |b| b);
        let ci = match (ci, default_branch.get()) {
            (Some(read), Some(name)) => fact(read, source, now, |c| CiView {
                reference: name.clone(),
                state: c.state(),
                sha: c.sha,
                contexts: c.contexts,
            }),
            _ => Fact::unknown("the default branch is unknown", source, now),
        };
        let pulls = fact(pulls, source, now, |pulls| {
            pulls
                .into_iter()
                .map(|mut pull| {
                    let merge = candidates
                        .remove(&format!("{}#{}", t.slug, pull.number))
                        .map(|c| merge_view(c, &mut pull, info.as_ref(), protections.as_ref(), source, now));
                    let ci = match pull_ci.get(&format!("{}@{}", t.slug, pull.head_sha)) {
                        Some(Ok(seen)) => PullCi {
                            state: seen.value.state().name().into(),
                            unknown: None,
                            contexts: seen.value.contexts.clone(),
                        },
                        Some(Err(e)) => PullCi {
                            state: "unknown".into(),
                            unknown: Some(e.to_string()),
                            contexts: Vec::new(),
                        },
                        None => PullCi {
                            state: "unknown".into(),
                            unknown: Some("no head commit".into()),
                            contexts: Vec::new(),
                        },
                    };
                    PullView {
                        mine: is_me(&pull.author),
                        agent: pull.head.starts_with("agent/"),
                        upgrade: is_upgrade(&setup.config, &pull.head),
                        review_requested: pull.requested_reviewers.iter().any(|r| is_me(r))
                            || review_keys.contains(&(t.slug.to_ascii_lowercase(), pull.number)),
                        ci,
                        merge,
                        pull,
                    }
                })
                .collect()
        });
        repos.push(RepoView {
            id: t.id.clone(),
            name: t.name.clone(),
            forge: forge.name.clone(),
            slug: t.slug.clone(),
            url: t.url.clone(),
            default_branch,
            ci,
            pulls,
            path: t.path.clone(),
            closed: BTreeSet::new(),
        });
    }
    let view = ForgeView {
        name: forge.name.clone(),
        kind: source,
        url: forge.url.clone(),
        me,
        refresh,
        requests,
        review_requested,
        state: State::Ok,
        credential: None,
    };
    (view, repos)
}

/// A candidate's merge facts from what was read. GitHub's `mergeable` comes from the pull request itself, and the
/// `pull` fact takes it too.
fn merge_view(
    candidate: Candidate,
    pull: &mut Pull,
    info: Option<&Read<api::RepoInfo>>,
    protections: Option<&Read<Vec<api::Protection>>>,
    source: &str,
    now: SystemTime,
) -> MergeView {
    let mut mergeable = pull.mergeable;
    if let Some(read) = candidate.now {
        match read {
            Ok(seen) => {
                pull.mergeable = seen.value.mergeable;
                mergeable = seen.value.merges_cleanly();
            }
            Err(_) => mergeable = None,
        }
    }
    let protection = protections.map(|read| match read {
        Ok(seen) => Fact::known(
            rule_for(&seen.value, &pull.base).cloned(),
            source,
            seen.observed_at,
        ),
        Err(e) => Fact::unknown(e.to_string(), source, now),
    });
    let rules = protections
        .and_then(|read| read.as_ref().ok())
        .map(|seen| seen.value.len());
    let approvals = candidate.reviews.map(|read| {
        fact(read, source, now, |reviews| {
            api::approvals_at(&reviews, &pull.head_sha)
        })
    });
    let allow_merge_commits = match info {
        Some(Ok(seen)) => Fact::known(seen.value.allow_merge_commits, source, seen.observed_at),
        Some(Err(e)) => Fact::unknown(e.to_string(), source, now),
        None => Fact::unknown("not read", source, now),
    };
    MergeView {
        protection,
        rules,
        approvals,
        allow_merge_commits,
        mergeable,
    }
}

/// One pull request as the forge has it now, past the cache (`grove forge ADDRESS --pr N --expect-…`, reserved-steps
/// note §1.3): the pull request, CI at its head when it is open, and its merge commit's parents when it merged.
#[derive(Debug, Serialize)]
pub struct PullCheck {
    /// The repository's identity: `FORGE_HOST/OWNER/NAME`.
    pub repo: String,
    /// `OWNER/NAME`.
    pub slug: String,
    pub pull: api::PullNow,
    /// CI's state at the head (`success`, `pending`, `failure`, `none`), when it is open.
    pub ci: Option<&'static str>,
    /// The merge commit's parents, when it merged.
    pub parents: Option<Vec<String>>,
    pub source: &'static str,
    pub observed_at: crate::observe::Time,
}

/// Read pull request `number` of repository `index` now: a narrowed read of that one pull request past the cache.
/// It writes nothing (the cache is neither read nor changed). An error says why it could not be read.
pub fn pull_check(ctx: &Context, setup: &Setup, index: usize, number: u64) -> Result<PullCheck, String> {
    if std::env::var_os("POT_POLICY").is_some() {
        return Err(INSIDE_POT.into());
    }
    let repo = &setup.repos[index];
    let forge = setup
        .config
        .forges
        .iter()
        .find(|f| !targets(setup, f, Some(&[index])).is_empty())
        .ok_or_else(|| {
            format!(
                "{} is on no forge grove reads ([forges] in grove.toml)",
                repo.name
            )
        })?;
    let target = targets(setup, forge, Some(&[index])).remove(0);
    let secret = secret::obtain(ctx, forge.credential.as_deref()).map_err(|m| m.reason())?;
    let http = super::http::Ureq::new();
    let mut cx = Call::new(
        &http,
        api_base(forge),
        Cache::empty(),
        ctx.now,
        Instant::now() + REFRESH_DEADLINE,
    );
    cx.offline = false;
    cx.auth = Some(match forge.kind {
        ForgeKind::Forgejo => ("token", &secret),
        ForgeKind::GitHub => ("Bearer", &secret),
    });
    cx.headers = match forge.kind {
        ForgeKind::Forgejo => vec![("Accept", "application/json")],
        ForgeKind::GitHub => vec![
            ("Accept", "application/vnd.github+json"),
            ("X-GitHub-Api-Version", "2022-11-28"),
        ],
    };
    let adapter: Box<dyn api::Forge> = match forge.kind {
        ForgeKind::Forgejo => Box::new(Forgejo),
        ForgeKind::GitHub => Box::new(GitHub { api: cx.api.clone() }),
    };
    let slug = &target.slug;
    let pull = adapter.pull(&cx, slug, number).map_err(|e| e.to_string())?.value;
    let ci = if pull.state == "open" && !pull.head_sha.is_empty() {
        Some(
            adapter
                .ci(&cx, slug, &pull.head_sha)
                .map_err(|e| e.to_string())?
                .value
                .state()
                .name(),
        )
    } else {
        None
    };
    let parents = match (&pull.merged, &pull.merge_commit_sha) {
        (true, Some(sha)) => Some(adapter.parents(&cx, slug, sha).map_err(|e| e.to_string())?.value),
        _ => None,
    };
    Ok(PullCheck {
        repo: target.id,
        slug: slug.clone(),
        pull,
        ci,
        parents,
        source: forge.kind.name(),
        observed_at: crate::observe::Time(ctx.now),
    })
}

/// Record in the forge cache that `check`'s pull request is closed (tiers note §5, D16): a closed record, which
/// outranks an open list fetched before it, so the item ends at once in every read of the cache. Under the cache's
/// lock, waiting for a refresh that holds it up to the refresh deadline. An error says why nothing was recorded.
pub fn record_closed(ctx: &Context, setup: &Setup, index: usize, check: &PullCheck) -> Result<(), String> {
    if std::env::var_os("POT_POLICY").is_some() {
        return Err(INSIDE_POT.into());
    }
    let forge = setup
        .config
        .forges
        .iter()
        .find(|f| !targets(setup, f, Some(&[index])).is_empty())
        .ok_or_else(|| format!("{} is on no forge grove reads", setup.repos[index].name))?;
    let state_dir = ctx.state_dir();
    let _lock = match cache::lock(&state_dir, &forge.name, Instant::now() + REFRESH_DEADLINE) {
        Locked::Free(l) | Locked::Waited(l) => l,
        Locked::Busy => return Err("another grove holds the forge cache's lock".into()),
    };
    let mut cache = Cache::load(&state_dir, &forge.name);
    cache.closed.insert(
        cache::closed_key(&check.slug, check.pull.number),
        cache::Closed {
            merged: check.pull.merged,
            head_sha: check.pull.head_sha.clone(),
            observed_at: output::timestamp(check.observed_at.0),
        },
    );
    cache.expire_closed(ctx.now);
    cache
        .save(&state_dir, &forge.name)
        .map_err(|e| format!("cannot write the forge cache: {e}"))
}
