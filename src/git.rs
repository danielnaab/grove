//! Running git, read only.
//!
//! Every call goes through here with `--no-optional-locks`, `GIT_TERMINAL_PROMPT=0` and no pager. Reads:
//! `status --porcelain=v2 --branch` (branch, upstream, ahead/behind, tree), `config --get-regexp` (raw remote
//! URLs, before `insteadOf`), `worktree list --porcelain`, and the mtime of `FETCH_HEAD`. For an old worktree's
//! submodules: `ls-files --stage` (the gitlinks), `rev-parse --absolute-git-dir`, `config --get-regexp
//! submodule.*.gitdir`, `status --porcelain=v2 --ignore-submodules=none`, and in each submodule git dir
//! (`--git-dir`) `rev-parse HEAD`, `symbolic-ref HEAD`, `for-each-ref`, `refs/stash` and `rev-list --all --reflog
//! --not --remotes`. For landing plans and repository facts: `ls-tree -r -z`, `cat-file -s` and `cat-file blob`
//! (by path or by id), `show-ref --verify` and `symbolic-ref HEAD`, `rev-parse --verify HEAD^{commit}`, and between
//! two clones `log -1 --format='%H %ct' --no-show-signature HEAD -- PATHSPEC`, the `shallow` file, `rev-parse
//! --verify SHA^{commit}` (whether a clone has another's `HEAD`) and `merge-base --is-ancestor`. For facts notes
//! (commit facts §2): `for-each-ref refs/notes/facts/ refs/notes/remotes/`, `rev-parse --verify COMMIT^{tree}`,
//! `notes --ref REF list TREE` (never `add`, `append` or `merge`), and `merge-base --is-ancestor` between a local and
//! a remote-tracking notes ref, `log -1 --format='%H %ct'` of the local one for its time, and `for-each-ref
//! --format=%(upstream:remotename) refs/heads/main` (`facts.unpushed`).
//!
//! Reads never fetch: `GIT_NO_LAZY_FETCH=1`, so a partial clone's missing object is an error, not a fetch. git before
//! 2.45 ignores the variable, so with such a git (`git --version`, read once per process) grove reads no object in a
//! partial clone (`extensions.partialClone` or a `remote.*.promisor` in its config): every read but the few that see
//! only refs and config (discovery, remotes, refs) fails with a reason naming the git version, so the facts it would
//! give are `unknown` ([`lazy_fetch_risk`]). Reads see the objects as stored: `GIT_NO_REPLACE_OBJECTS=1`, so a
//! `refs/replace/` ref cannot swap one object for another.
//!
//! The only command that changes anything is `fetch` (for `grove sync`), with
//! `-c gc.auto=0 -c maintenance.auto=false`. It updates remote-tracking refs, the remote's facts notes under
//! `refs/notes/remotes/REMOTE/facts/*` (and `FETCH_HEAD`) only: never a local branch, never the local
//! `refs/notes/facts/*`, never the config.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use serde::Serialize;

use crate::error::{Error, Result};

fn git(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("--no-optional-locks").arg("-C").arg(dir);
    env(&mut cmd);
    cmd
}

/// git reading the git dir `git_dir` directly (`--git-dir`), as [`git`] does a checkout. A submodule's git dir names
/// its checkout in `core.worktree`, and git fails when that is gone (a deinitialized parent): `--work-tree` points
/// at the git dir itself instead, since only refs and objects are read.
fn git_at(git_dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("--no-optional-locks")
        .arg("--git-dir")
        .arg(git_dir)
        .arg("--work-tree")
        .arg(git_dir);
    env(&mut cmd);
    cmd
}

/// The environment of every git command grove runs.
fn env(cmd: &mut Command) {
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        // No lazy fetch: in a partial clone a missing object is an error, not a fetch that writes packs into the
        // repository (and reaches the network). `grove sync`'s `fetch` gets it too: the fetch itself is unaffected
        // (it brings what the remote sends, by the clone's own filter), and nothing else is fetched behind it. git
        // before 2.45 ignores it: see `lazy_fetch_risk`.
        .env("GIT_NO_LAZY_FETCH", "1")
        // Objects as stored: a `refs/replace/` ref does not swap one object for another in what grove reads.
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        // grove's pathspecs mean what they say, whatever the person's environment asks of git's.
        .env_remove("GIT_LITERAL_PATHSPECS")
        .env_remove("GIT_GLOB_PATHSPECS")
        .env_remove("GIT_NOGLOB_PATHSPECS")
        .env_remove("GIT_ICASE_PATHSPECS")
        .env("GIT_PAGER", "cat")
        .env("LC_ALL", "C")
        .stdin(std::process::Stdio::null());
}

/// A repository grove reads: a checkout (`-C`) or a git dir (`--git-dir`).
#[derive(Clone, Copy)]
enum At<'a> {
    Checkout(&'a Path),
    GitDir(&'a Path),
}

impl At<'_> {
    fn git(self) -> Command {
        match self {
            At::Checkout(dir) => git(dir),
            At::GitDir(dir) => git_at(dir),
        }
    }

    fn path(self) -> PathBuf {
        match self {
            At::Checkout(dir) | At::GitDir(dir) => dir.to_path_buf(),
        }
    }
}

