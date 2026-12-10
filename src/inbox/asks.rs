//! Asks as items (`docs/concepts/reserved-steps.md` §3.3, §3.4): one `ask` item per open ask in grove's state.
//!
//! This producer, not the agent, assigns each step's class: `max(declared, push)`, so an ask's step always needs a
//! fresh `y` on a terminal, one invocation at a time. It reads the declared class as a fact and never parses the
//! command line. It resolves each step's `argv[0]` to an absolute path once, here, so the argv `grove do` shows is
//! the argv it runs; a program not on `PATH` is shown and does not run.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{Draft, Item};
use crate::asks::{self, Ask, EndsWhen};
use crate::commands::Setup;
use crate::context::Context;
use crate::sources::State;
use crate::step::Step;

pub const KIND: &str = "ask";
pub const SOURCE: &str = "grove ask add";
const ENDS_WHEN: &str = "its ends_when holds, it expires, or it is withdrawn or declined (grove ask rm)";

/// The open asks' drafts, after closing those that ended. `others` are the inbox's other items, and `ended` says
/// whether an item that is not among them ended (its source read fine).
pub fn items(
    ctx: &Context,
    setup: &Setup,
    others: &[Item],
    source_ok: &dyn Fn(&str) -> bool,
) -> (Vec<Draft>, State) {
    let ended = |id: &str| {
        if others.iter().any(|i| i.id == id) {
            Some(false)
        } else if source_ok(id) {
            Some(true)
        } else {
            None
        }
    };
    let write = std::env::var_os("POT_POLICY").is_none();
    let production = asks::production(setup);
    let settled = match asks::settle(ctx, &production, &ended, write) {
        Ok(settled) => settled,
        Err(e) => return (Vec::new(), State::Failed(e.message)),
    };
    let path = std::env::var_os("PATH").unwrap_or_default();
    let drafts = settled
        .open
        .iter()
        .map(|ask| draft(ctx, ask, &production, &path))
        .collect();
    let state = if settled.refused.is_empty() {
        State::Ok
    } else {
        let refused: Vec<String> = settled.refused.iter().map(asks::Refused::display).collect();
        State::Failed(refused.join("; "))
    };
    (drafts, state)
}

fn draft(ctx: &Context, ask: &Ask, production: &[(String, PathBuf)], path: &std::ffi::OsStr) -> Draft {
    let mut blocked = None;
    let mut next = Vec::new();
    for (n, step) in ask.steps.iter().enumerate() {
        let mut argv = step.argv.clone();
        match resolve(&argv[0], &step.cwd, path) {
            Some(program) => argv[0] = program.display().to_string(),
            None => {
                blocked
                    .get_or_insert_with(|| format!("step {}: {} is not on PATH here", n + 1, step.argv[0]));
            }
        }
        if !step.cwd.is_dir() {
            blocked.get_or_insert_with(|| {
                format!("step {}: {} is not a directory here", n + 1, ctx.tilde(&step.cwd))
            });
        }
        if let Some(name) = asks::in_production(&step.cwd, production) {
            blocked.get_or_insert_with(|| {
                format!(
                    "step {}: {name} is production on {}: observed only",
                    n + 1,
                    ctx.host
                )
            });
        }
        next.push(Step::run(argv, &step.cwd, step.class.max(asks::FLOOR)));
    }
    let mut facts = BTreeMap::new();
    let value = json!({
        "slug": ask.slug,
        "title": ask.title,
        "why": ask.why,
        "requested_by": ask.requested_by,
        "filed": ask.filed,
        "ends_when": ask.ends_when,
        "expires": ask.expires,
        "declared": ask.steps.iter().map(|s| s.class).collect::<Vec<_>>(),
    });
    facts.insert("ask".to_string(), Draft::fact(value, SOURCE, ctx.now));
    Draft {
        host: None,
        kind: KIND,
        group: "asks",
        id: ask
            .id
            .strip_prefix(&format!("ask:{}:", ctx.host))
            .unwrap_or(&ask.id)
            .to_string(),
        title: ask.title.clone(),
        repo: None,
        at: Some(ask.filed.at.clone()),
        facts,
        rev: ask.rev_value(),
        next,
        verb: None,
        also: Vec::new(),
        signer: None,
        blocked,
        signs: None,
        ends_when: ENDS_WHEN,
    }
}

