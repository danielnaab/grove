//! Land, and Land and tag, on a pull request (G2.1 slice 2; `docs/concepts/inbox.md` §14).
//!
//! An agent's pull request is its request: Land is a plain fast-forward of the base branch to the head grove read
//! from the forge, `git -C REPO fetch REMOTE`, then `git -C REPO push REMOTE SHA:refs/heads/BASE` (class `push`, a
//! fresh `y`). It is pinned to that SHA, so a head that moved since is not what lands, and git itself refuses a
//! push that is not a fast-forward. grove never calls a forge's write API; the forge marks the pull request merged
//! when its commit reaches the base branch.
//!
//! Before offering it, grove says what it can see locally, as of the last fetch: CI at the head (from the forge),
//! whether the head touches authority paths (`AGENTS.md`, `CLAUDE.md`, `.claude/`, `.pi/`, `.github/`,
//! `.forgejo/`), and whether it is a fast-forward (the base is an ancestor of the head). Both are read with git from
//! the head commit, so they are exact for the SHA that lands, and unknown until a fetch brings it.
//!
//! On `agent/release-X.Y.Z`, Land and tag adds what `tuteur release check` publishes: grove runs the check (read
//! only) and, when its result is `pass`, the steps are Land, the check again (so a failure stops before any tag),
//! then tuteur's own steps with tuteur's classes (a signed tag is `sign`, its push `push`). Without the check (no
//! tuteur, or one without `release check`) the item says so and offers Land alone.

use std::path::Path;

use serde_json::{Value, json};

use crate::context::Context;
use crate::sources::Sources;
use crate::step::{Class, Step};

/// What a pull request's head may do here.
pub struct Land {
    /// The `land` fact: remote, base, head, CI, fast-forward, authority paths, the release check.
    pub fact: Value,
    /// Fetch, then push the head to the base branch.
    pub steps: Vec<Step>,
    /// Land and tag: the version, and the steps (Land, the check, tuteur's steps), when tuteur's check says `pass`.
    pub tag: Option<(String, Vec<Step>)>,
    /// Which key signs the tag, in words.
    pub signer: Option<String>,
    /// CI is green at the head, it is a fast-forward, and it touches no authority path: Land is Enter's action.
    pub ready: bool,
}

/// The pull request's head, as the forge gave it.
pub struct Head<'a> {
    /// The head branch (`agent/release-0.4.2`).
    pub branch: &'a str,
    pub sha: &'a str,
    pub base: &'a str,
    /// CI's state at the head: `success`, `failure`, `pending`, `unknown`.
    pub ci: &'a str,
}

/// Paths an agent's change to which needs a person's eyes: the agents' instructions, the forges' workflows, and
/// grants and signers in any directory (`grants.json`, `allowed_signers`; reserved-steps note §1.1).
pub fn authority(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    matches!(
        name,
        "AGENTS.md" | "CLAUDE.md" | "grants.json" | "allowed_signers"
    ) || [".claude/", ".pi/", ".github/", ".forgejo/"]
        .iter()
        .any(|dir| path.starts_with(dir))
}

/// The version an `agent/release-X.Y.Z` branch names.
pub fn release_version(branch: &str) -> Option<String> {
    let version = branch.strip_prefix("agent/release-")?.trim_start_matches('v');
    crate::pins::version(&format!("v{version}"))?;
    Some(version.to_string())
}

/// The authority paths a head touches against its base (`git diff --name-only BASE...SHA`, as of the last fetch),
/// or `None` when it is unknown: the head or the base is not here yet.
pub fn authority_paths(path: &Path, remote: &str, base: &str, sha: &str) -> Option<Vec<String>> {
    if sha.is_empty() || base.is_empty() {
        return None;
    }
    let base_ref = format!("refs/remotes/{remote}/{base}");
    let have = crate::git::has_commit(path, sha).unwrap_or(false);
    let have_base = crate::git::has_commit(path, &base_ref).unwrap_or(false);
    if !(have && have_base) {
        return None;
    }
    let paths = crate::git::changed_paths(path, &base_ref, sha).ok().flatten()?;
    Some(paths.into_iter().filter(|p| authority(p)).collect())
}

