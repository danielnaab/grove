//! Items from pins: `pin.behind` per repository pin behind its provider's latest release, or off release, read as
//! `grove rollout` reads them (status/1 from tuteur, and `flake.lock` at HEAD). A host pins what its config
//! repository pins, so a host owes a switch (`host.step`), not a pin item. No tuteur on `PATH` leaves only flake inputs; a tuteur that fails makes it `failed`.

use std::collections::BTreeMap;
use std::fmt::Write;

use serde_json::{Value, json};

use super::{Alt, Draft, Item, repo_identity};
use crate::commands::Setup;
use crate::context::Context;
use crate::error::Result;
use crate::estate::{self, Estate, PinState};
use crate::sources::State;
use crate::step::{Class, Step};

pub fn items(ctx: &Context, setup: &Setup) -> Result<(Vec<Draft>, State)> {
    let estate = Estate::load(&setup.config, &setup.repos)?;
    let (found, mut tuteur, partial) = estate::repo_pins(ctx, &setup.repos, &estate);
    if partial && tuteur == State::Ok {
        tuteur = State::Failed("a flake.lock could not be read".into());
    }
    let drafts = found
        .into_iter()
        .filter(|f| f.state != PinState::Current)
        .map(|f| {
            let provider = &estate.providers[f.provider];
            let repo = &setup.repos[f.consumer];
            let pin = f
                .pin
                .tag
                .clone()
                .or_else(|| f.pin.commit.as_ref().map(|c| c[..c.len().min(7)].to_string()))
                .unwrap_or_else(|| "?".into());
            let title = match f.state {
                PinState::OffRelease => format!(
                    "{}: {} at {pin}, off release (latest {})",
                    repo.name, f.pin.via, provider.latest.tag
                ),
                _ => format!(
                    "{}: {} {pin}, latest {}",
                    repo.name, f.pin.via, provider.latest.tag
                ),
            };
            let mut facts = BTreeMap::new();
            facts.insert(
                "pin".into(),
                Draft::fact(&f.pin, &f.source, f.observed_at),
            );
            facts.insert(
                "latest".into(),
                Draft::fact(
                    json!({ "provider": provider.name, "tag": provider.latest.tag, "commit": provider.latest.commit }),
                    "git tags",
                    ctx.now,
                ),
            );
            facts.insert("state".into(), Draft::fact(f.state, "grove", ctx.now));
            Draft {
                host: None,
                kind: "pin.behind",
                group: "repos",
                id: format!("{}:{}", repo.path.display(), f.pin.via),
                title,
                repo: Some(repo_identity(ctx, repo)),
                at: None,
                rev: json!({ "tag": f.pin.tag, "commit": f.pin.commit, "latest": provider.latest.tag }),
                facts,
                next: provider.steps(&f.pin, &repo.path),
                // tuteur's view of the checkout's pins, when tuteur is what upgrades this one.
                verb: None,
                also: if matches!(f.pin.how, crate::pins::Via::Pattern(_) | crate::pins::Via::Tuteur) {
                    vec![Alt::new(
                        "status",
                        "Pin status",
                        vec![Step::run(
                            ["tuteur", "status", "-C", &repo.path.display().to_string()],
                            &repo.path,
                            Class::Read,
                        )],
                    )]
                } else {
                    Vec::new()
                },
                blocked: setup.groups.is_production(f.consumer).then(|| {
                    format!("{} is production on {}: observed only", repo.name, ctx.host)
                }),
                signs: None,
                signer: None,
                ends_when: "the pin is at the latest release",
            }
        })
        .collect();
    Ok((drafts, tuteur))
}

/// Fold each repository's pins that tuteur's upgrade moves to a newer release under its open upgrade pull request
/// (a `forge.pr` whose head is tuteur's `patterns/upgrade`; another bot's, from `[inbox] upgrade_branches`, folds
/// none: the pins are tuteur's to move), so they are listed and counted there, not as housekeeping of
/// their own (Daniel, 2026-12-16; tiers note §2.4). Those are its pattern pins (`pattern NAME`) and tuteur's own
/// (`tuteur`) that are `behind` and pinned at a tag: `tuteur upgrade` moves a tagged pin to a newer tag, and leaves
/// a pattern pinned at a bare commit alone; a pin off release is at no release to move on from. Flake inputs (`flake
/// input NAME`) do not fold: the inputs tuteur moves are its own, which is the `tuteur` pin, and inputs that follow
/// a branch (pot), which it moves to the branch's newest signed commit, not to the release grove compares with.
/// Which pins the branch actually moves is not read, so a pin the upgrade held back (a breaking version) folds too.
/// The pull request gains a `pins` fact (`[{ id, title }]`) and says so in its sentence; each pin gets
/// `folded_into`, the pull request's id. Pins already folded stay as they are.
pub fn fold(items: &mut [Item]) {
    let mut upgrades: BTreeMap<String, usize> = BTreeMap::new();
    for (i, item) in items.iter().enumerate() {
        let upgrade = item.kind == "forge.pr"
            && item
                .facts
                .get("pull")
                .and_then(|f| f.value.as_ref().ok())
                .is_some_and(|p| p["upgrade"] == true && p["head"] == crate::forge::read::UPGRADE_BRANCH);
        if let (true, Some(repo)) = (upgrade, &item.repo) {
            // tuteur pushes one branch per repository, so one pull request; the first read, if ever more.
            upgrades.entry(repo.clone()).or_insert(i);
        }
    }
    let mut folded: BTreeMap<usize, Vec<Value>> = BTreeMap::new();
    for item in items.iter_mut() {
        let value = |name: &str| item.facts.get(name).and_then(|f| f.value.as_ref().ok());
        let moves = value("state").is_some_and(|s| s == "behind")
            && value("pin").is_some_and(|p| {
                p["tag"].is_string()
                    && p["via"]
                        .as_str()
                        .is_some_and(|via| via == "tuteur" || via.starts_with("pattern "))
            });
        if item.kind != "pin.behind" || !moves || item.folded_into.is_some() {
            continue;
        }
        let Some(&pull) = item.repo.as_ref().and_then(|r| upgrades.get(r)) else {
            continue;
        };
        folded
            .entry(pull)
            .or_default()
            .push(json!({ "id": item.id, "title": item.title }));
    }
    for (pull, pins) in folded {
        let id = items[pull].id.clone();
        for pin in &pins {
            if let Some(item) = items.iter_mut().find(|i| i.id == pin["id"]) {
                item.folded_into = Some(id.clone());
            }
        }
        let item = &mut items[pull];
        let observed_at = item.facts["pull"].observed_at;
        let n = pins.len();
        let _ = write!(
            item.sentence,
            " {} in this repository {} folded under it: tuteur's upgrade moves {}, unless it held one back.",
            if n == 1 {
                "1 pin behind".to_string()
            } else {
                format!("{n} pins behind")
            },
            if n == 1 { "is" } else { "are" },
            if n == 1 { "it" } else { "them" },
        );
        item.facts
            .insert("pins".into(), Draft::fact(pins, "grove", observed_at));
    }
}
