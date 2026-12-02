//! Items from pins: `pin.behind` per repository pin behind its provider's latest release, or off release, read as
//! `grove rollout` reads them (status/1 from tuteur, and `flake.lock` at HEAD). A host pins what its config
//! repository pins, so a host owes a switch (`host.step`), not a pin item. No tuteur on `PATH` leaves only flake inputs; a tuteur that fails makes it `failed`.

use std::collections::BTreeMap;

use serde_json::json;

use super::{Alt, Draft, repo_identity};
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