/// `git --version`'s version when it is older than 2.45 (`2.44`), or `unknown version` when it cannot be parsed;
/// `None` for 2.45 or later, and when git cannot be run (the read itself then says so). Read once per process.
fn old_git() -> Option<&'static str> {
    static OLD: OnceLock<Option<String>> = OnceLock::new();
    OLD.get_or_init(|| {
        let out = Command::new("git")
            .arg("--version")
            .env("LC_ALL", "C")
            .stdin(std::process::Stdio::null())
            .output()
            .ok()?;
        old_version(&String::from_utf8_lossy(&out.stdout))
    })
    .as_deref()
}

/// `git --version`'s output, as [`old_git`] reports it.
fn old_version(text: &str) -> Option<String> {
    let version = text.trim().strip_prefix("git version ").unwrap_or_default();
    let mut parts = version.split(['.', ' ']).map(str::parse::<u32>);
    match (parts.next(), parts.next()) {
        (Some(Ok(major)), Some(Ok(minor))) => {
            (major < 2 || (major == 2 && minor < 45)).then(|| format!("{major}.{minor}"))
        }
        _ => Some("of unknown version".to_string()),
    }
}

/// Why grove does not read objects in `at`, or `None` when it may. git before 2.45 ignores `GIT_NO_LAZY_FETCH`, so in
/// a partial clone (`extensions.partialClone`, or a `remote.*.promisor` that is true) a read of an object it lacks
/// could fetch it: grove reads none there. Whether `at` is one is read from its config (no object is read), once per
/// repository and process, and only with such a git.
fn lazy_fetch_risk(at: At) -> Result<Option<String>> {
    static PARTIAL: OnceLock<Mutex<HashMap<PathBuf, bool>>> = OnceLock::new();
    let Some(version) = old_git() else {
        return Ok(None);
    };
    let cache = PARTIAL.get_or_init(Mutex::default);
    let known = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&at.path())
        .copied();
    let partial = if let Some(partial) = known {
        partial
    } else {
        let mut cmd = at.git();
        cmd.args([
            "config",
            "--get-regexp",
            r"^(extensions\.partialclone|remote\..*\.promisor)$",
        ]);
        let out = run(cmd)?;
        let partial = out.status.success()
            && String::from_utf8_lossy(&out.stdout).lines().any(|line| {
                let (key, value) = line.split_once(' ').unwrap_or((line, ""));
                key == "extensions.partialclone"
                    || ["true", "yes", "on", "1"].contains(&value.to_ascii_lowercase().as_str())
            });
        cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(at.path(), partial);
        partial
    };
    Ok(partial.then(|| {
        format!(
            "not read: a partial clone, and git {version} could fetch into it (GIT_NO_LAZY_FETCH needs git 2.45)"
        )
    }))
}

/// Why grove reads no object in the checkout `dir`, when it does not ([`lazy_fetch_risk`]): for a source that would
/// otherwise say only which read failed.
pub fn not_read(dir: &Path) -> Result<Option<String>> {
    lazy_fetch_risk(At::Checkout(dir))
}

/// Run `cmd`, a read of objects in `at`, unless that could fetch ([`lazy_fetch_risk`]): then git is not run, and the
/// result is a failure (exit 128, as git's `fatal:`) whose message is the reason.
fn run_reading(at: At, cmd: Command) -> Result<Output> {
    if let Some(reason) = lazy_fetch_risk(at)? {
        use std::os::unix::process::ExitStatusExt;
        return Ok(Output {
            status: std::process::ExitStatus::from_raw(128 << 8),
            stdout: Vec::new(),
            stderr: reason.into_bytes(),
        });
    }
    run(cmd)
}

fn run(mut cmd: Command) -> Result<Output> {
    cmd.output().map_err(|e| {
        Error::new(format!("cannot run git: {e}")).try_("git --version (grove needs git on PATH)")
    })
}

/// Run git in `dir`, a read that may read objects, and return its stdout, or `None` when git fails (or is not run:
/// [`run_reading`]).
fn read(dir: &Path, args: &[&str]) -> Result<Option<String>> {
    let mut cmd = git(dir);
    cmd.args(args);
    Ok(stdout(&run_reading(At::Checkout(dir), cmd)?))
}

/// As [`read`], for a read of refs and config only, which never reads an object, so never fetches: it runs in a
/// partial clone with any git.
fn read_refs(dir: &Path, args: &[&str]) -> Result<Option<String>> {
    let mut cmd = git(dir);
    cmd.args(args);
    Ok(stdout(&run(cmd)?))
}

