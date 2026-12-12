//! Items from landing plans (`landing-plan/1`, asst's lander): `plan.sign` per plan with no signature that has not
//! expired, and `plan.land` per signed plan the lander has not landed in full, or per expired plan not landed.
//!
//! Plans are read from the `HEAD` tree of the checkout that holds `release.plans` (Decision 5 of the inbox note),
//! and a plan is signed only when its working file is byte-identical to that blob: the person signs what was
//! reviewed and merged. Signing uses the key path from `git config user.signingkey` (Decision 4), the key
//! `asst land --sign-tags` signs tags with; grove never reads the key. The steps:
//!
//! - `plan.sign`: `ssh-keygen -Y sign -f KEY -n landing-plan ID.md` (sign), then the lander's preflight,
//!   `asst land --plan ID.md --dry-run --sign-tags --json` (read), which verifies the new signature.
//! - `plan.land`: `asst land --plan ID.md --sign-tags` (merge): the lander verifies, preflights every entry, and
//!   lands them, signing tags with the same key.
//! - An expired plan only an agent can replace: manual.
//!
//! A plan ends when every entry it would land is settled, whoever settled it, signed, unsigned or expired (tiers
//! note §4, D14, D15). An entry is read from git (the checkout of its repository here, as of the last fetch) and the
//! forge facts' open pull requests:
//!
//! - `merge REPO#N BASE -> SHA`: `done` when SHA is an ancestor of `REMOTE/BASE`; `closed` when not, and the forge's
//!   open pull requests of REPO are known and do not include #N; `open` when #N is open; `unknown` otherwise.
//! - `tag REPO TAG at SHA`: `done` when a signed `TAG` names SHA; `taken` when `TAG` names another commit or is not
//!   signed (tags never move); `open` when there is no `TAG`; `unknown` without a checkout.
//!
//! `done`, `closed` and `taken` are settled. Git's half is read with the plans (`read_entries`); the forge's half
//! (`settle`) runs after the forges are read, drops the settled plans' items, gives the rest the `settled` fact,
//! and says which plans ended, so they no longer hold their repositories' `release.unreleased`. A pull request
//! missing from a list read before the plan was written is `unknown`, not `closed`: it may have been opened since.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::json;

use super::forge::OpenPulls;
use super::{Draft, Signs, repo_identity, time};
use crate::commands::Setup;
use crate::context::Context;
use crate::sources::State;
use crate::sources::landing::{self, Entry, Plan};
use crate::step::{Class, Step};

/// The plans under `release.plans`, and the source's state: absent when grove.toml names no plans directory.
pub fn load(ctx: &Context, setup: &Setup) -> (Vec<Plan>, State) {
    let Some(dir) = &setup.config.plans else {
        return (
            Vec::new(),
            State::Absent("grove.toml has no release.plans".into()),
        );
    };
    match landing::plans(&ctx.expand(dir)) {
        Ok((plans, problems)) => {
            let state = problems
                .first()
                .map_or(State::Ok, |p| State::Failed(format!("{dir}: {p}")));
            (plans, state)
        }
        Err(reason) => (Vec::new(), State::Failed(reason)),
    }
}

pub fn items(ctx: &Context, plans: &[Plan]) -> Vec<Draft> {
    let key = signing_key(ctx);
    plans
        .iter()
        .filter(|p| !p.complete())
        .map(|p| draft(ctx, p, &key))
        .collect()
}

/// The person's signing key: `git config user.signingkey`, a path, with `gpg.format = ssh`. Otherwise why not.
pub(crate) fn signing_key(ctx: &Context) -> Result<PathBuf, String> {
    let fix = "set git config --global user.signingkey to your SSH key's path, with gpg.format = ssh";
    let format = crate::git::config_get("gpg.format").ok().flatten();
    if format.as_deref() != Some("ssh") {
        return Err(format!("git's signing format is not ssh: {fix}"));
    }
    match crate::git::config_get("user.signingkey").ok().flatten() {
        Some(key) if key.starts_with('/') || key.starts_with("~/") => Ok(ctx.expand(&key)),
        Some(_) => Err(format!("user.signingkey is not a key's path: {fix}")),
        None => Err(format!("user.signingkey is not set: {fix}")),
    }
}

