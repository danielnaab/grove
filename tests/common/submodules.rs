//! Worktrees of alpha with a submodule (`docs/concepts/tiers.md` §6), for the housekeeping and read-only tests.
//!
//! The submodule's remote is a local bare repository, so the fixture passes `-c protocol.file.allow=always` to the
//! git commands that clone it: on the fixture's side only, never in any config file.

use std::collections::BTreeMap;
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
    /// The nested submodule's path inside each worktree.
    pub inner: &'static str,
    /// The worktree under the world's temporary directory, outside the home directory.
    pub temporary: PathBuf,
    /// The commits each case made in its submodule that are on no remote, by worktree name.
    pub local: BTreeMap<&'static str, String>,
}

impl Worktrees {
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
}

/// The worktrees whose submodules [`build`] initializes.
pub const INITIALIZED: [&str; 10] = [
    "pub",
    "untracked",
    "unpushed",
    "branch",
    "deinit",
    "stash",
    "dirty",
    "modified",
    "staged",
    "nested",
];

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

/// Alpha's remote gains `patterns/kit` (with `vendor/inner`) and one commit after it.
fn seed(world: &World) {
    let root = &world.root;
    let bare = |name: &str, seed: &Path| {
        let remote = root.join(format!("remotes/{name}.git"));
        world.git(
            root,
            &["init", "-q", "-b", "main", "--bare", remote.to_str().unwrap()],
        );
        world.git(seed, &["push", "-q", remote.to_str().unwrap(), "main"]);
        remote
    };
    let inner_seed = root.join("seed-inner");
    world.git(root, &["init", "-q", "-b", "main", inner_seed.to_str().unwrap()]);
    world.git(
        &inner_seed,
        &["commit", "-q", "--allow-empty", "-m", "inner: first"],
    );
    let inner = bare("inner-sub", &inner_seed);

    let kit_seed = root.join("seed-kit");
    world.git(root, &["init", "-q", "-b", "main", kit_seed.to_str().unwrap()]);
    std::fs::write(kit_seed.join("README"), "kit\n").unwrap();
    world.git(&kit_seed, &["add", "README"]);
    let mut add = FILE_ALLOW.to_vec();
    add.extend(["submodule", "add", "-q", inner.to_str().unwrap(), "vendor/inner"]);
    submodule(world, &kit_seed, &add);
    world.git(&kit_seed, &["commit", "-q", "-m", "kit: first"]);
    let kit = bare("kit-sub", &kit_seed);

    let seed = root.join("seed-alpha");
    world.git(root, &["clone", "-q", "remotes/alpha.git", "seed-alpha"]);
    let mut add = FILE_ALLOW.to_vec();
    add.extend(["submodule", "add", "-q", kit.to_str().unwrap(), "patterns/kit"]);
    submodule(world, &seed, &add);
    world.git(&seed, &["commit", "-q", "-m", "alpha: kit"]);
    world.git(&seed, &["commit", "-q", "--allow-empty", "-m", "alpha: later"]);
    world.git(&seed, &["push", "-q", "origin", "main"]);
}

/// Make each case's changes (see [`build`]); returns the commits on no remote, by worktree name.
fn cases(world: &World, dir: &Path) -> BTreeMap<&'static str, String> {
    let kit_of = |name: &str| dir.join(name).join("patterns/kit");
    let head = |path: &Path| world.git(path, &["rev-parse", "HEAD"]).trim().to_string();
    let mut local = BTreeMap::new();

    std::fs::write(kit_of("untracked").join("notes.txt"), "mine\n").unwrap();
    std::fs::write(kit_of("modified").join("README"), "changed\n").unwrap();
    std::fs::write(kit_of("staged").join("new.txt"), "new\n").unwrap();
    world.git(&kit_of("staged"), &["add", "new.txt"]);
    std::fs::write(dir.join("staged/own.txt"), "own\n").unwrap();
    std::fs::write(dir.join("dirty/own.txt"), "own\n").unwrap();
    std::fs::write(kit_of("nested").join("vendor/inner/notes.txt"), "mine\n").unwrap();

    world.git(
        &kit_of("unpushed"),
        &["commit", "-q", "--allow-empty", "-m", "kit: local only"],
    );
    local.insert("unpushed", head(&kit_of("unpushed")));

    for name in ["branch", "deinit"] {
        let kit = kit_of(name);
        let published = head(&kit);
        world.git(&kit, &["checkout", "-q", "-b", "local"]);
        world.git(
            &kit,
            &["commit", "-q", "--allow-empty", "-m", "kit: on a local branch"],
        );
        local.insert(name, head(&kit));
        world.git(&kit, &["checkout", "-q", "--detach", &published]);
    }
    submodule(
        world,
        &dir.join("deinit"),
        &["submodule", "deinit", "-q", "-f", "patterns/kit"],
    );

    std::fs::write(kit_of("stash").join("README"), "stashed\n").unwrap();
    world.git(&kit_of("stash"), &["stash", "push", "-q"]);

    local
}

/// Give alpha's remote a submodule (`patterns/kit`, with a `README` and a submodule of its own, `vendor/inner`)
/// and one commit after it, fetch alpha, and add worktrees of alpha at the submodule commit, each merged and behind
/// (old) and with an item (a branch with no upstream). In each but `uninit` the submodules are initialized
/// (recursively):
///
/// - `pub`: everything clean and on the submodules' remotes;
/// - `untracked`, `modified`, `staged`: an untracked, modified or staged file in `patterns/kit` (`staged` also has
///   an untracked file of the worktree's own);
/// - `unpushed`: `patterns/kit`'s HEAD is a commit on no remote;
/// - `branch`: `patterns/kit` has a local branch with a commit on no remote, and HEAD detached at the published
///   commit;
/// - `deinit`: as `branch`, then `git submodule deinit`: no checkout, but its git dir is left under the worktree's;
/// - `stash`: `patterns/kit` has a stash, and is clean;
/// - `dirty`: an untracked file of the worktree's own, its submodules clean;
/// - `nested`: an untracked file in `patterns/kit/vendor/inner`;
/// - `uninit`: no submodule initialized;
///
/// and `ROOT/tmp/vault-sync`, a worktree under the world's temporary directory (outside home), dirty.
pub fn build(world: &World) -> Worktrees {
    seed(world);
    let alpha = world.src("alpha");
    world.git(&alpha, &["fetch", "-q", "origin"]);
    let dir = world.home.join("src/worktrees/alpha");
    let temporary = world.root.join("tmp/vault-sync");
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
    for name in INITIALIZED.iter().chain(&["uninit"]) {
        add(&dir.join(name), name);
    }
    add(&temporary, "vault-sync");
    for name in INITIALIZED {
        let mut args = FILE_ALLOW.to_vec();
        args.extend(["submodule", "update", "-q", "--init", "--recursive"]);
        submodule(world, &dir.join(name), &args);
    }
    let local = cases(world, &dir);
    std::fs::write(temporary.join("synced.md"), "synced\n").unwrap();
    Worktrees {
        alpha,
        dir,
        sub: "patterns/kit",
        inner: "patterns/kit/vendor/inner",
        temporary,
        local,
    }
}
