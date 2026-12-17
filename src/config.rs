//! grove.toml: load, validate, explain.
//!
//! - Read `grove/grove.toml` from the committed tree of `~/.workstation` (`git show HEAD:grove/grove.toml`),
//!   never the working tree. `config check --file PATH` reads a draft and says that grove does not use it.
//! - Schema `version = 1`: `[discover] scan` / `ignore` (globs, `~` expanded), `[tags] NAME = [ADDRESS, ...]`,
//!   `[hosts.HOST] production = [ADDRESS, ...]`, `[hosts.HOST.after] ADDRESS = "COMMAND"` (the repositories that
//!   configure HOST and the command that activates each), `[hosts.HOST.runners.NAME] status = "PATH"` (a pot
//!   runner's status file, `pot-runner-status/1`; reserved-steps note §2.4), `[aliases] ADDRESS = [URL, ...]` (other URLs that name
//!   a repository, such as a mirror), `[release] prepare = [ARGV]` (what prepares a release, with `{repo}`, `{path}`
//!   and `{version}` filled in; Decision 3 of the inbox note) and `[release] plans = "DIR"` (where landing plans
//!   live, in a checkout; Decision 5), and `[forges.NAME]` (a forge grove reads, read only: `kind`, `url`, `hosts`,
//!   `owners`, `skip`, `credential`; forge note §5 and §6), and `[theme]` (the dashboard's colors by role: `ROLE`
//!   and `class.CLASS` = a paint, `theme` module; inbox note §15), and `[sources] timeout` (seconds one run of a
//!   tool grove reads may take, default 20), and `[watch] interval` (seconds between `grove watch`'s full reads,
//!   default 300), and `[inbox] upgrade_branches` (other upgrade bots' head branches, beside tuteur's built-in
//!   `patterns/upgrade`; tiers note §2.4). Unknown keys are errors that name the key and its line.
//! - Every value keeps its line, so `config check` can say which file and line set it.
//! - Order: TOML syntax, then the secret scan (`secrets`), then the schema. A secret is reported even inside an
//!   unknown key, and its value is never printed.
//! - No committed grove.toml: use the defaults (`scan = ["~/src/*", "~/src/worktrees/*/*"]`) and say so.

pub(crate) mod secrets;

use std::path::{Path, PathBuf};

use serde_json::json;
use toml::Spanned;
use toml::de::{DeTable, DeValue};

use crate::error::{Error, Result};
use crate::git;
use crate::theme::Theme;

pub const DEFAULT_SCAN: &[&str] = &["~/src/*", "~/src/worktrees/*/*"];
/// `sources.timeout` when grove.toml does not set it.
pub const DEFAULT_TOOL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
/// `watch.interval` when grove.toml does not set it: a full read every 5 minutes (Daniel, 2026-12-08).
pub const DEFAULT_WATCH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(300);
/// The seconds `watch.interval` (and `grove watch --interval`) may be.
pub const WATCH_INTERVAL_RANGE: std::ops::RangeInclusive<u64> = 5..=86_400;
const DERIVED_GROUPS: &[&str] = &["behind", "dirty", "unpushed"];
/// Where grove.toml lives inside the config repository.
pub const REPO_PATH: &str = "grove/grove.toml";
/// What grove fills in `release.prepare`: the repository's identity (`host/owner/name`), its checkout's path, and
/// the version to prepare (`X.Y.Z`).
pub const PLACEHOLDERS: &[&str] = &["{repo}", "{path}", "{version}"];

/// What a forge is: the API grove speaks to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForgeKind {
    Forgejo,
    GitHub,
}

impl ForgeKind {
    pub fn name(self) -> &'static str {
        match self {
            ForgeKind::Forgejo => "forgejo",
            ForgeKind::GitHub => "github",
        }
    }
}

/// `[forges.NAME]`: a forge grove reads, read only (forge note §5).
#[derive(Debug, Clone)]
pub struct ForgeConfig {
    pub name: String,
    pub kind: ForgeKind,
    /// The forge's web URL, without a trailing slash: `https://git.example.org`. Its host names the forge in ids.
    pub url: String,
    /// The URL's host, with its port when it has one: `git.example.org`.
    pub host: String,
    /// Other host names its remotes use (`platform-vm` for SSH on the LAN).
    pub hosts: Vec<String>,
    /// Only repositories of these owners are read.
    pub owners: Vec<String>,
    /// Addresses never read: `@tag`, a name, or `owner/name`.
    pub skip: Vec<String>,
    /// The argv that prints a read credential (no shell; `~` expanded in its words).
    pub credential: Option<Vec<String>>,
}

impl ForgeConfig {
    /// Whether a remote on `host` (as `forge::parse` gives it) is on this forge.
    pub fn serves(&self, host: &str) -> bool {
        host.eq_ignore_ascii_case(&self.host) || self.hosts.iter().any(|h| h.eq_ignore_ascii_case(host))
    }

    /// Whether `owner` is one grove reads on this forge.
    pub fn reads_owner(&self, owner: &str) -> bool {
        self.owners.iter().any(|o| o.eq_ignore_ascii_case(owner))
    }
}

/// Where the config came from.
#[derive(Debug, Clone)]
pub enum Origin {
    /// `grove/grove.toml` at HEAD of the config repository.
    Head {
        repo: PathBuf,
        commit: String,
        working_tree_differs: bool,
    },
    /// A file read as written (`config check --file`).
    File(PathBuf),
    /// Nothing committed: the defaults.
    Defaults,
}

/// One value and the line that set it.
#[derive(Debug, Clone)]
pub struct Entry {
    pub key: String,
    pub value: serde_json::Value,
    pub line: usize,
}

/// A list of addresses under a name (`tags.NAME`, `hosts.HOST.production`) and its line.
#[derive(Debug, Clone)]
pub struct Named {
    pub name: String,
    pub addresses: Vec<String>,
    pub line: usize,
}

