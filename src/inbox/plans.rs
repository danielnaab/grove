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

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::json;

use super::{Draft, Signs, time};
use crate::commands::Setup;
use crate::context::Context;
use crate::sources::State;
use crate::sources::landing::{self, Plan};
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
            "a new plan replaces it (only an agent writes plans)",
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
            "a signature ID.md.sig is beside the plan",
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
            "the lander's outcome says every entry landed",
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