fn draft(ctx: &Context, plan: &Plan, key: &Result<PathBuf, String>) -> Draft {
    let folder = plan.path.parent().unwrap_or(Path::new("/")).to_path_buf();
    let file = plan
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let day = |at: SystemTime| time(at)[..10].to_string();
    let expired = plan.expired(ctx.now);
    let entries: Vec<String> = plan.entries.iter().map(|e| e.text.clone()).collect();
    let landed = plan.outcome.as_ref().map(|o| (o.landed, o.of));

    let (kind, title, next, ends_when) = if expired {
        let state = match landed {
            Some((n, of)) if n > 0 => format!("{n} of {of} entries landed"),
            _ => "not landed".into(),
        };
        (
            "plan.land",
            format!("plan {}: expired {}, {state}", plan.id, day(plan.expires)),
            vec![Step::manual(
                "ask the lead for a new plan from the remaining entries",
            )],
            "a new plan replaces it (only an agent writes plans), or every entry is settled",
        )
    } else if !plan.signed {
        let sign = sign_step(key, &file, &folder);
        (
            "plan.sign",
            format!("plan {}: unsigned, expires {}", plan.id, day(plan.expires)),
            vec![
                sign,
                Step::run(
                    [
                        "asst",
                        "land",
                        "--plan",
                        &file,
                        "--dry-run",
                        "--sign-tags",
                        "--json",
                    ],
                    &folder,
                    Class::Read,
                ),
            ],
            "a signature ID.md.sig is beside the plan, or every entry is settled",
        )
    } else {
        let state = match (&plan.outcome, landed) {
            (Some(o), Some((n, of))) if o.stopped.is_some() || !o.reasons.is_empty() => {
                format!("stopped, {n} of {of} entries landed")
            }
            (Some(_), Some((n, of))) => format!("{n} of {of} entries landed"),
            _ => "signed, not landed".into(),
        };
        (
            "plan.land",
            format!("plan {}: {state}", plan.id),
            vec![Step::run(
                ["asst", "land", "--plan", &file, "--sign-tags"],
                &folder,
                Class::Merge,
            )],
            "the lander's outcome says every entry landed, or every entry is settled",
        )
    };

    let signs = signs(kind, expired, plan, key);
    let blocked = (kind == "plan.sign" && !plan.matches_head).then(|| {
        format!(
            "{} differs from its HEAD blob: grove signs only a committed plan",
            ctx.tilde(&plan.path)
        )
    });

    let facts = facts(ctx, plan, &entries);
    Draft {
        host: None,
        kind,
        group: "release",
        id: plan.id.clone(),
        title,
        repo: None,
        at: plan.created.map(time),
        rev: json!({
            "sha256": plan.sha256,
            "signed": plan.signed,
            "outcome": plan.outcome.as_ref().map(|o| &o.sha256),
            "expired": expired,
        }),
        facts,
        next,
        verb: None,
        also: Vec::new(),
        blocked,
        signs,
        signer: None,
        ends_when,
    }
}

/// A plan's facts: the plan (as read at `HEAD`), its signature, and the lander's outcome when there is one.
fn facts(
    ctx: &Context,
    plan: &Plan,
    entries: &[String],
) -> BTreeMap<String, crate::fact::Fact<serde_json::Value>> {
    let source = "landing plan";
    let now = ctx.now;
    let mut facts = BTreeMap::new();
    let mut fact = |name: &str, value: serde_json::Value| {
        facts.insert(name.to_string(), Draft::fact(value, source, now));
    };
    fact("path", json!(plan.path));
    fact("created", json!(plan.created.map(time)));
    fact("expires", json!(time(plan.expires)));
    fact("entries", json!(entries));
    fact(
        "sha256",
        json!({ "sha256": plan.sha256, "matches_head": plan.matches_head }),
    );
    facts.insert(
        "signature".into(),
        Draft::fact(if plan.signed { "present" } else { "none" }, source, now),
    );
    if let Some(o) = &plan.outcome {
        facts.insert(
            "outcome".into(),
            Draft::fact(
                json!({ "landed": o.landed, "of": o.of, "stopped": o.stopped, "signer": o.signer }),
                "landing outcome",
                now,
            ),
        );
    }
    facts
}