/// `hosts.HOST.runners.NAME.status = "PATH"`: a pot runner on HOST (its user, NAME) publishes its status there
/// (`pot-runner-status/1`, homelab's contract).
#[derive(Debug, Clone)]
pub struct Runner {
    pub host: String,
    pub name: String,
    /// The status file, as written (`~` not expanded).
    pub status: String,
    pub line: usize,
}

/// `hosts.HOST.after.ADDRESS = "COMMAND"`: ADDRESS configures HOST, and COMMAND activates it there.
#[derive(Debug, Clone)]
pub struct After {
    pub host: String,
    pub repo: String,
    pub command: String,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub origin: Origin,
    /// The file name used in sources: `grove.toml`, or the `--file` path as given.
    pub label: String,
    pub scan: Vec<String>,
    pub ignore: Vec<String>,
    pub tags: Vec<Named>,
    /// `hosts.HOST.production`, per host.
    pub production: Vec<Named>,
    /// `hosts.HOST.after`, in file order.
    pub after: Vec<After>,
    /// `hosts.HOST.runners.NAME`, in file order.
    pub runners: Vec<Runner>,
    /// `aliases.ADDRESS`: URLs that also name the repository at ADDRESS.
    pub aliases: Vec<Named>,
    /// `release.prepare`: the argv that prepares a release, with placeholders (`PLACEHOLDERS`).
    pub prepare: Option<Vec<String>>,
    /// `release.plans`: the directory landing plans live in, as written (`~` not expanded).
    pub plans: Option<String>,
    /// `forges.NAME`, in file order.
    pub forges: Vec<ForgeConfig>,
    /// `theme`: the dashboard's colors, the defaults with what `[theme]` sets on top.
    pub theme: Theme,
    /// `sources.timeout`: how long one run of a tool grove reads (tuteur, graft, pot) may take.
    pub tool_timeout: std::time::Duration,
    /// `watch.interval`: how long `grove watch` waits between full reads.
    pub watch_interval: std::time::Duration,
    /// `inbox.upgrade_branches`: other upgrade bots' head branches, beside tuteur's built-in one.
    pub upgrade_branches: Vec<String>,
    /// Every value, in file order, for `config check`.
    pub entries: Vec<Entry>,
}

impl Config {
    /// What grove uses: `grove/grove.toml` at HEAD of `~/.workstation`, else the defaults.
    pub fn load(home: &Path) -> Result<Config> {
        let repo = home.join(".workstation");
        let head = if repo.is_dir() {
            git::rev_parse(&repo, "HEAD")?
        } else {
            None
        };
        let text = match &head {
            Some(_) => git::show(&repo, "HEAD", REPO_PATH)?,
            None => None,
        };
        let (Some(commit), Some(text)) = (head, text) else {
            return Ok(Config::defaults(Origin::Defaults));
        };
        let working_tree_differs = git::differs_from_head(&repo, REPO_PATH)?;
        let fix = format!("$EDITOR {}", repo.join(REPO_PATH).display());
        let origin = Origin::Head {
            repo,
            commit,
            working_tree_differs,
        };
        parse(&text, "grove.toml", &fix, origin)
    }

    /// A file as written, for `config check --file`.
    pub fn load_file(path: &Path) -> Result<Config> {
        let label = path.display().to_string();
        let text = std::fs::read_to_string(path)
            .map_err(|e| Error::new(format!("cannot read {label}: {e}")).try_(format!("ls -l {label}")))?;
        parse(
            &text,
            &label,
            &format!("$EDITOR {label}"),
            Origin::File(path.to_path_buf()),
        )
    }

    /// Parse text that must be valid (unit tests).
    #[cfg(test)]
    pub fn parse_text(text: &str) -> Config {
        parse(text, "t.toml", "", Origin::File("t.toml".into())).expect("valid config")
    }

    fn defaults(origin: Origin) -> Config {
        Config {
            origin,
            label: "defaults".into(),
            scan: DEFAULT_SCAN.iter().map(ToString::to_string).collect(),
            ignore: Vec::new(),
            tags: Vec::new(),
            production: Vec::new(),
            after: Vec::new(),
            runners: Vec::new(),
            aliases: Vec::new(),
            prepare: None,
            plans: None,
            forges: Vec::new(),
            theme: Theme::default(),
            tool_timeout: DEFAULT_TOOL_TIMEOUT,
            watch_interval: DEFAULT_WATCH_INTERVAL,
            upgrade_branches: Vec::new(),
            entries: Vec::new(),
        }
    }

    /// The source of a value set on `line`: `grove.toml:8`.
    pub fn source(&self, line: usize) -> String {
        format!("{}:{line}", self.label)
    }

    /// `hosts.HOST.after` for `host`: its config repositories and their commands.
    pub fn after_on(&self, host: &str) -> Vec<&After> {
        self.after.iter().filter(|a| a.host == host).collect()
    }

    /// `hosts.HOST.runners` for `host`.
    pub fn runners_on(&self, host: &str) -> Vec<&Runner> {
        self.runners.iter().filter(|r| r.host == host).collect()
    }

    /// The production list for `host`, if the config has one.
    pub fn production_on(&self, host: &str) -> Option<&Named> {
        self.production.iter().find(|p| p.name == host)
    }
}

fn line_of(text: &str, offset: usize) -> usize {
    text[..offset.min(text.len())].matches('\n').count() + 1
}