fn stdout(out: &Output) -> Option<String> {
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// What `git rev-parse` says about a directory that might be a checkout.
pub struct Probe {
    pub toplevel: PathBuf,
    pub common_dir: PathBuf,
}

/// Is `dir` the top of a checkout? `None` when it is not a checkout, or is inside one without being its top.
pub fn probe(dir: &Path) -> Result<Option<Probe>> {
    let Some(out) = read_refs(
        dir,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-common-dir",
        ],
    )?
    else {
        return Ok(None);
    };
    let mut lines = out.lines().map(|l| canonical(Path::new(l)));
    let (Some(toplevel), Some(common_dir)) = (lines.next(), lines.next()) else {
        return Ok(None);
    };
    Ok((toplevel == canonical(dir)).then_some(Probe { toplevel, common_dir }))
}

/// The worktree paths that `git worktree list` records, main checkout first. Missing ones are left out.
pub fn worktrees(dir: &Path) -> Result<Vec<PathBuf>> {
    let out = read_refs(dir, &["worktree", "list", "--porcelain"])?.unwrap_or_default();
    Ok(out
        .lines()
        .filter_map(|l| l.strip_prefix("worktree "))
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .map(|p| canonical(&p))
        .collect())
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    /// As written in git config, before `insteadOf`.
    pub url: String,
}

/// Remotes in config order, with their URLs as written.
pub fn remotes(dir: &Path) -> Result<Vec<Remote>> {
    let out = read_refs(dir, &["config", "--get-regexp", r"^remote\..*\.url$"])?.unwrap_or_default();
    Ok(out
        .lines()
        .filter_map(|line| {
            let (key, url) = line.split_once(' ')?;
            let name = key.strip_prefix("remote.")?.strip_suffix(".url")?;
            Some(Remote {
                name: name.to_string(),
                url: url.to_string(),
            })
        })
        .collect())
}

/// When the repository was last fetched, by anyone: the mtime of `FETCH_HEAD`.
///
/// git empties `FETCH_HEAD` when a fetch starts and fills it when one succeeds, so an empty file records only a
/// failed attempt, and counts as no fetch.
pub fn fetched_at(common_dir: &Path) -> Option<SystemTime> {
    let meta = std::fs::metadata(common_dir.join("FETCH_HEAD")).ok()?;
    if meta.len() == 0 {
        return None;
    }
    meta.modified().ok()
}

/// A checkout's branch, upstream and tree, from one `git status`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// `None` when HEAD is detached.
    pub branch: Option<String>,
    /// The commit HEAD names; `None` before the first commit.
    pub oid: Option<String>,
    /// The paths git reports as changed or untracked, in git's order.
    pub changed: Vec<String>,
    pub upstream: Option<Upstream>,
    pub tree: Tree,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Upstream {
    #[serde(rename = "ref")]
    pub name: String,
    /// `None` when the upstream branch is gone.
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct Tree {
    pub dirty: bool,
    pub staged: u32,
    pub modified: u32,
    pub untracked: u32,
    pub conflicted: u32,
}

pub fn status(dir: &Path) -> Result<std::result::Result<Status, String>> {
    let mut cmd = git(dir);
    cmd.args(["status", "--porcelain=v2", "--branch", "--untracked-files=normal"]);
    let out = run_reading(At::Checkout(dir), cmd)?;
    if !out.status.success() {
        return Ok(Err(first_line(&out.stderr)));
    }
    Ok(Ok(parse_status(&String::from_utf8_lossy(&out.stdout))))
}

fn parse_status(text: &str) -> Status {
    let mut status = Status::default();
    let mut ab = None;
    for line in text.lines() {
        if let Some(oid) = line.strip_prefix("# branch.oid ") {
            status.oid = (oid != "(initial)").then(|| oid.to_string());
        } else if let Some(head) = line.strip_prefix("# branch.head ") {
            status.branch = (head != "(detached)").then(|| head.to_string());
        } else if let Some(name) = line.strip_prefix("# branch.upstream ") {
            status.upstream = Some(Upstream {
                name: name.to_string(),
                ahead: None,
                behind: None,
                gone: true,
            });
        } else if let Some(counts) = line.strip_prefix("# branch.ab ") {
            let mut parts = counts
                .split(' ')
                .map(|n| n.trim_start_matches(['+', '-']).parse().ok());
            ab = Some((parts.next().flatten(), parts.next().flatten()));
        } else {
            if let Some(path) = changed_path(line) {
                status.changed.push(path.to_string());
            }
            let tree = &mut status.tree;
            match line.as_bytes() {
                [b'1' | b'2', b' ', x, y, ..] => {
                    tree.staged += u32::from(*x != b'.');
                    tree.modified += u32::from(*y != b'.');
                }
                [b'u', ..] => tree.conflicted += 1,
                [b'?', ..] => tree.untracked += 1,
                _ => {}
            }
        }
    }
    if let (Some(upstream), Some((ahead, behind))) = (&mut status.upstream, ab) {
        upstream.ahead = ahead;
        upstream.behind = behind;
        upstream.gone = false;
    }
    let t = &mut status.tree;
    t.dirty = t.staged + t.modified + t.untracked + t.conflicted > 0;
    status
}

/// The path a porcelain v2 entry line names (for a rename, the new path).
fn changed_path(line: &str) -> Option<&str> {
    let fields = match line.as_bytes().first()? {
        b'1' => 9,
        b'2' => 10,
        b'u' => 11,
        b'?' => 2,
        _ => return None,
    };
    let path = line.splitn(fields, ' ').nth(fields - 1)?;
    path.split('\t').next()
}

/// A commit and its committer time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub sha: String,
    pub time: SystemTime,
}

