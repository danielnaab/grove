//! The estate's providers: every repository with a signed release tag, its latest release, and the URLs that
//! name it. A pin is matched with a provider by URL identity (`forge::identity`): any remote of the provider's
//! checkout, or an `aliases` entry. grove never guesses an identity from a name.
//!
//! A release is a tag `vMAJOR.MINOR.PATCH` with a signature, read from the checkout's local tags. The latest is
//! the highest. Whose signature it is, is the provider tool's to verify (`tuteur release verify`, later).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;

use crate::config::Config;
use crate::context::Context;
use crate::discover::Repo;
use crate::error::Result;
use crate::fact::Fact;
use crate::forge;
use crate::git::{self, Tag};
use crate::parallel;
use crate::pins::{self, Pin, Via};
use crate::sources::{Sources, State};
use crate::step::{Class, Step};

#[derive(Debug, Clone, Serialize)]
pub struct Release {
    pub tag: String,
    pub commit: String,
}

#[derive(Debug)]
pub struct Provider {
    /// Index into the discovered repositories.
    pub repo: usize,
    pub name: String,
    pub path: PathBuf,
    pub latest: Release,
    /// Signed releases, by version.
    releases: Vec<((u64, u64, u64), Tag)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PinState {
    Current,
    Behind,
    OffRelease,
}

impl PinState {
    pub fn display(self) -> &'static str {
        match self {
            PinState::Current => "current",
            PinState::Behind => "behind",
            PinState::OffRelease => "off release",
        }
    }
}

impl Provider {
    /// A pin's state against this provider's latest release.
    pub fn state(&self, pin: &Pin) -> PinState {
        if pin.commit.as_deref() == Some(self.latest.commit.as_str())
            || (pin.commit.is_none() && pin.tag.as_deref() == Some(self.latest.tag.as_str()))
        {
            return PinState::Current;
        }
        let release = self.releases.iter().find(|(_, t)| match (&pin.tag, &pin.commit) {
            (Some(tag), Some(commit)) => t.name == *tag && t.commit == *commit,
            (Some(tag), None) => t.name == *tag,
            (None, Some(commit)) => t.commit == *commit,
            (None, None) => false,
        });
        match release {
            Some(_) => PinState::Behind,
            None => PinState::OffRelease,
        }
    }

    /// The command that moves a repository's pin to the latest release (`path` is the consumer's checkout), as
    /// one line: the steps of `steps`, shown.
    pub fn next(&self, pin: &Pin, path: &Path) -> Option<String> {
        let steps = self.steps(pin, path);
        let shown: Vec<String> = steps
            .iter()
            .map(|s| s.display(|p| p.display().to_string()))
            .collect();
        (!shown.is_empty()).then(|| shown.join(" && "))
    }

    /// The steps that move a repository's pin to the latest release. A flake input whose URL names its tag needs
    /// an edit first, which is a person's (manual).
    pub fn steps(&self, pin: &Pin, path: &Path) -> Vec<Step> {
        let dir = path.display().to_string();
        let tag = &self.latest.tag;
        match &pin.how {
            Via::Pattern(name) => vec![Step::run(
                ["tuteur", "upgrade", "-C", &dir, &format!("{name}@{tag}")],
                path,
                Class::Local,
            )],
            Via::Tuteur => vec![Step::run(["tuteur", "upgrade", "-C", &dir], path, Class::Local)],
            Via::Flake(name, true) => vec![Step::manual(format!(
                "set inputs.{name}.url to ref=refs/tags/{tag} in {dir}/flake.nix, then: \
                 nix flake update {name} --flake {dir}"
            ))],
            Via::Flake(name, false) => vec![Step::run(
                ["nix", "flake", "update", name, "--flake", &dir],
                path,
                Class::Local,
            )],
            Via::Report => Vec::new(),
        }
    }
}

/// One repository's pin of a provider grove has a checkout of.
pub struct RepoPin {
    /// The provider's index in `Estate::providers`.
    pub provider: usize,
    /// The consumer, an index into the discovered repositories.
    pub consumer: usize,
    pub pin: Pin,
    pub state: PinState,
    /// Where the pin was read: the pins tool (`tuteur`, `graft`) or `flake.lock`.
    pub source: String,
    pub observed_at: SystemTime,
}