fn parse(text: &str, label: &str, fix: &str, origin: Origin) -> Result<Config> {
    let root = DeTable::parse(text).map_err(|e| {
        let line = e.span().map_or(1, |s| line_of(text, s.start));
        Error::new(format!("{label}:{line}: {}", e.message().trim_end())).fix(fix)
    })?;
    let root = root.get_ref();

    let mut findings = Vec::new();
    scan_secrets(text, root, "", &mut findings);
    if !findings.is_empty() {
        findings.sort_by_key(|(line, _)| *line);
        let details = findings
            .into_iter()
            .map(|(line, what)| format!("{label}:{line}: {what}"))
            .collect();
        return Err(Error::new(format!(
            "{label} looks like it contains secrets (values not shown)"
        ))
        .details(details)
        .fix(format!("{fix}, then rotate any secret that was ever committed")));
    }

    let mut schema = Schema {
        text,
        config: Config::defaults(origin),
        problems: Vec::new(),
    };
    schema.config.label = label.to_string();
    schema.root(root);
    let Schema {
        mut config,
        mut problems,
        ..
    } = schema;
    match problems.len() {
        0 => {
            config.entries.sort_by_key(|e| e.line);
            Ok(config)
        }
        1 => {
            let (line, what) = problems.remove(0);
            Err(Error::new(format!("{label}:{line}: {what}")).fix(fix))
        }
        n => {
            problems.sort_by_key(|(line, _)| *line);
            let details = problems
                .into_iter()
                .map(|(line, what)| format!("{label}:{line}: {what}"))
                .collect();
            Err(Error::new(format!("{label} has {n} problems"))
                .details(details)
                .fix(fix))
        }
    }
}

/// Whether `name` is a branch name git accepts (`git check-ref-format --branch`'s rules, without running git): no
/// control character, space, `~`, `^`, `:`, `?`, `*`, `[` or `\`; no `..`, `@{` or `//`; no part that starts with
/// `.` or ends with `.lock`; not `@`, and not starting with `-` or `/` or ending with `/` or `.`.
fn branch_name(name: &str) -> bool {
    !name.is_empty()
        && name != "@"
        && !name.starts_with(['-', '/'])
        && !name.ends_with(['/', '.'])
        && !name.contains("..")
        && !name.contains("@{")
        && !name.contains("//")
        && !name
            .chars()
            .any(|c| c.is_ascii_control() || c == ' ' || "~^:?*[\\".contains(c))
        && name
            .split('/')
            // git's rule is case-sensitive: `x.LOCK` is a valid name.
            .all(|part| !part.starts_with('.') && part.strip_suffix(".lock").is_none())
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

/// Every key and string value, depth first. Findings are `(line, "KEY.PATH: rule")`.
fn scan_secrets(text: &str, table: &DeTable<'_>, path: &str, out: &mut Vec<(usize, String)>) {
    for (key, value) in table {
        let path = join(path, key.get_ref());
        if let Some(rule) = secrets::key(key.get_ref()) {
            out.push((line_of(text, key.span().start), format!("{path}: {rule}")));
        } else {
            scan_value(text, value, &path, out);
        }
    }
}

fn scan_value(text: &str, value: &Spanned<DeValue<'_>>, path: &str, out: &mut Vec<(usize, String)>) {
    match value.get_ref() {
        DeValue::String(s) => {
            if let Some(rule) = secrets::value(s) {
                out.push((line_of(text, value.span().start), format!("{path}: {rule}")));
            }
        }
        DeValue::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                scan_value(text, item, &format!("{path}[{i}]"), out);
            }
        }
        DeValue::Table(table) => scan_secrets(text, table, path, out),
        _ => {}
    }
}

/// The schema walk: fills `config` and collects `(line, problem)`.
struct Schema<'t> {
    text: &'t str,
    config: Config,
    problems: Vec<(usize, String)>,
}

type Item<'a, 'i> = (&'a Spanned<std::borrow::Cow<'i, str>>, &'a Spanned<DeValue<'i>>);

/// A table's entries in file order (the parser's map is sorted by key).
fn in_order<'a, 'i>(table: &'a DeTable<'i>) -> Vec<Item<'a, 'i>> {
    let mut items: Vec<_> = table.iter().collect();
    items.sort_by_key(|(k, _)| k.span().start);
    items
}