/// The commit `rev` names (`HEAD`, `@{u}`), with its committer time; `None` when it names none.
pub fn commit(dir: &Path, rev: &str) -> Result<Option<Commit>> {
    let Some(out) = read(dir, &["log", "-1", "--format=%H %ct", rev, "--"])? else {
        return Ok(None);
    };
    let mut parts = out.split_whitespace();
    let (Some(sha), Some(secs)) = (parts.next(), parts.next().and_then(|t| t.parse().ok())) else {
        return Ok(None);
    };
    Ok(Some(Commit {
        sha: sha.to_string(),
        time: SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs),
    }))
}

/// When the newest commit of `rev` that touches `path` was made (`git log -1 --format=%ct REV -- PATH`).
pub fn path_committed(dir: &Path, rev: &str, path: &str) -> Result<Option<SystemTime>> {
    let out = read(dir, &["log", "-1", "--format=%ct", rev, "--", path])?;
    Ok(out
        .and_then(|o| o.trim().parse().ok())
        .map(|secs| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs)))
}

/// What one `git fetch REMOTE` did.
pub struct Fetch {
    /// The refs it moved, shortened: a branch's without `refs/remotes/` (`origin/main`), a notes ref without `refs/`
    /// (`notes/remotes/origin/facts/check-1`).
    pub updated: Vec<String>,
}

/// `git fetch REMOTE`: the one command grove runs that changes anything, and only remote-tracking refs.
/// Prompts are off, so a remote that needs a password fails instead of waiting. `Err` is git's message.
///
/// Beside the branches it fetches the remote's facts notes (commit facts §3), with
/// `-c remote.REMOTE.fetch=+refs/notes/facts/*:refs/notes/remotes/REMOTE/facts/*`. `remote.*.fetch` is multi-valued,
/// so a `-c` value is added to the refspecs the repository configures, for this one fetch: branches update exactly
/// as before, and the config is never edited. (A refspec given as an argument would replace the configured ones
/// instead.) The destination is under `refs/notes/remotes/`, so the local `refs/notes/facts/*`, which may hold
/// lines not yet pushed, are never touched. A remote with no notes refs matches nothing, which is not an error.
/// git splits a config key at its first and last dot, so a remote name with dots or slashes works. (A remote with no
/// `remote.R.fetch` of its own fetched only its `HEAD` into `FETCH_HEAD`; with the notes refspec it fetches the notes
/// alone.)
pub fn fetch(dir: &Path, remote: &str) -> Result<std::result::Result<Fetch, String>> {
    let notes = format!("remote.{remote}.fetch=+refs/notes/facts/*:refs/notes/remotes/{remote}/facts/*");
    let mut cmd = git(dir);
    cmd.args([
        "-c",
        "gc.auto=0",
        "-c",
        "maintenance.auto=false",
        "-c",
        &notes,
        "fetch",
        "--porcelain",
        "--",
        remote,
    ]);
    let out = run(cmd)?;
    if !out.status.success() {
        return Ok(Err(first_line(&out.stderr)));
    }
    let updated = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.starts_with('='))
        .filter_map(|l| l.rsplit(' ').next())
        .map(|r| {
            r.strip_prefix("refs/remotes/")
                .or_else(|| r.strip_prefix("refs/"))
                .unwrap_or(r)
                .to_string()
        })
        .collect();
    Ok(Ok(Fetch { updated }))
}

/// The commit `rev` names, in `dir`.
pub fn rev_parse(dir: &Path, rev: &str) -> Result<Option<String>> {
    Ok(read(dir, &["rev-parse", "--verify", "--quiet", rev])?.map(|s| s.trim().to_string()))
}

/// Whether `ancestor` is an ancestor of (or the same commit as) `of` (`git merge-base --is-ancestor`).
pub fn is_ancestor(dir: &Path, ancestor: &str, of: &str) -> Result<bool> {
    Ok(read(dir, &["merge-base", "--is-ancestor", ancestor, of])?.is_some())
}

/// Whether commit `oid`, an ancestor of `of`, is on `of`'s first-parent history: `git rev-list --first-parent
/// --parents OF ^OID` walks that history down to the first commit `oid` reaches, and `oid` is on it when it is the
/// first parent of the last commit listed. Its cost is that walk's length: the default branch's commits since `oid`.
pub fn on_first_parent(dir: &Path, oid: &str, of: &str) -> Result<Option<bool>> {
    let not = format!("^{oid}");
    Ok(
        read(dir, &["rev-list", "--first-parent", "--parents", of, &not, "--"])?.map(|out| {
            out.lines()
                .last()
                .and_then(|line| line.split_whitespace().nth(1))
                .is_some_and(|parent| parent == oid)
        }),
    )
}