/// What the item's steps sign: a plan (`plan.sign`), or the tags a landing signs (`plan.land`, when it has tags).
fn signs(kind: &str, expired: bool, plan: &Plan, key: &Result<PathBuf, String>) -> Option<Signs> {
    let tags: Vec<String> = plan.entries.iter().filter_map(|e| e.tag.clone()).collect();
    let (namespace, entries, tags) = match kind {
        "plan.sign" => (
            landing::NAMESPACE,
            plan.entries.iter().map(|e| e.text.clone()).collect(),
            Vec::new(),
        ),
        "plan.land" if !expired && !tags.is_empty() => ("git", Vec::new(), tags),
        _ => return None,
    };
    Some(Signs {
        file: plan.path.clone(),
        sha256: plan.sha256.clone(),
        matches_head: plan.matches_head,
        namespace,
        key: key.as_ref().ok().cloned(),
        entries,
        tags,
    })
}

/// `ssh-keygen -Y sign -f KEY -n landing-plan FILE` in the plan's folder, or why there is no key (manual).
fn sign_step(key: &Result<PathBuf, String>, file: &str, folder: &Path) -> Step {
    match key {
        Ok(key) => Step::run(
            [
                "ssh-keygen",
                "-Y",
                "sign",
                "-f",
                &key.display().to_string(),
                "-n",
                landing::NAMESPACE,
                file,
            ],
            folder,
            Class::Sign,
        ),
        Err(why) => Step::manual(why.clone()),
    }
}

/// A plan entry's state (tiers note §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryState {
    Done,
    Closed,
    Taken,
    Open,
    Unknown,
}

impl EntryState {
    fn name(self) -> &'static str {
        match self {
            EntryState::Done => "done",
            EntryState::Closed => "closed",
            EntryState::Taken => "taken",
            EntryState::Open => "open",
            EntryState::Unknown => "unknown",
        }
    }

    /// Nothing is left for the plan to land: done here, or done another way (D14).
    fn settled(self) -> bool {
        matches!(self, EntryState::Done | EntryState::Closed | EntryState::Taken)
    }
}

/// What git says of an entry: its state, or (a merge whose head is not on its base) the pull request whose state
/// the forge's open pull requests decide.
#[derive(Debug, Clone)]
enum Read {
    State(EntryState),
    Pull { repo: String, pr: u64 },
}

/// Git's half of one plan's entries: each entry as the lander renders it, and what git says of it.
#[derive(Debug, Clone)]
pub struct Settling {
    id: String,
    /// When the plan was written: a pull request missing from a list older than this may have been opened since.
    written: Option<SystemTime>,
    entries: Vec<(String, Read)>,
}

impl Settling {
    /// Each entry's state, with the forge's open pull requests. A pull request missing from its repository's list
    /// is `closed` only when the list was read after the plan was written; from an older list (the cache, a failed
    /// refresh) it is `unknown`.
    fn states(&self, open: &OpenPulls) -> Vec<(String, EntryState)> {
        self.entries
            .iter()
            .map(|(text, read)| {
                let state = match read {
                    Read::State(s) => *s,
                    Read::Pull { repo, pr } => match open.get(repo) {
                        Some(list) if list.pulls.iter().any(|(_, n)| n == pr) => EntryState::Open,
                        Some(list) if self.written.is_some_and(|w| list.observed_at > w) => {
                            EntryState::Closed
                        }
                        // Unknown, or read before the plan was written.
                        _ => EntryState::Unknown,
                    },
                };
                (text.clone(), state)
            })
            .collect()
    }
}