impl Schema<'_> {
    fn line(&self, span: &std::ops::Range<usize>) -> usize {
        line_of(self.text, span.start)
    }

    fn problem(&mut self, span: &std::ops::Range<usize>, what: String) {
        let line = self.line(span);
        self.problems.push((line, what));
    }

    fn unknown(&mut self, span: &std::ops::Range<usize>, path: &str, key: &str, known: &[&str]) {
        let full = join(path, key);
        let hint = known
            .iter()
            .filter(|k| edit_distance(k, key) <= 2)
            .min_by_key(|k| edit_distance(k, key))
            .map(|k| format!(" (did you mean {}?)", join(path, k)))
            .unwrap_or_default();
        self.problem(span, format!("unknown key {full}{hint}"));
    }

    fn table<'a, 'i>(&mut self, value: &'a Spanned<DeValue<'i>>, key: &str) -> Option<&'a DeTable<'i>> {
        if let DeValue::Table(t) = value.get_ref() {
            Some(t)
        } else {
            self.problem(&value.span(), format!("{key} must be a table"));
            None
        }
    }

    fn strings(&mut self, value: &Spanned<DeValue<'_>>, key: &str) -> Option<Vec<String>> {
        let strings = match value.get_ref() {
            DeValue::Array(items) => items
                .iter()
                .map(|i| i.get_ref().as_str().map(ToString::to_string))
                .collect(),
            _ => None,
        };
        if strings.is_none() {
            self.problem(&value.span(), format!("{key} must be a list of strings"));
        }
        strings
    }

    fn entry(&mut self, key: String, value: serde_json::Value, line: usize) {
        self.config.entries.push(Entry { key, value, line });
    }

    fn root(&mut self, root: &DeTable<'_>) {
        let mut version = false;
        for (key, value) in in_order(root) {
            match key.get_ref().as_ref() {
                "version" => {
                    version = true;
                    let one = matches!(value.get_ref(), DeValue::Integer(i) if i.as_str() == "1");
                    if one {
                        let line = self.line(&key.span());
                        self.entry("version".into(), json!(1), line);
                    } else {
                        self.problem(&value.span(), "version must be 1".into());
                    }
                }
                "discover" => {
                    let Some(table) = self.table(value, "discover") else {
                        continue;
                    };
                    for (key, value) in in_order(table) {
                        let line = self.line(&key.span());
                        let name = key.get_ref().as_ref();
                        if !matches!(name, "scan" | "ignore") {
                            self.unknown(&key.span(), "discover", name, &["scan", "ignore"]);
                            continue;
                        }
                        let path = join("discover", name);
                        let Some(globs) = self.strings(value, &path) else {
                            continue;
                        };
                        self.entry(path, json!(globs), line);
                        if name == "scan" {
                            self.config.scan = globs;
                        } else {
                            self.config.ignore = globs;
                        }
                    }
                }
                "tags" => {
                    let Some(table) = self.table(value, "tags") else {
                        continue;
                    };
                    for (key, value) in in_order(table) {
                        let line = self.line(&key.span());
                        let name = key.get_ref().to_string();
                        let path = join("tags", &name);
                        if DERIVED_GROUPS.contains(&name.as_str()) {
                            self.problem(&key.span(), format!("{path}: @{name} is a derived group"));
                            continue;
                        }
                        let Some(addresses) = self.strings(value, &path) else {
                            continue;
                        };
                        self.entry(path, json!(addresses), line);
                        self.config.tags.push(Named {
                            name,
                            addresses,
                            line,
                        });
                    }
                }
                "hosts" => self.hosts(value),
                "aliases" => self.aliases(value),
                "release" => self.release(value),
                "forges" => self.forges(value),
                "theme" => self.theme(value),
                "sources" => self.sources(value),
                "watch" => self.watch(value),
                "inbox" => self.inbox(value),
                other => self.unknown(
                    &key.span(),
                    "",
                    other,
                    &[
                        "version", "discover", "tags", "hosts", "aliases", "release", "forges", "theme",
                        "sources", "watch", "inbox",
                    ],
                ),
            }
        }
        if !version {
            self.problems
                .push((1, "version is missing (add version = 1)".into()));
        }
    }
}