/// Whether `rev` names a commit this repository has (`git rev-parse --verify REV^{commit}`).
pub fn has_commit(dir: &Path, rev: &str) -> Result<bool> {
    Ok(rev_parse(dir, &format!("{rev}^{{commit}}"))?.is_some())
}

/// The paths `head` changes since it left `base` (`git diff --name-only BASE...HEAD`), or `None` when git cannot
/// read them (a commit it does not have).
pub fn changed_paths(dir: &Path, base: &str, head: &str) -> Result<Option<Vec<String>>> {
    Ok(read(
        dir,
        &[
            "diff",
            "--no-renames",
            "--name-only",
            &format!("{base}...{head}"),
            "--",
        ],
    )?
    .map(|out| out.lines().map(str::to_string).collect()))
}

/// The branch `refs/remotes/REMOTE/HEAD` points to (the remote's default branch, as of the clone or
/// `git remote set-head`), or `None` when git does not know it.
pub fn remote_head(dir: &Path, remote: &str) -> Result<Option<String>> {
    let prefix = format!("refs/remotes/{remote}/");
    Ok(read(dir, &["symbolic-ref", "--quiet", &format!("{prefix}HEAD")])?
        .and_then(|s| s.trim().strip_prefix(&prefix).map(str::to_string))
        .filter(|b| !b.is_empty()))
}

/// The contents of `path` at `rev` (`git show REV:PATH`), or `None` when it is not there.
pub fn show(dir: &Path, rev: &str, path: &str) -> Result<Option<String>> {
    read(dir, &["show", &format!("{rev}:{path}")])
}

/// A tag named `v*`: its name, the commit it points to, and whether it carries a signature (an annotated tag
/// with a PGP or SSH signature block). The signature is not verified here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub commit: String,
    pub signed: bool,
}

/// The repository's local `v*` tags (`git for-each-ref refs/tags/v*`): no network.
pub fn tags(dir: &Path) -> Result<Vec<Tag>> {
    tags_at(dir, "refs/tags/v*")
}

/// The local tag `name`, when there is one: no network.
pub fn tag(dir: &Path, name: &str) -> Result<Option<Tag>> {
    Ok(tags_at(dir, &format!("refs/tags/{name}"))?
        .into_iter()
        .find(|t| t.name == name))
}

fn tags_at(dir: &Path, pattern: &str) -> Result<Vec<Tag>> {
    let format = "%(refname:strip=2)%09%(objecttype)%09%(objectname)%09%(*objectname)%09\
                  %(if)%(contents:signature)%(then)signed%(end)";
    let Some(out) = read(dir, &["for-each-ref", &format!("--format={format}"), pattern])? else {
        return Ok(Vec::new());
    };
    Ok(out
        .lines()
        .filter_map(|line| {
            let mut f = line.split('\t');
            let (name, kind, object, peeled, signed) =
                (f.next()?, f.next()?, f.next()?, f.next()?, f.next()?);
            let commit = match kind {
                "commit" => object,
                "tag" if !peeled.is_empty() => peeled,
                _ => return None,
            };
            Some(Tag {
                name: name.to_string(),
                commit: commit.to_string(),
                signed: kind == "tag" && signed == "signed",
            })
        })
        .collect())
}

/// How many commits `rev-list --count RANGE` counts; `None` when git cannot read the range.
pub fn count(dir: &Path, range: &str) -> Result<Option<u64>> {
    Ok(read(dir, &["rev-list", "--count", range, "--"])?.and_then(|out| out.trim().parse().ok()))
}

/// The number of non-merge commits in `range`.
pub fn count_no_merges(dir: &Path, range: &str) -> Result<Option<u64>> {
    Ok(read(dir, &["rev-list", "--count", "--no-merges", range, "--"])?
        .and_then(|out| out.trim().parse().ok()))
}

/// The refs matching `pattern` (`refs/remotes/origin/agent/release-*`), shortened (`origin/agent/release-1.2.0`).
pub fn refs(dir: &Path, pattern: &str) -> Result<Vec<String>> {
    Ok(
        read_refs(dir, &["for-each-ref", "--format=%(refname:short)", pattern])?
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect(),
    )
}

/// The submodule paths `dir`'s index records (its gitlinks, mode `160000`), in the index's order; `None` when git
/// cannot read the index.
pub fn gitlinks(dir: &Path) -> Result<Option<Vec<String>>> {
    Ok(read(dir, &["ls-files", "--stage", "-z"])?.map(|out| {
        out.split('\0')
            .filter_map(|entry| {
                let (meta, path) = entry.split_once('\t')?;
                meta.starts_with("160000 ").then(|| path.to_string())
            })
            .collect()
    }))
}

