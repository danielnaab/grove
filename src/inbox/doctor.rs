//! Items from pot doctor (doctor/1): `pot.doctor` per host and row `pot doctor` marks. This host's comes from
//! `pot doctor --json`; another host's from its verified report, which carries the marked rows (grove 0.4.0; an
//! older report says only that a row is marked, which is one item).
//!
//! Every step is manual: pot's `fix` is text for a person, not argv grove can run. A mark that depends on the shell
//! that ran `pot doctor` (a binding with no file, such as an ssh agent's `SSH_AUTH_SOCK`) says so in its title and
//! asks for a check in the person's own shell: grove's environment may lack what theirs has (pot review finding 16).

use std::collections::BTreeMap;

use serde_json::json;

use super::{Draft, time};
use crate::context::Context;
use crate::hosts::Host;
use crate::sources::{self, HostPot, Mark, State};
use crate::step::Step;

pub fn items(ctx: &Context, reports: &[Host]) -> (Vec<Draft>, State) {
    let (here, state) = sources::doctor(ctx);
    let mut all = drafts(ctx, &ctx.host, &here, None);
    for host in reports {
        if let Some(pot) = &host.pot {
            all.extend(drafts(ctx, &host.name, pot, Some(&host.name)));
        }
    }
    (all, state)
}

/// One draft per marked row of `pot`, on `name` (`host` is `None` for this host).
fn drafts(ctx: &Context, name: &str, pot: &HostPot, host: Option<&String>) -> Vec<Draft> {
    let source = if host.is_some() {
        "report"
    } else {
        "pot doctor --json"
    };
    let at = crate::output::parse_timestamp(&pot.observed_at).unwrap_or(ctx.now);
    let unnamed;
    let marks: &[Mark] = if pot.marks.is_empty() && pot.ok == Some(false) {
        // A report from grove 0.3.0: pot doctor marks a row, and the report does not say which.
        unnamed = [Mark {
            check: "pot doctor".into(),
            text: "a row (this report does not say which)".into(),
            fix: None,
            shell: false,
        }];
        &unnamed
    } else {
        &pot.marks
    };
    marks
        .iter()
        .map(|mark| {
            let on = |text: &str| match &host {
                Some(h) => format!("on {h}: {text}"),
                None => text.to_string(),
            };
            let row = label(&mark.check);
            let (title, next) = if mark.shell {
                (
                    format!("{name}: pot doctor marks {row}, in the shell grove ran it from"),
                    on("run pot doctor in your own shell; if it marks nothing there, dismiss this"),
                )
            } else {
                let next = mark
                    .fix
                    .as_deref()
                    .map_or_else(|| on("pot doctor, and do what it says"), on);
                (format!("{name}: pot doctor marks {row}"), next)
            };
            let mut facts = BTreeMap::new();
            facts.insert(
                "check".into(),
                Draft::fact(
                    json!({ "row": mark.check, "text": mark.text, "fix": mark.fix, "shell": mark.shell }),
                    source,
                    at,
                ),
            );
            Draft {
                host: host.cloned(),
                kind: "pot.doctor",
                group: "hosts",
                id: mark.check.clone(),
                title,
                repo: None,
                at: Some(time(at)),
                rev: json!({ "check": mark.check, "text": mark.text }),
                facts,
                next: vec![Step::manual(next)],
                verb: None,
                also: Vec::new(),
                blocked: None,
                signs: None,
                signer: None,
                ends_when: "pot doctor no longer marks the row",
            }
        })
        .collect()
}

/// A row for a title: `credential api.example` for `bindings/credential/api.example`, `backend container`.
fn label(check: &str) -> String {
    match check.split_once('/') {
        Some(("bindings", rest)) => rest.replacen('/', " ", 1),
        Some(("backends", name)) => format!("backend {name}"),
        _ => check.to_string(),
    }
}