impl Schema<'_> {
    /// `hosts`: per host, `production` and `after`.
    fn hosts(&mut self, value: &Spanned<DeValue<'_>>) {
        let Some(hosts) = self.table(value, "hosts") else {
            return;
        };
        for (host, value) in in_order(hosts) {
            let host = host.get_ref().to_string();
            let path = join("hosts", &host);
            let Some(table) = self.table(value, &path) else {
                continue;
            };
            for (key, value) in in_order(table) {
                let line = self.line(&key.span());
                if key.get_ref() == "after" {
                    self.after(&host, value);
                    continue;
                }
                if key.get_ref() == "runners" {
                    self.runners(&host, value);
                    continue;
                }
                if key.get_ref() != "production" {
                    self.unknown(
                        &key.span(),
                        &path,
                        key.get_ref(),
                        &["production", "after", "runners"],
                    );
                    continue;
                }
                let path = join(&path, "production");
                let Some(addresses) = self.strings(value, &path) else {
                    continue;
                };
                self.entry(path, json!(addresses), line);
                self.config.production.push(Named {
                    name: host.clone(),
                    addresses,
                    line,
                });
            }
        }
    }

    /// `aliases`: a table of `ADDRESS = [URL, ...]`.
    fn aliases(&mut self, value: &Spanned<DeValue<'_>>) {
        let Some(table) = self.table(value, "aliases") else {
            return;
        };
        for (key, value) in in_order(table) {
            let line = self.line(&key.span());
            let name = key.get_ref().to_string();
            let path = join("aliases", &name);
            let Some(urls) = self.strings(value, &path) else {
                continue;
            };
            self.entry(path, json!(urls), line);
            self.config.aliases.push(Named {
                name,
                addresses: urls,
                line,
            });
        }
    }

    /// `release`: `prepare = [ARGV]`, `plans = "DIR"`.
    fn release(&mut self, value: &Spanned<DeValue<'_>>) {
        let Some(table) = self.table(value, "release") else {
            return;
        };
        for (key, value) in in_order(table) {
            let line = self.line(&key.span());
            match key.get_ref().as_ref() {
                "prepare" => {
                    let Some(argv) = self.strings(value, "release.prepare") else {
                        continue;
                    };
                    if argv.first().is_none_or(|w| w.is_empty() || w.contains('{')) {
                        self.problem(
                            &value.span(),
                            "release.prepare: the first word must be a program".into(),
                        );
                        continue;
                    }
                    let unknown: Vec<String> = argv
                        .iter()
                        .flat_map(|w| placeholders(w))
                        .filter(|p| !PLACEHOLDERS.contains(&p.as_str()))
                        .collect();
                    if let Some(p) = unknown.first() {
                        self.problem(
                            &value.span(),
                            format!(
                                "release.prepare: unknown placeholder {p} (grove fills {{repo}}, {{path}} and {{version}})"
                            ),
                        );
                        continue;
                    }
                    self.entry("release.prepare".into(), json!(argv), line);
                    self.config.prepare = Some(argv);
                }
                "plans" => {
                    let Some(dir) = value.get_ref().as_str().map(ToString::to_string) else {
                        self.problem(
                            &value.span(),
                            "release.plans must be a string (a directory)".into(),
                        );
                        continue;
                    };
                    self.entry("release.plans".into(), json!(dir), line);
                    self.config.plans = Some(dir);
                }
                other => self.unknown(&key.span(), "release", other, &["prepare", "plans"]),
            }
        }
    }

    /// `forges.NAME`: `kind`, `url`, `owners` (required), `hosts`, `skip`, `credential`.
    fn forges(&mut self, value: &Spanned<DeValue<'_>>) {
        const KEYS: &[&str] = &["kind", "url", "hosts", "owners", "skip", "credential"];
        let Some(forges) = self.table(value, "forges") else {
            return;
        };
        for (name, value) in in_order(forges) {
            let line = self.line(&name.span());
            let name = name.get_ref().to_string();
            let path = join("forges", &name);
            let Some(table) = self.table(value, &path) else {
                continue;
            };
            let mut forge = ForgeConfig {
                name: name.clone(),
                kind: ForgeKind::Forgejo,
                url: String::new(),
                host: String::new(),
                hosts: Vec::new(),
                owners: Vec::new(),
                skip: Vec::new(),
                credential: None,
            };
            let (mut kind, mut url, mut owners) = (false, false, false);
            let problems = self.problems.len();
            for (key, value) in in_order(table) {
                let key_line = self.line(&key.span());
                let field = key.get_ref().as_ref();
                let full = join(&path, field);
                match field {
                    "kind" => match value.get_ref().as_str() {
                        Some("forgejo") => forge.kind = ForgeKind::Forgejo,
                        Some("github") => forge.kind = ForgeKind::GitHub,
                        _ => {
                            self.problem(&value.span(), format!("{full} must be \"forgejo\" or \"github\""));
                            continue;
                        }
                    },
                    "url" => {
                        let Some((text, host)) = value.get_ref().as_str().and_then(forge_url) else {
                            self.problem(
                                &value.span(),
                                format!(
                                    "{full} must be https://HOST[:PORT] (http:// only for a loopback address)"
                                ),
                            );
                            continue;
                        };
                        forge.url = text;
                        forge.host = host;
                    }
                    "hosts" | "owners" | "skip" | "credential" => {
                        let Some(words) = self.strings(value, &full) else {
                            continue;
                        };
                        if field == "credential" && words.first().is_none_or(String::is_empty) {
                            self.problem(&value.span(), format!("{full}: the first word must be a program"));
                            continue;
                        }
                        if field == "owners"
                            && (words.is_empty() || words.iter().any(|w| w.is_empty() || w == "*"))
                        {
                            self.problem(
                                &value.span(),
                                format!("{full}: list the owners grove reads (there is no wildcard)"),
                            );
                            continue;
                        }
                        match field {
                            "hosts" => forge.hosts.clone_from(&words),
                            "owners" => forge.owners.clone_from(&words),
                            "skip" => forge.skip.clone_from(&words),
                            _ => forge.credential = Some(words.clone()),
                        }
                    }
                    other => {
                        self.unknown(&key.span(), &path, other, KEYS);
                        continue;
                    }
                }
                match field {
                    "kind" => kind = true,
                    "url" => url = true,
                    "owners" => owners = true,
                    _ => {}
                }
                self.entry(full, entry_value(value), key_line);
            }
            for (have, key, what) in [
                (kind, "kind", "kind = \"forgejo\" or \"github\""),
                (url, "url", "url = \"https://HOST\""),
                (owners, "owners", "owners = [\"OWNER\"]"),
            ] {
                if !have && self.problems.len() == problems {
                    self.problems
                        .push((line, format!("{path}.{key} is missing (add {what})")));
                }
            }
            if self.problems.len() == problems {
                self.config.forges.push(forge);
            }
        }
    }

    /// `sources`: `timeout = SECONDS`, how long one run of a tool grove reads may take (1 to 600).
    fn sources(&mut self, value: &Spanned<DeValue<'_>>) {
        let Some(table) = self.table(value, "sources") else {
            return;
        };
        for (key, value) in in_order(table) {
            let line = self.line(&key.span());
            if key.get_ref() != "timeout" {
                self.unknown(&key.span(), "sources", key.get_ref(), &["timeout"]);
                continue;
            }
            let seconds = match value.get_ref() {
                DeValue::Integer(i) => i.as_str().parse::<u64>().ok().filter(|n| (1..=600).contains(n)),
                _ => None,
            };
            let Some(seconds) = seconds else {
                self.problem(
                    &value.span(),
                    "sources.timeout must be a number of seconds from 1 to 600".into(),
                );
                continue;
            };
            self.entry("sources.timeout".into(), json!(seconds), line);
            self.config.tool_timeout = std::time::Duration::from_secs(seconds);
        }
    }

    /// `inbox`: `upgrade_branches = [BRANCH, ...]`, other upgrade bots' head branches (tiers note §2.4). Each is a
    /// branch name as git writes it, not tuteur's (built in) and not an agent's (`agent/*`).
    fn inbox(&mut self, value: &Spanned<DeValue<'_>>) {
        let Some(table) = self.table(value, "inbox") else {
            return;
        };
        for (key, value) in in_order(table) {
            let line = self.line(&key.span());
            if key.get_ref() != "upgrade_branches" {
                self.unknown(&key.span(), "inbox", key.get_ref(), &["upgrade_branches"]);
                continue;
            }
            let Some(branches) = self.strings(value, "inbox.upgrade_branches") else {
                continue;
            };
            let mut ok = true;
            for branch in &branches {
                let problem = if !branch_name(branch) {
                    format!(
                        "inbox.upgrade_branches: \"{branch}\" is not a branch name (write it as git does, such as \
                         \"example-kit/upgrade\")"
                    )
                } else if branch == crate::forge::read::UPGRADE_BRANCH {
                    format!("inbox.upgrade_branches: \"{branch}\" is tuteur's, built in: leave it out")
                } else if branch.starts_with("agent/") {
                    format!(
                        "inbox.upgrade_branches: \"{branch}\" is an agent's branch (agent/*), not an upgrade bot's"
                    )
                } else {
                    continue;
                };
                ok = false;
                self.problem(&value.span(), problem);
            }
            if ok {
                self.entry("inbox.upgrade_branches".into(), json!(branches), line);
                self.config.upgrade_branches = branches;
            }
        }
    }

    /// `watch`: `interval = SECONDS`, how long `grove watch` waits between full reads (5 to 86400).
    fn watch(&mut self, value: &Spanned<DeValue<'_>>) {
        let Some(table) = self.table(value, "watch") else {
            return;
        };
        for (key, value) in in_order(table) {
            let line = self.line(&key.span());
            if key.get_ref() != "interval" {
                self.unknown(&key.span(), "watch", key.get_ref(), &["interval"]);
                continue;
            }
            let seconds = match value.get_ref() {
                DeValue::Integer(i) => i
                    .as_str()
                    .parse::<u64>()
                    .ok()
                    .filter(|n| WATCH_INTERVAL_RANGE.contains(n)),
                _ => None,
            };
            let Some(seconds) = seconds else {
                self.problem(
                    &value.span(),
                    "watch.interval must be a number of seconds from 5 to 86400".into(),
                );
                continue;
            };
            self.entry("watch.interval".into(), json!(seconds), line);
            self.config.watch_interval = std::time::Duration::from_secs(seconds);
        }
    }

    /// `theme`: `ROLE = "PAINT"` and `class.CLASS = "PAINT"` (`theme` module).
    fn theme(&mut self, value: &Spanned<DeValue<'_>>) {
        let Some(table) = self.table(value, "theme") else {
            return;
        };
        let roles: Vec<&str> = crate::theme::ROLES
            .iter()
            .map(|(r, _)| *r)
            .chain(["class"])
            .collect();
        for (key, value) in in_order(table) {
            let name = key.get_ref().as_ref();
            if name == "class" {
                let Some(classes) = self.table(value, "theme.class") else {
                    continue;
                };
                let known: Vec<&str> = crate::theme::CLASSES.iter().map(|c| c.name()).collect();
                for (key, value) in in_order(classes) {
                    let class = key.get_ref().as_ref();
                    if !known.contains(&class) {
                        self.unknown(&key.span(), "theme.class", class, &known);
                        continue;
                    }
                    self.paint(&format!("class.{class}"), key, value);
                }
            } else if roles.contains(&name) {
                self.paint(name, key, value);
            } else {
                self.unknown(&key.span(), "theme", name, &roles);
            }
        }
    }

    /// One `theme` value: a string of paint words.
    fn paint(&mut self, role: &str, key: &Spanned<std::borrow::Cow<'_, str>>, value: &Spanned<DeValue<'_>>) {
        let full = format!("theme.{role}");
        let Some(text) = value.get_ref().as_str() else {
            self.problem(
                &value.span(),
                format!("{full} must be a string, such as \"red bold\""),
            );
            return;
        };
        if let Err(why) = self.config.theme.set(role, text) {
            self.problem(&value.span(), format!("{full}: {why}"));
            return;
        }
        let line = self.line(&key.span());
        self.entry(full, json!(text), line);
    }

    /// `hosts.HOST.runners`: a table of `NAME = { status = "PATH" }`. NAME is the runner's user; PATH is absolute or
    /// starts with `~/`.
    fn runners(&mut self, host: &str, value: &Spanned<DeValue<'_>>) {
        let path = format!("hosts.{host}.runners");
        let Some(table) = self.table(value, &path) else {
            return;
        };
        for (key, value) in in_order(table) {
            let line = self.line(&key.span());
            let name = key.get_ref().to_string();
            let path = join(&path, &name);
            if !runner_name(&name) {
                self.problem(
                    &key.span(),
                    format!("{path}: a runner's name is its user, [a-z0-9][a-z0-9-]*"),
                );
                continue;
            }
            let Some(fields) = self.table(value, &path) else {
                continue;
            };
            let mut status = None;
            let mut said = false;
            for (key, value) in in_order(fields) {
                if key.get_ref() != "status" {
                    self.unknown(&key.span(), &path, key.get_ref(), &["status"]);
                    continue;
                }
                said = true;
                let full = join(&path, "status");
                match value.get_ref().as_str() {
                    Some(file) if file.starts_with('/') || file.starts_with("~/") => {
                        self.entry(full, json!(file), self.line(&key.span()));
                        status = Some(file.to_string());
                    }
                    _ => self.problem(
                        &value.span(),
                        format!("{full} must be a file's path (absolute, or starting with ~/)"),
                    ),
                }
            }
            let Some(status) = status else {
                if !said {
                    self.problems.push((
                        line,
                        format!("{path}: status is missing (the runner's status file)"),
                    ));
                }
                continue;
            };
            self.config.runners.push(Runner {
                host: host.to_string(),
                name,
                status,
                line,
            });
        }
    }

    /// `hosts.HOST.after`: a table of `ADDRESS = "COMMAND"`.
    fn after(&mut self, host: &str, value: &Spanned<DeValue<'_>>) {
        let path = format!("hosts.{host}.after");
        let Some(table) = self.table(value, &path) else {
            return;
        };
        for (key, value) in in_order(table) {
            let line = self.line(&key.span());
            let repo = key.get_ref().to_string();
            let path = join(&path, &repo);
            let Some(command) = value.get_ref().as_str().map(ToString::to_string) else {
                self.problem(&value.span(), format!("{path} must be a string (a command)"));
                continue;
            };
            self.entry(path, json!(command), line);
            self.config.after.push(After {
                host: host.to_string(),
                repo,
                command,
            });
        }
    }
}

