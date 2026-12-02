//! Items from hosts: `host.step` per host and config repository that owes a switch (its activated commit is not
//! the config repository's `HEAD` here), and `host.report` per other host whose report is not verified or is
//! older than two days.
//!
//! This host's activated commits come from `~/.config/grove/activated/REPO`; other hosts' from their verified
//! reports (`grove here --report`), as `grove rollout` reads them. A pull or a bump of a config repository is not a
//! host item: its checkout already gives `git.behind` and `pin.behind` for the same facts, and one fact makes one
//! item. A switch runs `hosts.HOST.after` as `sh -c` (class `host`); another host's is shown, never run here.
//!
//! A report that cannot be read at all, or this host's activated commit that cannot be read, makes the source
//! `failed` (exit 3): the inbox may be missing a switch.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use serde_json::json;

use super::{Draft, repo_identity, time};
use crate::commands::Setup;
use crate::context::Context;
use crate::discover::Repo;
use crate::git;
use crate::hosts::{self, Host};
use crate::output;
use crate::sources::State;
use crate::step::{Class, Step};

/// A report older than this is an item: the host may have moved since.
const STALE: Duration = Duration::from_secs(2 * 24 * 3600);

pub fn items(ctx: &Context, setup: &Setup, reports: &[Host]) -> (Vec<Draft>, State) {
    let mut drafts = Vec::new();
    let mut state = State::Ok;
    let mut fail = |reason: String| {
        if state == State::Ok {
            state = State::Failed(reason);
        }
    };

    for local in hosts::local(ctx, &setup.config, &setup.repos) {
        let name = &local.after.repo;
        let Some(repo) = local.repo else {
            fail(format!("{}: grove found no repository {name}", ctx.host));
            continue;
        };
        match local.activated.get() {
            Some(activated) => {
                let blocked = setup
                    .repos
                    .iter()
                    .position(|r| r.path == repo.path)
                    .filter(|i| setup.groups.is_production(*i))
                    .map(|_| format!("{} is production on {}: observed only", repo.name, ctx.host));
                let switch = Switch {
                    host: &ctx.host,
                    repo,
                    name,
                    command: &local.after.command,
                    activated,
                    source: &local.activated.source,
                    observed_at: local.activated.observed_at,
                };
                drafts.extend(switch.draft(ctx, None, blocked));
            }
            None => fail(format!(
                "{}: {}",
                ctx.host,
                local.activated.value.as_ref().err().map_or("", String::as_str)
            )),
        }
    }

    for host in reports {
        if host.unreadable {
            fail(format!(
                "host {}: {}",
                host.name,
                host.configs.value.as_ref().err().map_or("", String::as_str)
            ));
            continue;
        }
        drafts.extend(report_item(ctx, host));
        let Some(configs) = host.configs.get() else {
            continue;
        };
        for config in configs {
            let Some(after) = setup
                .config
                .after_on(&host.name)
                .into_iter()
                .find(|a| a.repo == config.repo)
            else {
                continue;
            };
            let (Some(repo), Some(activated)) = (
                hosts::find_repo(ctx, &setup.repos, &config.repo),
                config.activated.as_ref(),
            ) else {
                continue;
            };
            let switch = Switch {
                host: &host.name,
                repo,
                name: &config.repo,
                command: &after.command,
                activated,
                source: &host.configs.source,
                observed_at: host.configs.observed_at,
            };
            drafts.extend(switch.draft(ctx, Some(host.name.clone()), None));
        }
    }
    (drafts, state)
}

/// One host's config repository and the commit it activated.
struct Switch<'a> {
    host: &'a str,
    repo: &'a Repo,
    /// The repository as `hosts.HOST.after` names it.
    name: &'a str,
    command: &'a str,
    activated: &'a str,
    source: &'a str,
    observed_at: SystemTime,
}

impl Switch<'_> {
    /// A `host.step` switch, when the activated commit is not the config repository's `HEAD` here.
    fn draft(&self, ctx: &Context, host: Option<String>, blocked: Option<String>) -> Option<Draft> {
        let head = git::commit(&self.repo.path, "HEAD").ok().flatten()?;
        if head.sha == self.activated {
            return None;
        }
        let short = |c: &str| c[..c.len().min(7)].to_string();
        let mut facts = BTreeMap::new();
        facts.insert(
            "activated".into(),
            Draft::fact(self.activated, self.source, self.observed_at),
        );
        facts.insert("head".into(), Draft::fact(&head.sha, "git", ctx.now));
        facts.insert("command".into(), Draft::fact(self.command, "grove.toml", ctx.now));
        // This host dates the switch from the commit it owes; another host from its report.
        let at = if host.is_some() {
            time(self.observed_at)
        } else {
            time(head.time)
        };
        Some(Draft {
            kind: "host.step",
            group: "hosts",
            host,
            id: format!("switch:{}", self.name),
            title: format!(
                "{}: switch {}, activated {}, HEAD {}",
                self.host,
                self.name,
                short(self.activated),
                short(&head.sha)
            ),
            repo: Some(repo_identity(ctx, self.repo)),
            at: Some(at),
            rev: json!({ "activated": self.activated, "head": head.sha }),
            facts,
            next: vec![Step::run(
                ["sh", "-c", self.command],
                &self.repo.path,
                Class::Host,
            )],
            verb: None,
            also: Vec::new(),
            blocked,
            signs: None,
            signer: None,
            ends_when: "the host activated HEAD",
        })
    }
}

/// A `host.report` for a report that is not verified, or older than two days.
fn report_item(ctx: &Context, host: &Host) -> Option<Draft> {
    let at = host.configs.observed_at;
    let day = output::timestamp(at)[..10].to_string();
    let (title, problem) = match &host.configs.value {
        Err(reason) => (format!("{}: report not verified", host.name), reason.clone()),
        Ok(_) if ctx.now.duration_since(at).unwrap_or_default() > STALE => (
            format!("{}: report from {day}, older than 2 days", host.name),
            "stale".to_string(),
        ),
        Ok(_) => return None,
    };
    let mut facts = BTreeMap::new();
    facts.insert(
        "report".into(),
        Draft::fact(
            json!({ "made": output::timestamp(at), "verified": host.configs.value.is_ok(), "problem": problem }),
            "report",
            ctx.now,
        ),
    );
    Some(Draft {
        kind: "host.report",
        group: "hosts",
        host: Some(host.name.clone()),
        id: String::new(),
        title,
        repo: None,
        at: Some(time(at)),
        rev: json!({ "day": day, "problem": problem }),
        facts,
        next: vec![Step::manual(format!(
            "on {}: grove here --report, signed and copied here (see the setup guide)",
            host.name
        ))],
        verb: None,
        also: Vec::new(),
        blocked: None,
        signs: None,
        signer: None,
        ends_when: "a verified report from the last 2 days",
    })
}