/// Whether `dir`'s tree is clean for `git worktree remove --force`: no staged, modified or untracked file, nor
/// any in its own submodules (`status --porcelain=v2 --untracked-files=normal --ignore-submodules=none` prints
/// nothing). Ignored files do not count. `None` when git cannot tell.
pub fn clean(dir: &Path) -> Result<Option<bool>> {
    Ok(read(
        dir,
        &[
            "status",
            "--porcelain=v2",
            "--untracked-files=normal",
            "--ignore-submodules=none",
        ],
    )?
    .map(|out| out.trim().is_empty()))
}

/// The git dir of the checkout `dir` (`rev-parse --absolute-git-dir`): for a linked worktree,
/// `.git/worktrees/NAME`, under which its submodules' git dirs live (`modules/NAME`).
pub fn absolute_git_dir(dir: &Path) -> Result<Option<PathBuf>> {
    Ok(read_refs(dir, &["rev-parse", "--absolute-git-dir"])?.map(|out| PathBuf::from(out.trim())))
}

/// The git dirs `submodule.<name>.gitdir` names in `dir`'s config, as written (`config --get-regexp`). Empty when
/// none is set.
pub fn submodule_git_dirs(dir: &Path) -> Result<Vec<String>> {
    let out = read_refs(dir, &["config", "--get-regexp", r"^submodule\..*\.gitdir$"])?.unwrap_or_default();
    Ok(out
        .lines()
        .filter_map(|line| line.split_once(' ').map(|(_, v)| v.to_string()))
        .collect())
}

/// Whether deleting a git dir loses nothing: every commit it can reach is on a remote-tracking branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Published {
    Yes,
    /// It has linked worktrees of its own (`worktrees/` is not empty).
    Worktrees,
    /// `HEAD` names no commit, and is not an unborn branch.
    HeadUnreadable,
    /// `HEAD` is this commit, on no remote-tracking branch.
    Head(String),
    /// It has a stash (`refs/stash`).
    Stash,
    /// A ref or reflog other than a remote-tracking branch reaches this commit, which no remote-tracking branch does.
    Commit(String),
    /// git could not tell.
    Unreadable,
}

/// Whether the git dir `git_dir` holds nothing a deletion would lose, read with `--git-dir`. It does not when it has
/// worktrees of its own; when its `HEAD` cannot be read (an unborn branch, `symbolic-ref` naming a ref that is not
/// there, is fine); when `HEAD` is on no remote-tracking branch (`for-each-ref --contains HEAD --count=1
/// refs/remotes` prints nothing); when it has a stash; or when any ref or reflog reaches a commit that no
/// remote-tracking branch does (`rev-list -n1 --all --reflog --not --remotes` prints one). Only `refs/remotes`
/// counts: a tag in a submodule's git dir is deleted with it.
pub fn published(git_dir: &Path) -> Result<Published> {
    if std::fs::read_dir(git_dir.join("worktrees")).is_ok_and(|mut d| d.next().is_some()) {
        return Ok(Published::Worktrees);
    }
    let read = |args: &[&str]| -> Result<Option<String>> {
        let mut cmd = git_at(git_dir);
        cmd.args(args);
        let out = run_reading(At::GitDir(git_dir), cmd)?;
        Ok(out
            .status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()))
    };
    let head = read(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?;
    if head.is_none() {
        // Unborn: HEAD names a branch that is not there yet. Anything else is unreadable.
        let Some(branch) = read(&["symbolic-ref", "--quiet", "HEAD"])?.filter(|b| !b.is_empty()) else {
            return Ok(Published::HeadUnreadable);
        };
        let refs = read(&["for-each-ref", "--format=%(refname)", &branch])?;
        if refs.is_none_or(|r| !r.is_empty()) {
            return Ok(Published::HeadUnreadable);
        }
    }
    if let Some(head) = head {
        match read(&["for-each-ref", "--contains", "HEAD", "--count=1", "refs/remotes"])? {
            None => return Ok(Published::Unreadable),
            Some(line) if line.is_empty() => return Ok(Published::Head(head)),
            Some(_) => {}
        }
    }
    if read(&["rev-parse", "--verify", "--quiet", "refs/stash"])?.is_some() {
        return Ok(Published::Stash);
    }
    match read(&["rev-list", "-n1", "--all", "--reflog", "--not", "--remotes"])? {
        None => Ok(Published::Unreadable),
        Some(commit) if !commit.is_empty() => Ok(Published::Commit(commit)),
        Some(_) => Ok(Published::Yes),
    }
}

/// The top of the checkout `dir` is in (`None` outside one).
pub fn toplevel(dir: &Path) -> Result<Option<PathBuf>> {
    Ok(
        read_refs(dir, &["rev-parse", "--path-format=absolute", "--show-toplevel"])?
            .map(|out| canonical(Path::new(out.trim()))),
    )
}

/// The files under `prefix` (a path relative to the checkout's top) in the tree of `rev`, as paths from the top.
pub fn ls_tree(top: &Path, rev: &str, prefix: &Path) -> Result<Vec<String>> {
    let prefix = prefix.to_string_lossy();
    let mut args = vec!["ls-tree", "-r", "--name-only", "-z", rev, "--"];
    if !prefix.is_empty() {
        args.push(&prefix);
    }
    Ok(read(top, &args)?
        .unwrap_or_default()
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect())
}