/// A runner's name (its user), and a name `pot-runner-grant grant` takes: `[a-z0-9][a-z0-9-]*`.
pub fn runner_name(name: &str) -> bool {
    name.bytes()
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A value for `config check`: a string or a list of strings as written.
fn entry_value(value: &Spanned<DeValue<'_>>) -> serde_json::Value {
    match value.get_ref() {
        DeValue::String(s) => json!(s.as_ref()),
        DeValue::Array(items) => json!(
            items
                .iter()
                .filter_map(|i| i.get_ref().as_str().map(ToString::to_string))
                .collect::<Vec<_>>()
        ),
        _ => serde_json::Value::Null,
    }
}

/// A forge URL: `https://HOST[:PORT]` (a trailing slash allowed), or `http://` for a loopback address, which is
/// what tests use. Returns the URL without a trailing slash, and its host (with the port).
pub fn forge_url(text: &str) -> Option<(String, String)> {
    let text = text.trim_end_matches('/');
    let (scheme, host) = text.split_once("://")?;
    if host.is_empty() || host.contains(['/', '@', '?', '#', ' ']) {
        return None;
    }
    match scheme {
        "https" => {}
        "http" if loopback(host) => {}
        _ => return None,
    }
    Some((text.to_string(), host.to_ascii_lowercase()))
}

/// `127.0.0.1`, `localhost` or `[::1]`, with or without a port.
pub fn loopback(host: &str) -> bool {
    let name = if host.starts_with('[') {
        host.split(']')
            .next()
            .map(|h| format!("{h}]"))
            .unwrap_or_default()
    } else {
        host.split(':').next().unwrap_or_default().to_string()
    };
    matches!(name.as_str(), "127.0.0.1" | "localhost" | "[::1]")
}

/// The `{NAME}` placeholders in a word.
fn placeholders(word: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = word;
    while let Some(start) = rest.find('{') {
        let Some(len) = rest[start..].find('}') else {
            break;
        };
        found.push(rest[start..=start + len].to_string());
        rest = &rest[start + len + 1..];
    }
    found
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (prev + usize::from(ca != *cb))
                .min(row[j] + 1)
                .min(row[j + 1] + 1);
            prev = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(text: &str) -> Result<Config> {
        parse(text, "t.toml", "$EDITOR t.toml", Origin::File("t.toml".into()))
    }

    #[test]
    fn values_keep_their_lines_in_file_order() {
        let config = check("version = 1\n[tags]\nz = [\"a\"]\nb = [\"c\"]\n").unwrap();
        let keys: Vec<_> = config.entries.iter().map(|e| (e.key.as_str(), e.line)).collect();
        assert_eq!(keys, [("version", 1), ("tags.z", 3), ("tags.b", 4)]);
        assert_eq!(config.scan, DEFAULT_SCAN);
    }

    #[test]
    fn problems_name_the_line() {
        let err = check("version = 2\n").unwrap_err();
        assert_eq!(err.message, "t.toml:1: version must be 1");
        let err = check("version = 1\n[tags]\ndirty = [\"a\"]\n").unwrap_err();
        assert_eq!(err.message, "t.toml:3: tags.dirty: @dirty is a derived group");
        let err = check("version = 1\n[hosts.h]\nprodution = [\"a\"]\n").unwrap_err();
        assert_eq!(
            err.message,
            "t.toml:3: unknown key hosts.h.prodution (did you mean hosts.h.production?)"
        );
    }

    #[test]
    fn watch_interval() {
        assert_eq!(
            check("version = 1\n").unwrap().watch_interval,
            DEFAULT_WATCH_INTERVAL
        );
        let config = check("version = 1\n[watch]\ninterval = 120\n").unwrap();
        assert_eq!(config.watch_interval, std::time::Duration::from_secs(120));
        assert!(
            config
                .entries
                .iter()
                .any(|e| e.key == "watch.interval" && e.line == 3)
        );
        for bad in ["0", "4", "86401", "\"5m\""] {
            let err = check(&format!("version = 1\n[watch]\ninterval = {bad}\n")).unwrap_err();
            assert_eq!(
                err.message, "t.toml:3: watch.interval must be a number of seconds from 5 to 86400",
                "{bad}"
            );
        }
        let err = check("version = 1\n[watch]\nintervl = 60\n").unwrap_err();
        assert!(
            err.message.contains("unknown key watch.intervl"),
            "{}",
            err.message
        );
    }

    #[test]
    fn sources_timeout() {
        assert_eq!(check("version = 1\n").unwrap().tool_timeout, DEFAULT_TOOL_TIMEOUT);
        let config = check("version = 1\n[sources]\ntimeout = 45\n").unwrap();
        assert_eq!(config.tool_timeout, std::time::Duration::from_secs(45));
        assert!(
            config
                .entries
                .iter()
                .any(|e| e.key == "sources.timeout" && e.line == 3)
        );
        for bad in ["0", "601", "\"20s\"", "1.5"] {
            let err = check(&format!("version = 1\n[sources]\ntimeout = {bad}\n")).unwrap_err();
            assert_eq!(
                err.message, "t.toml:3: sources.timeout must be a number of seconds from 1 to 600",
                "{bad}"
            );
        }
        let err = check("version = 1\n[sources]\ntimout = 5\n").unwrap_err();
        assert_eq!(
            err.message,
            "t.toml:3: unknown key sources.timout (did you mean sources.timeout?)"
        );
    }

    #[test]
    fn hosts_runners() {
        let config = check(
            "version = 1\n[hosts.h.runners.pot-runner]\nstatus = \"/var/lib/pot-runner-status/status.json\"\n\
             [hosts.m.runners.r2]\nstatus = \"~/s.json\"\n",
        )
        .unwrap();
        let runners = config.runners_on("h");
        assert_eq!(
            (
                runners[0].name.as_str(),
                runners[0].status.as_str(),
                runners[0].line
            ),
            ("pot-runner", "/var/lib/pot-runner-status/status.json", 2)
        );
        assert_eq!(config.runners_on("m")[0].status, "~/s.json");
        assert!(config.runners_on("x").is_empty());
        for (toml, message) in [
            (
                "[hosts.h.runners.pot-runner]\nstatus = \"status.json\"\n",
                "t.toml:3: hosts.h.runners.pot-runner.status must be a file's path (absolute, or starting with ~/)",
            ),
            (
                "[hosts.h.runners.pot-runner]\n",
                "t.toml:2: hosts.h.runners.pot-runner: status is missing (the runner's status file)",
            ),
            (
                "[hosts.h.runners.Pot_Runner]\nstatus = \"/s\"\n",
                "t.toml:2: hosts.h.runners.Pot_Runner: a runner's name is its user, [a-z0-9][a-z0-9-]*",
            ),
            (
                "[hosts.h.runners.r]\nstatus = \"/s\"\nstate = \"/s\"\n",
                "t.toml:4: unknown key hosts.h.runners.r.state (did you mean hosts.h.runners.r.status?)",
            ),
        ] {
            let err = check(&format!("version = 1\n{toml}")).unwrap_err();
            assert_eq!(err.message, message, "{toml}");
        }
    }

    #[test]
    fn hosts_after_and_aliases() {
        let config = check(
            "version = 1\n[hosts.h.after]\n\".workstation\" = \"rebuild\"\n[aliases]\nkit = [\"https://m.example/kit\"]\n",
        )
        .unwrap();
        let after = config.after_on("h");
        assert_eq!(
            (after[0].repo.as_str(), after[0].command.as_str()),
            (".workstation", "rebuild")
        );
        assert_eq!(config.aliases[0].addresses, ["https://m.example/kit"]);
        let err = check("version = 1\n[hosts.h.after]\nx = 1\n").unwrap_err();
        assert_eq!(
            err.message,
            "t.toml:3: hosts.h.after.x must be a string (a command)"
        );
        let err = check("version = 1\n[hosts.h]\naftr = {}\n").unwrap_err();
        assert_eq!(
            err.message,
            "t.toml:3: unknown key hosts.h.aftr (did you mean hosts.h.after?)"
        );
    }

    #[test]
    fn release_prepare_and_plans() {
        let config = check(
            "version = 1\n[release]\nprepare = [\"pot\", \"run\", \"prep\", \"{repo}@v{version}\"]\nplans = \"~/r\"\n",
        )
        .unwrap();
        assert_eq!(
            config.prepare.as_deref(),
            Some(&["pot", "run", "prep", "{repo}@v{version}"].map(String::from)[..])
        );
        assert_eq!(config.plans.as_deref(), Some("~/r"));
        let err = check("version = 1\n[release]\nprepare = [\"{path}/x\"]\n").unwrap_err();
        assert_eq!(
            err.message,
            "t.toml:3: release.prepare: the first word must be a program"
        );
        let err = check("version = 1\n[release]\nplans = [\"a\"]\n").unwrap_err();
        assert_eq!(
            err.message,
            "t.toml:3: release.plans must be a string (a directory)"
        );
        assert_eq!(placeholders("{repo}@v{version}"), ["{repo}", "{version}"]);
        assert_eq!(placeholders("plain"), Vec::<String>::new());
    }

    #[test]
    fn forges() {
        let config = check(
            "version = 1\n[forges.home]\nkind = \"forgejo\"\nurl = \"https://git.example.org/\"\nhosts = [\"platform-vm\"]\n\
             owners = [\"daniel\"]\nskip = [\"@work\"]\ncredential = [\"cat\", \"~/.config/grove-forge/forgejo\"]\n\
             [forges.github]\nkind = \"github\"\nurl = \"https://github.com\"\nowners = [\"danielnaab\"]\n",
        )
        .unwrap();
        let home = &config.forges[0];
        assert_eq!((home.name.as_str(), home.kind), ("home", ForgeKind::Forgejo));
        assert_eq!(
            (home.url.as_str(), home.host.as_str()),
            ("https://git.example.org", "git.example.org")
        );
        assert!(home.serves("platform-vm") && home.serves("GIT.example.org") && !home.serves("github.com"));
        assert!(home.reads_owner("daniel") && !home.reads_owner("someone"));
        assert_eq!(config.forges[1].credential, None);
        let keys: Vec<_> = config.entries.iter().map(|e| e.key.as_str()).collect();
        assert!(keys.contains(&"forges.home.credential"));

        let err =
            check("version = 1\n[forges.a]\nkind = \"github\"\nurl = \"https://github.com\"\n").unwrap_err();
        assert_eq!(
            err.message,
            "t.toml:2: forges.a.owners is missing (add owners = [\"OWNER\"])"
        );
        let err = check("version = 1\n[forges.a]\nkind = \"gitlab\"\n").unwrap_err();
        assert_eq!(
            err.message,
            "t.toml:3: forges.a.kind must be \"forgejo\" or \"github\""
        );
        let err = check(
            "version = 1\n[forges.a]\nkind = \"github\"\nurl = \"http://github.com\"\nowners = [\"x\"]\n",
        )
        .unwrap_err();
        assert!(
            err.message.starts_with("t.toml:4: forges.a.url must be https://"),
            "{}",
            err.message
        );
        let err =
            check("version = 1\n[forges.a]\nkind = \"github\"\nurl = \"https://h\"\nowners = [\"*\"]\n")
                .unwrap_err();
        assert!(err.message.contains("no wildcard"), "{}", err.message);
        let err = check("version = 1\n[forges.a]\ntoken_command = [\"x\"]\n").unwrap_err();
        assert!(err.message.contains("secrets"), "{}", err.message);
        assert_eq!(
            forge_url("http://127.0.0.1:8080"),
            Some(("http://127.0.0.1:8080".into(), "127.0.0.1:8080".into()))
        );
        assert_eq!(forge_url("https://h/path"), None);
        assert!(loopback("[::1]:80") && loopback("localhost") && !loopback("127.0.0.2"));
    }

    #[test]
    fn edit_distances() {
        assert_eq!(edit_distance("scan", "scna"), 2);
        assert_eq!(edit_distance("tags", "tag"), 1);
        assert_eq!(edit_distance("", "abc"), 3);
    }
}