/// Land (and Land and tag) for a pull request whose repository is checked out at `path` with `remote`; `None` when
/// grove has no SHA to pin to.
pub fn plan(ctx: &Context, path: &Path, remote: &str, head: &Head) -> Option<Land> {
    if head.sha.is_empty() || head.base.is_empty() {
        return None;
    }
    let dir = path.display().to_string();
    let base_ref = format!("refs/remotes/{remote}/{}", head.base);
    let have = crate::git::has_commit(path, head.sha).unwrap_or(false);
    let have_base = crate::git::has_commit(path, &base_ref).unwrap_or(false);
    let fast_forward = (have && have_base)
        .then(|| crate::git::is_ancestor(path, &base_ref, head.sha).ok())
        .flatten();
    let authority_paths = authority_paths(path, remote, head.base, head.sha);
    let land = vec![
        Step::run(["git", "-C", &dir, "fetch", remote], path, Class::Local),
        Step::run(
            [
                "git".to_string(),
                "-C".into(),
                dir.clone(),
                "push".into(),
                remote.into(),
                format!("{}:refs/heads/{}", head.sha, head.base),
            ],
            path,
            Class::Push,
        ),
    ];

    let mut release = Value::Null;
    let mut tag = None;
    let mut signer = None;
    if let Some(version) = release_version(head.branch) {
        let check = Sources::pins_only().release_check(ctx, path, &version, head.sha);
        release = match &check.value {
            Ok(c) => json!({ "version": version, "verdict": c.verdict, "reasons": c.reasons }),
            Err(why) => json!({ "version": version, "verdict": "unavailable", "why": why }),
        };
        if let Some(check) = check.value.as_ref().ok().filter(|c| c.ok() && !c.next.is_empty()) {
            let key = person_key();
            signer = Some(signer_note(ctx, key.as_deref()));
            let mut steps = land.clone();
            steps.push(Step::run(
                ["tuteur", "release", "check", "-C", &dir, &version, head.sha],
                path,
                Class::Read,
            ));
            steps.extend(check.next.iter().map(|s| with_key(s, key.as_deref())));
            tag = Some((version, steps));
        }
    }
    let ready = head.ci == "success"
        && fast_forward == Some(true)
        && authority_paths.as_ref().is_some_and(Vec::is_empty);
    let fact = json!({
        "remote": remote,
        "base": head.base,
        "head": head.branch,
        "head_sha": head.sha,
        "ci": head.ci,
        "fast_forward": fast_forward,
        "authority_paths": authority_paths,
        "as_of": "the last fetch",
        "release": release,
        "signer": signer,
    });
    Some(Land {
        fact,
        steps: land,
        tag,
        signer,
        ready,
    })
}

/// A security key in the person's ssh agent (`ssh-add -L`): its public key line, when there is one. A
/// `YubiKey`'s key is `sk-ssh-ed25519@openssh.com`. Only public keys are read; without an agent, or `ssh-add`, none.
fn person_key() -> Option<String> {
    std::env::var_os("SSH_AUTH_SOCK").filter(|s| !s.is_empty())?;
    let ssh_add = crate::sources::on_path("ssh-add")?;
    let out = std::process::Command::new(ssh_add)
        .arg("-L")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find(|l| l.starts_with("sk-ssh-ed25519@openssh.com "))
        .map(|l| l.trim().to_string())
}

/// Which key signs the tag, for the dialog: the person key (the security key in the agent), else git's signing key
/// (the routine key).
fn signer_note(ctx: &Context, person: Option<&str>) -> String {
    if let Some(key) = person {
        let mut words = key.split_whitespace();
        let kind = words.next().unwrap_or_default();
        let blob = words.next().unwrap_or_default();
        let comment: Vec<&str> = words.collect();
        let tail: String = blob
            .chars()
            .rev()
            .take(8)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let comment = if comment.is_empty() {
            String::new()
        } else {
            format!(" {}", comment.join(" "))
        };
        return format!("the person key: the security key in your ssh agent ({kind} …{tail}{comment})");
    }
    match super::plans::signing_key(ctx) {
        Ok(path) => format!(
            "git's signing key ({}): no security key in your ssh agent, so the routine key",
            ctx.tilde(&path)
        ),
        Err(why) => format!("git's signing key, which is not usable: {why}"),
    }
}