/// One entry of a tree listing (`git ls-tree -r -z`): a file at a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    /// `100644`, `100755` (regular files), `120000` (a symlink), `160000` (a submodule).
    pub mode: String,
    pub oid: String,
    pub path: String,
}

impl TreeEntry {
    pub fn regular_file(&self) -> bool {
        self.mode == "100644" || self.mode == "100755"
    }
}

/// Every file in `rev`'s tree (`git ls-tree -r -z --full-tree REV`), with object ids: no sizes, so no object but the
/// trees is read. `None` when git fails (no such commit).
pub fn tree_entries(top: &Path, rev: &str) -> Result<Option<Vec<TreeEntry>>> {
    let Some(out) = read(top, &["ls-tree", "-r", "-z", "--full-tree", rev, "--"])? else {
        return Ok(None);
    };
    Ok(Some(
        out.split('\0')
            .filter_map(|record| {
                let (meta, path) = record.split_once('\t')?;
                let mut meta = meta.split_whitespace();
                let mode = meta.next()?.to_string();
                let _kind = meta.next()?;
                let oid = meta.next()?.to_string();
                Some(TreeEntry {
                    mode,
                    oid,
                    path: path.to_string(),
                })
            })
            .collect(),
    ))
}

/// An object's size in bytes (`git cat-file -s OID`), or `None` when git cannot read it.
pub fn object_size(top: &Path, oid: &str) -> Result<Option<u64>> {
    Ok(read(top, &["cat-file", "-s", oid])?.and_then(|s| s.trim().parse().ok()))
}

/// The exact bytes of the blob `oid` (`git cat-file blob OID`), or `None` when git cannot read it.
pub fn blob_by_id(top: &Path, oid: &str) -> Result<Option<Vec<u8>>> {
    let mut cmd = git(top);
    cmd.args(["cat-file", "blob", oid]);
    let out = run_reading(At::Checkout(top), cmd)?;
    Ok(out.status.success().then_some(out.stdout))
}

/// The last commit reachable from `HEAD` that changed a path matching `pathspec` (`git log -1 --format='%H %ct'
/// --no-show-signature HEAD -- PATHSPEC`): its id and committer time; `None` when no commit did. An error when git
/// fails (no `HEAD` commit) or prints what is not that.
pub fn last_change(dir: &Path, pathspec: &str) -> Result<std::result::Result<Option<Commit>, String>> {
    let what = || format!("git log HEAD -- {pathspec} in {}", dir.display());
    let Some(out) = read(
        dir,
        &[
            "log",
            "-1",
            "--no-show-signature",
            "--format=%H %ct",
            "HEAD",
            "--",
            pathspec,
        ],
    )?
    else {
        return Ok(Err(format!("{} failed", what())));
    };
    let line = out.trim();
    if line.is_empty() {
        return Ok(Ok(None));
    }
    let mut parts = line.split(' ');
    let parsed = match (
        parts.next(),
        parts.next().and_then(|t| t.parse().ok()),
        parts.next(),
    ) {
        (Some(sha), Some(secs), None) => Some(Commit {
            sha: sha.to_string(),
            time: SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs),
        }),
        _ => None,
    };
    Ok(parsed
        .ok_or_else(|| format!("{} printed {line:?}", what()))
        .map(Some))
}

/// The shallow boundary commits of a shallow clone (`$GIT_DIR/shallow`, read as a file); none in a full clone.
pub fn shallow_boundaries(dir: &Path) -> Result<Vec<String>> {
    let Some(path) = read_refs(
        dir,
        &["rev-parse", "--path-format=absolute", "--git-path", "shallow"],
    )?
    else {
        return Ok(Vec::new());
    };
    Ok(std::fs::read_to_string(path.trim())
        .map(|text| text.lines().map(str::to_string).collect())
        .unwrap_or_default())
}

/// Whether `HEAD` is unborn: it names a branch that does not exist yet (a repository with no commit). A `HEAD` that
/// names a broken ref, or one git cannot read at all, is not (`git show-ref` exits 1 only for a missing ref).
pub fn head_unborn(dir: &Path) -> Result<bool> {
    let Some(branch) = read(dir, &["symbolic-ref", "-q", "HEAD"])? else {
        return Ok(false);
    };
    let mut cmd = git(dir);
    cmd.args(["show-ref", "--verify", "-q", branch.trim()]);
    Ok(run_reading(At::Checkout(dir), cmd)?.status.code() == Some(1))
}

/// The exact bytes of `path` at `rev` (`git cat-file blob REV:PATH`), or `None` when it is not there.
pub fn blob(top: &Path, rev: &str, path: &str) -> Result<Option<Vec<u8>>> {
    let mut cmd = git(top);
    cmd.args(["cat-file", "blob", &format!("{rev}:{path}")]);
    let out = run_reading(At::Checkout(top), cmd)?;
    Ok(out.status.success().then_some(out.stdout))
}