/// Git's half of the entries of every plan not already landed in full (those have no item).
pub fn read_entries(ctx: &Context, setup: &Setup, plans: &[Plan]) -> Vec<Settling> {
    let checkouts: BTreeMap<String, &crate::discover::Repo> = setup
        .repos
        .iter()
        .rev()
        .map(|r| (repo_identity(ctx, r), r))
        .collect();
    let open: Vec<&Plan> = plans.iter().filter(|p| !p.complete()).collect();
    crate::parallel::map(&open, |plan| Settling {
        id: plan.id.clone(),
        written: plan.written,
        entries: plan
            .entries
            .iter()
            .map(|e| (e.text.clone(), read_entry(e, checkouts.get(&e.repo).copied())))
            .collect(),
    })
}

fn read_entry(entry: &Entry, repo: Option<&crate::discover::Repo>) -> Read {
    let unknown = Read::State(EntryState::Unknown);
    let Some(repo) = repo else {
        return unknown;
    };
    let dir = &repo.path;
    match entry.kind.as_str() {
        "merge" => {
            // Only a well-formed entry has `merge` (a pull request number, a full head SHA): nothing else reaches
            // git as a revision.
            let (Some(merge), Some(remote)) = (&entry.merge, repo.primary_remote()) else {
                return unknown;
            };
            let base = format!("refs/remotes/{}/{}", remote.name, merge.base);
            if !matches!(crate::git::rev_parse(dir, &base), Ok(Some(_))) {
                return unknown;
            }
            // A head this checkout does not have is not done: the forge's pull requests decide.
            match crate::git::is_ancestor(dir, &merge.head, &base) {
                Ok(true) => Read::State(EntryState::Done),
                Ok(false) => Read::Pull {
                    repo: entry.repo.clone(),
                    pr: merge.pr,
                },
                Err(_) => unknown,
            }
        }
        "tag" => {
            let Some((tag, sha)) = entry.tags.as_ref().filter(|(tag, sha)| well_formed_tag(tag, sha)) else {
                return unknown;
            };
            Read::State(match crate::git::tag(dir, tag) {
                Err(_) => EntryState::Unknown,
                Ok(None) => EntryState::Open,
                Ok(Some(t)) if t.signed && t.commit.starts_with(&sha.to_ascii_lowercase()) => {
                    EntryState::Done
                }
                Ok(Some(_)) => EntryState::Taken,
            })
        }
        _ => unknown,
    }
}

/// A tag entry grove can read: a tag name, and a commit of at least 7 hex digits.
fn well_formed_tag(tag: &str, sha: &str) -> bool {
    !tag.is_empty()
        && tag != "?"
        && !tag.starts_with('-')
        && (7..=40).contains(&sha.len())
        && sha.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The forge's half (§4): drop the items of plans whose every entry is settled, and give the rest the `settled`
/// fact, each entry and its state in the plan's order. `rev` does not change: a state change is not new until it
/// ends the item. Returns the ids of the plans that ended, so they hold no release (`release::unheld`).
pub fn settle(
    ctx: &Context,
    drafts: &mut Vec<Draft>,
    settling: &[Settling],
    open: &OpenPulls,
) -> std::collections::BTreeSet<String> {
    let mut ended = std::collections::BTreeSet::new();
    drafts.retain_mut(|draft| {
        let Some(plan) = settling.iter().find(|s| s.id == draft.id) else {
            return true;
        };
        let states = plan.states(open);
        if !states.is_empty() && states.iter().all(|(_, s)| s.settled()) {
            ended.insert(plan.id.clone());
            return false;
        }
        let value: Vec<serde_json::Value> = states
            .iter()
            .map(|(entry, state)| json!({ "entry": entry, "state": state.name() }))
            .collect();
        draft.facts.insert(
            "settled".into(),
            Draft::fact(value, "git and forge facts", ctx.now),
        );
        true
    });
    ended
}