/// Every repository's pins of the estate's providers: status/1 and flake.lock at HEAD, for each main checkout, in
/// repository order. Also the pins tool's state, and whether any source failed.
pub fn repo_pins(ctx: &Context, repos: &[Repo], estate: &Estate) -> (Vec<RepoPin>, State, bool) {
    let sources = Sources::pins_only();
    let read = parallel::map(repos, |repo| {
        let status = sources.pinned(ctx, &repo.path);
        let flake = match git::show(&repo.path, "HEAD", "flake.lock") {
            Ok(Some(text)) => pins::from_flake_lock(&text),
            Ok(None) => Ok(Vec::new()),
            Err(e) => Err(e.message),
        };
        (status, flake)
    });
    let tuteur = sources.tuteur_state(read.iter().map(|(status, _)| status));
    let mut partial = matches!(tuteur, State::Failed(_));

    let mut found = Vec::new();
    for (i, (status, flake)) in read.iter().enumerate() {
        let flake_fact = match flake {
            Ok(pins) => Fact::known(pins.clone(), "flake.lock", ctx.now),
            Err(reason) => {
                partial = true;
                Fact::unknown(reason.clone(), "flake.lock", ctx.now)
            }
        };
        let mut seen: Vec<(usize, Option<String>)> = Vec::new();
        for fact in [status, &flake_fact] {
            for pin in fact.get().into_iter().flatten() {
                let Some(p) = estate.index_of(&pin.url) else {
                    continue;
                };
                let provider = &estate.providers[p];
                if provider.repo == i {
                    continue; // a provider's pin of itself
                }
                let key = (provider.repo, pin.commit.clone());
                if seen.contains(&key) {
                    continue; // the same pin twice (tuteur's own pin is also a flake input)
                }
                seen.push(key);
                found.push(RepoPin {
                    provider: p,
                    consumer: i,
                    pin: pin.clone(),
                    state: provider.state(pin),
                    source: fact.source.clone(),
                    observed_at: fact.observed_at,
                });
            }
        }
    }
    (found, tuteur, partial)
}

pub struct Estate {
    pub providers: Vec<Provider>,
    by_identity: BTreeMap<String, usize>,
}

impl Estate {
    /// Read every repository's release tags, in parallel.
    pub fn load(config: &Config, repos: &[Repo]) -> Result<Estate> {
        let tags = parallel::map(repos, |repo| git::tags(&repo.path));
        let mut providers = Vec::new();
        let mut by_identity = BTreeMap::new();
        for (i, (repo, tags)) in repos.iter().zip(tags).enumerate() {
            let mut releases: Vec<_> = tags?
                .into_iter()
                .filter(|t| t.signed)
                .filter_map(|t| Some((pins::version(&t.name)?, t)))
                .collect();
            releases.sort_by_key(|(v, _)| *v);
            let Some((_, latest)) = releases.last() else {
                continue;
            };
            let latest = Release {
                tag: latest.name.clone(),
                commit: latest.commit.clone(),
            };
            let aliases = config
                .aliases
                .iter()
                .filter(|a| a.name == repo.name || repo.forge.as_ref().is_some_and(|f| f.slug == a.name))
                .flat_map(|a| a.addresses.iter());
            let index = providers.len();
            for url in repo.remotes.iter().map(|r| &r.url).chain(aliases) {
                if let Some(id) = forge::identity(url) {
                    by_identity.entry(id).or_insert(index);
                }
            }
            providers.push(Provider {
                repo: i,
                name: repo.name.clone(),
                path: repo.path.clone(),
                latest,
                releases,
            });
        }
        Ok(Estate {
            providers,
            by_identity,
        })
    }

    /// The provider a pin's URL names, if grove has a checkout of it.
    pub fn provider_of(&self, url: &str) -> Option<&Provider> {
        self.index_of(url).map(|i| &self.providers[i])
    }

    /// The index in `providers` of the provider a pin's URL names.
    pub fn index_of(&self, url: &str) -> Option<usize> {
        let id = forge::identity(url)?;
        self.by_identity.get(&id).copied()
    }

    /// The provider whose repository is `repo` (an index into the discovered repositories).
    pub fn provider_for_repo(&self, repo: usize) -> Option<&Provider> {
        self.providers.iter().find(|p| p.repo == repo)
    }
}