/// `program` as an absolute path: itself when absolute, joined to `cwd` when it has a slash, else the first
/// executable file of that name in `PATH`'s absolute directories. `None` when there is none.
fn resolve(program: &str, cwd: &Path, path: &std::ffi::OsStr) -> Option<PathBuf> {
    if program.contains('/') {
        let p = Path::new(program);
        let p = if p.is_absolute() {
            p.to_path_buf()
        } else {
            cwd.join(p)
        };
        return executable(&p).then_some(p);
    }
    std::env::split_paths(path)
        .filter(|d| d.is_absolute())
        .map(|d| d.join(program))
        .find(|p| executable(p))
}

fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// What `grove do` and the dashboard's dialog show of an ask before anything runs: its title and why quoted as
/// the agent's words, the agent's claim beside what grove observed, and each step's argv one argument per line, as
/// it will run.
pub fn shown(item: &Item) -> Vec<String> {
    use crate::asks::{ascii, quoted};
    use crate::step::{has_non_ascii, quote_literal};
    let Some(ask) = item.facts.get("ask").and_then(|f| f.value.as_ref().ok()) else {
        return Vec::new();
    };
    // Every string below is the agent's or read from a file: each is shown through `ascii`, `quoted` or
    // `quote_literal`, never raw, so none can hide or rewrite the lines around it or the question after them.
    let text = |v: &Value| v.as_str().map_or_else(|| "?".to_string(), ascii);
    let mut lines = vec![
        "  the agent's words, not grove's:".to_string(),
        format!("    title  {}", quoted(ask["title"].as_str().unwrap_or_default())),
        format!("    why    {}", quoted(ask["why"].as_str().unwrap_or_default())),
    ];
    let claim: Vec<String> = ask["requested_by"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, v)| format!("{}={}", ascii(k), quoted(v.as_str().unwrap_or_default())))
        .collect();
    lines.push(format!("    requested by (a claim)  {}", claim.join(" ")));
    let filed = &ask["filed"];
    let set = |key: &str| {
        if filed[key] == Value::Bool(true) {
            "set"
        } else {
            "not set"
        }
    };
    lines.push(format!(
        "  grove observed: filed {} by {}, CLAUDECODE {}, REX_BLOCK {}",
        text(&filed["at"]),
        text(&filed["user"]),
        set("claudecode"),
        set("rex_block"),
    ));
    let ends = match serde_json::from_value::<EndsWhen>(ask["ends_when"].clone()) {
        Ok(EndsWhen::Ran(_)) => "when it has run with every step exiting 0".to_string(),
        Ok(EndsWhen::Item(id)) => format!("when item {} ends", ascii(&id)),
        Ok(EndsWhen::File(path)) => format!("when {} exists", quote_literal(&path.display().to_string())),
        Err(_) => "?".to_string(),
    };
    lines.push(format!("  ends {ends}; expires {}", text(&ask["expires"])));
    let declared = ask["declared"].as_array();
    for (n, step) in item.next.iter().enumerate() {
        let Step::Run { argv, cwd, class } = step else {
            continue;
        };
        let was = declared
            .and_then(|d| d.get(n))
            .and_then(Value::as_str)
            .filter(|d| *d != class.name())
            .map(|d| format!(" (declared {})", ascii(d)))
            .unwrap_or_default();
        let cwd = cwd.display().to_string();
        lines.push(format!(
            "  {}  in {}, class {}{was}:",
            n + 1,
            quote_literal(&cwd),
            class.name()
        ));
        if has_non_ascii(&cwd) || argv.iter().any(|w| has_non_ascii(w)) {
            lines.push("     (non-ASCII characters in this step, shown escaped as \\uXXXX)".to_string());
        }
        for word in argv {
            lines.push(format!("      {}", quote_literal(word)));
        }
    }
    lines
}

/// The question an ask's `y` answers: host, class, and each step's cwd and argv as `shown` writes them.
pub fn question(item: &Item) -> String {
    let steps: Vec<String> = item
        .next
        .iter()
        .filter_map(|step| match step {
            Step::Run { argv, cwd, .. } => Some(format!(
                "in {}: {}",
                crate::step::quote_literal(&cwd.display().to_string()),
                argv.iter()
                    .map(|w| crate::step::quote_literal(w))
                    .collect::<Vec<_>>()
                    .join(" ")
            )),
            Step::Manual { .. } => None,
        })
        .collect();
    format!(
        "run {} on {}: {}?",
        item.class.name(),
        crate::asks::ascii(&item.where_),
        steps.join("; ")
    )
}