/// A config value as git resolves it outside any repository (system, global, and the environment's), run from
/// `/`, so no repository's own config can redirect it. `None` when unset.
pub fn config_get(key: &str) -> Result<Option<String>> {
    Ok(read_refs(Path::new("/"), &["config", "--get", key])?
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty()))
}

/// Does the working tree's `path` differ from HEAD?
pub fn differs_from_head(dir: &Path, path: &str) -> Result<bool> {
    let mut cmd = git(dir);
    cmd.args(["diff", "--quiet", "HEAD", "--", path]);
    Ok(run_reading(At::Checkout(dir), cmd)?.status.code() == Some(1))
}

/// git's first message line, without `fatal: ` or `error: `.
fn first_line(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("git failed");
    line.strip_prefix("fatal: ")
        .or_else(|| line.strip_prefix("error: "))
        .unwrap_or(line)
        .to_string()
}

/// `path` with symlinks resolved, or as given when it cannot be.
pub fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// Every facts notes ref (`refs/notes/facts/*` and `refs/notes/remotes/*`), as `(commit, refname)` in ref order
/// (`git for-each-ref --format='%(objectname) %(refname)'`); `None` when git fails.
pub fn notes_refs(dir: &Path) -> Result<Option<Vec<(String, String)>>> {
    let Some(out) = read(
        dir,
        &[
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/notes/facts/",
            "refs/notes/remotes/",
        ],
    )?
    else {
        return Ok(None);
    };
    Ok(Some(
        out.lines()
            .filter_map(|l| l.split_once(' '))
            .map(|(oid, name)| (oid.to_string(), name.to_string()))
            .collect(),
    ))
}

/// The blob of the note on `object` in the notes ref `notes_ref` (`git notes --ref REF list OBJECT`): `Ok(None)` when
/// there is no note; `Err` is git's message for any other failure. Reads only (`list` never writes).
pub fn note_blob(
    dir: &Path,
    notes_ref: &str,
    object: &str,
) -> Result<std::result::Result<Option<String>, String>> {
    let mut cmd = git(dir);
    cmd.args(["notes", "--ref", notes_ref, "list", object]);
    let out = run_reading(At::Checkout(dir), cmd)?;
    if out.status.success() {
        let blob = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return Ok(Ok((!blob.is_empty()).then_some(blob)));
    }
    let message = first_line(&out.stderr);
    if message.starts_with("no note found for object") {
        return Ok(Ok(None));
    }
    Ok(Err(message))
}

/// The remote `branch`'s upstream names (`git for-each-ref --format=%(upstream:remotename) refs/heads/BRANCH`), from
/// the config, not a status; `None` when the branch is missing or has no upstream.
pub fn upstream_remote(dir: &Path, branch: &str) -> Result<Option<String>> {
    let out = read_refs(
        dir,
        &[
            "for-each-ref",
            "--format=%(upstream:remotename)",
            &format!("refs/heads/{branch}"),
        ],
    )?;
    Ok(out.map(|o| o.trim().to_string()).filter(|name| !name.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_porcelain_v2() {
        let text = "# branch.oid abc\n# branch.head main\n# branch.upstream origin/main\n# branch.ab +2 -1\n\
                    1 .M N... 100644 100644 100644 a b README\n1 A. N... 0 100644 100644 0 b new\n\
                    u UU N... 1 2 3 4 a b c conflict\n? notes.txt\n";
        let status = parse_status(text);
        assert_eq!(status.branch.as_deref(), Some("main"));
        assert_eq!(status.oid.as_deref(), Some("abc"));
        assert_eq!(status.changed, ["README", "new", "conflict", "notes.txt"]);
        assert_eq!(
            status.upstream,
            Some(Upstream {
                name: "origin/main".into(),
                ahead: Some(2),
                behind: Some(1),
                gone: false
            })
        );
        assert_eq!(
            status.tree,
            Tree {
                dirty: true,
                staged: 1,
                modified: 1,
                untracked: 1,
                conflicted: 1
            }
        );
    }

    #[test]
    fn git_before_2_45_is_old() {
        assert_eq!(old_version("git version 2.44.0\n").as_deref(), Some("2.44"));
        assert_eq!(
            old_version("git version 2.39.5 (Apple Git-154)\n").as_deref(),
            Some("2.39")
        );
        assert_eq!(old_version("git version 1.8.3.1\n").as_deref(), Some("1.8"));
        assert_eq!(old_version("git version 2.45.0\n"), None);
        assert_eq!(old_version("git version 2.56.0.windows.1\n"), None);
        assert_eq!(old_version("git version 3.0\n"), None);
        assert_eq!(old_version("git version 2.45.0-rc0\n"), None);
        assert_eq!(
            old_version("something else").as_deref(),
            Some("of unknown version")
        );
    }

    #[test]
    fn a_gone_upstream_has_no_counts() {
        let status = parse_status("# branch.head (detached)\n# branch.upstream origin/x\n");
        assert_eq!(status.branch, None);
        assert!(status.upstream.unwrap().gone);
    }
}
