//! Worktrees of alpha with a submodule (`docs/concepts/tiers.md` §6), for the housekeeping and read-only tests.
//!
//! The submodule's remote is a local bare repository, so the fixture passes `-c protocol.file.allow=always` to the
//! git commands that clone it: on the fixture's side only, never in any config file.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::World;

/// The flag that lets the fixture's git clone a submodule from a local path.
pub const FILE_ALLOW: [&str; 2] = ["-c", "protocol.file.allow=always"];

/// The worktrees [`build`] makes, under `~/src/worktrees/alpha`.
pub struct Worktrees {
    pub alpha: PathBuf,
    pub dir: PathBuf,
    /// The submodule's path inside each worktree.
    pub sub: &'static str,
    /// The worktree under the world's temporary directory, outside the home directory.
    pub temporary: PathBuf,
}

impl Worktrees {
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
}

/// `git submodule` in the world: as [`World::git`], with the test's own `PATH` after the world's, since the
/// command's shell part needs more than git (`uname`).
fn submodule(world: &World, dir: &Path, args: &[&str]) {
    let path = format!(
        "{}:{}",
        world.bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = Command::new(super::which("git"))
        .env_clear()
        .envs(world.env())
        .env("PATH", path)
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@example.org")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@example.org")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Give alpha's remote a submodule (`patterns/kit`) and one commit after it, fetch alpha, and add worktrees of
/// alpha at the submodule commit, each merged and behind (old) and with an item (a branch with no upstream):
///
/// - `pub`: submodule initialized, clean, its HEAD on the submodule's remote;
/// - `untracked`: submodule initialized, with an untracked file;
/// - `unpushed`: submodule initialized, with a commit on no remote or tag;
/// - `uninit`: submodule not initialized;
///
/// and `ROOT/tmp/vault-sync`, a worktree under the world's temporary directory (outside home), dirty.
pub fn build(world: &World) -> Worktrees {
    let root = &world.root;
    let kit_seed = root.join("seed-kit");
    world.git(root, &["init", "-q", "-b", "main", kit_seed.to_str().unwrap()]);
    world.git(&kit_seed, &["commit", "-q", "--allow-empty", "-m", "kit: first"]);
    let kit = root.join("remotes/kit-sub.git");
    world.git(
        root,
        &["init", "-q", "-b", "main", "--bare", kit.to_str().unwrap()],
    );
    world.git(&kit_seed, &["push", "-q", kit.to_str().unwrap(), "main"]);

    let seed = root.join("seed-alpha");
    world.git(root, &["clone", "-q", "remotes/alpha.git", "seed-alpha"]);
    let mut add = FILE_ALLOW.to_vec();
    add.extend(["submodule", "add", "-q", kit.to_str().unwrap(), "patterns/kit"]);
    submodule(world, &seed, &add);
    world.git(&seed, &["commit", "-q", "-m", "alpha: kit"]);
    world.git(&seed, &["commit", "-q", "--allow-empty", "-m", "alpha: later"]);
    world.git(&seed, &["push", "-q", "origin", "main"]);

    let alpha = world.src("alpha");
    world.git(&alpha, &["fetch", "-q", "origin"]);
    let dir = world.home.join("src/worktrees/alpha");
    let temporary = root.join("tmp/vault-sync");
    let add = |path: &PathBuf, branch: &str| {
        world.git(
            &alpha,
            &[
                "worktree",
                "add",
                "-q",
                "--no-track",
                "-b",
                branch,
                path.to_str().unwrap(),
                "origin/main~1",
            ],
        );
    };
    for name in ["pub", "untracked", "unpushed", "uninit"] {
        add(&dir.join(name), name);
    }
    add(&temporary, "vault-sync");
    let init = |path: &PathBuf| {
        let mut args = FILE_ALLOW.to_vec();
        args.extend(["submodule", "update", "-q", "--init"]);
        submodule(world, path, &args);
    };
    for name in ["pub", "untracked", "unpushed"] {
        init(&dir.join(name));
    }
    std::fs::write(dir.join("untracked/patterns/kit/notes.txt"), "mine\n").unwrap();
    world.git(
        &dir.join("unpushed/patterns/kit"),
        &["commit", "-q", "--allow-empty", "-m", "kit: local only"],
    );
    std::fs::write(temporary.join("synced.md"), "synced\n").unwrap();
    Worktrees {
        alpha,
        dir,
        sub: "patterns/kit",
        temporary,
    }
}