/// tuteur's tag step, signed with the person key when there is one: `git -c gpg.format=ssh -c
/// user.signingkey=key::KEY tag -s …`, shown as it runs. Other steps as tuteur published them.
fn with_key(step: &Step, key: Option<&str>) -> Step {
    let (Some(key), Step::Run { argv, cwd, class }) = (key, step) else {
        return step.clone();
    };
    // git's subcommand: the first word after git's own options (`-C DIR`, `-c KEY=VALUE`). tuteur publishes
    // `git tag -s -m MSG TAG SHA`, run in its cwd.
    let mut i = 1;
    while argv.get(i).is_some_and(|a| a.starts_with('-')) {
        i += if matches!(argv[i].as_str(), "-C" | "-c") {
            2
        } else {
            1
        };
    }
    let signs_tag = argv.first().is_some_and(|a| a == "git")
        && argv.get(i).is_some_and(|a| a == "tag")
        && argv[i..].iter().any(|a| a == "-s" || a == "--sign");
    if !signs_tag {
        return step.clone();
    }
    let mut words = vec![
        argv[0].clone(),
        "-c".into(),
        "gpg.format=ssh".into(),
        "-c".into(),
        format!("user.signingkey=key::{key}"),
    ];
    words.extend(argv[1..].iter().cloned());
    Step::run(words, cwd, *class)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authority_paths() {
        for path in [
            "AGENTS.md",
            "docs/AGENTS.md",
            "CLAUDE.md",
            ".claude/settings.json",
            ".pi/settings.json",
            ".github/workflows/ci.yml",
            ".forgejo/workflows/ci.yml",
            "grants.json",
            "kits/pot/grants.json",
            "allowed_signers",
            ".config/git/allowed_signers",
        ] {
            assert!(authority(path), "{path}");
        }
        for path in [
            "README.md",
            "src/github.rs",
            "docs/.github-notes.md",
            "AGENTS.md.bak",
            "grants.json.example",
            "docs/allowed_signers.md",
        ] {
            assert!(!authority(path), "{path}");
        }
    }

    #[test]
    fn release_branches() {
        assert_eq!(release_version("agent/release-0.4.2").as_deref(), Some("0.4.2"));
        assert_eq!(release_version("agent/release-v1.0.0").as_deref(), Some("1.0.0"));
        assert_eq!(release_version("agent/release-verify"), None);
        assert_eq!(release_version("agent/docs"), None);
    }

    #[test]
    fn the_person_key_signs_the_tag_step_only() {
        let cwd = Path::new("/r");
        let tag = Step::run(
            ["git", "tag", "-s", "-m", "page-rules v1.0.0", "v1.0.0", "abc"],
            cwd,
            Class::Sign,
        );
        let push = Step::run(["git", "push", "origin", "refs/tags/v1.0.0"], cwd, Class::Push);
        let key = "sk-ssh-ed25519@openssh.com AAAAkey daniel@yubikey";
        let Step::Run { argv, class, .. } = with_key(&tag, Some(key)) else {
            panic!("a run step")
        };
        assert_eq!(
            argv[..5],
            [
                "git",
                "-c",
                "gpg.format=ssh",
                "-c",
                &format!("user.signingkey=key::{key}")
            ]
        );
        assert_eq!(
            argv[5..],
            ["tag", "-s", "-m", "page-rules v1.0.0", "v1.0.0", "abc"]
        );
        // With git's own options first, too; a message naming "tag" is not the subcommand.
        let in_dir = Step::run(["git", "-C", "/r", "tag", "-s", "v1.0.0"], cwd, Class::Sign);
        assert_ne!(with_key(&in_dir, Some(key)), in_dir);
        let commit = Step::run(["git", "commit", "-S", "-m", "tag"], cwd, Class::Sign);
        assert_eq!(with_key(&commit, Some(key)), commit);
        assert_eq!(class, Class::Sign);
        assert_eq!(with_key(&push, Some(key)), push);
        assert_eq!(with_key(&tag, None), tag);
    }
}
