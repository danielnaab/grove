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
pub const INITIALIZED: [&str; 21] = [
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
    "orphan",
    "nested-orphan",
    "tag",
    "reflog",
    "notes",
    "keep",
    "subworktree",
    "badhead",
    "relative",
    "deinit-published",
    "partial",
];

/// The worktrees whose `patterns/kit` [`build`] deinitializes after making its case.
pub const DEINITIALIZED: [&str; 4] = ["deinit", "badhead", "relative", "deinit-published"];

/// The empty tree, which every git knows.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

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

/// Alpha's remote gains `patterns/kit` (with `vendor/inner`) on a branch merged by a merge commit, and one commit
/// after it: the worktrees are made at the branch's commit, which landed.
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
    world.git(&seed, &["switch", "-q", "-c", "kit"]);
    submodule(world, &seed, &add);
    world.git(&seed, &["commit", "-q", "-m", "alpha: kit"]);
    world.git(&seed, &["switch", "-q", "main"]);
    world.git(&seed, &["merge", "-q", "--no-ff", "-m", "Merge kit", "kit"]);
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

    lost_cases(world, dir, &mut local);
    local
}

/// The cases where a commit is kept only by something `--force` would delete besides a branch or `HEAD`.
fn lost_cases(world: &World, dir: &Path, local: &mut BTreeMap<&'static str, String>) {
    let kit_of = |name: &str| dir.join(name).join("patterns/kit");
    let head = |path: &Path| world.git(path, &["rev-parse", "HEAD"]).trim().to_string();
    let git_dir = |path: &Path| PathBuf::from(world.git(path, &["rev-parse", "--absolute-git-dir"]).trim());

    // A git dir no gitlink names (what `git rm` of a submodule, or a rename, leaves), holding a commit of its own:
    // under the worktree's admin dir, and under kit's git dir.
    for (name, modules) in [
        ("orphan", git_dir(&dir.join("orphan")).join("modules/ghost")),
        (
            "nested-orphan",
            git_dir(&kit_of("nested-orphan")).join("modules/ghost"),
        ),
    ] {
        let ghost = modules.to_str().unwrap();
        world.git(dir, &["init", "-q", "--bare", ghost]);
        let commit = world.git(
            dir,
            &[
                "--git-dir",
                ghost,
                "commit-tree",
                EMPTY_TREE,
                "-m",
                "ghost: local",
            ],
        );
        let commit = commit.trim().to_string();
        world.git(
            dir,
            &["--git-dir", ghost, "update-ref", "refs/heads/local", &commit],
        );
        local.insert(name, commit);
    }

    // A commit kept only by a tag local to the submodule, by the HEAD reflog, by a note, or by a ref outside
    // refs/heads; HEAD back at the published commit.
    let kit = kit_of("tag");
    let published = head(&kit);
    world.git(&kit, &["commit", "-q", "--allow-empty", "-m", "kit: tagged"]);
    local.insert("tag", head(&kit));
    world.git(&kit, &["tag", "mine"]);
    world.git(&kit, &["checkout", "-q", "--detach", &published]);

    let kit = kit_of("reflog");
    world.git(&kit, &["commit", "-q", "--allow-empty", "-m", "kit: detached"]);
    local.insert("reflog", head(&kit));
    world.git(&kit, &["checkout", "-q", "--detach", &published]);

    let kit = kit_of("notes");
    world.git(&kit, &["notes", "add", "-m", "a note", "HEAD"]);
    local.insert(
        "notes",
        world
            .git(&kit, &["rev-parse", "refs/notes/commits"])
            .trim()
            .to_string(),
    );

    let kit = kit_of("keep");
    let commit = world.git(
        &kit,
        &["commit-tree", EMPTY_TREE, "-p", "HEAD", "-m", "kit: kept"],
    );
    world.git(&kit, &["update-ref", "refs/keep/x", commit.trim()]);
    local.insert("keep", commit.trim().to_string());

    // The submodule's own linked worktree.
    let other = world.root.join("kit-worktree");
    world.git(
        &kit_of("subworktree"),
        &["worktree", "add", "-q", "--detach", other.to_str().unwrap()],
    );

    // A HEAD git cannot read, in a deinitialized submodule's git dir.
    let kit = kit_of("badhead");
    let kit_git = git_dir(&kit);
    submodule(
        world,
        &dir.join("badhead"),
        &["submodule", "deinit", "-q", "-f", "patterns/kit"],
    );
    std::fs::write(kit_git.join("HEAD"), "ref: refs/heads/\u{7f}bad\n").unwrap();

    // A deinitialized submodule with a local branch, in a worktree that records relative paths.
    let kit = kit_of("relative");
    world.git(&kit, &["checkout", "-q", "-b", "local"]);
    world.git(&kit, &["commit", "-q", "--allow-empty", "-m", "kit: local"]);
    local.insert("relative", head(&kit));
    world.git(&kit, &["checkout", "-q", "--detach", &published]);
    submodule(
        world,
        &dir.join("relative"),
        &["submodule", "deinit", "-q", "-f", "patterns/kit"],
    );

    // What a failed clone leaves under modules/: no HEAD, so no git dir grove can read.
    let partial = git_dir(&dir.join("partial")).join("modules/partial");
    std::fs::create_dir_all(partial.join("objects/pack")).unwrap();
    std::fs::write(partial.join("config"), "[core]\n\tbare = false\n").unwrap();

    // Deinitialized with nothing on it that is not on a remote.
    submodule(
        world,
        &dir.join("deinit-published"),
        &["submodule", "deinit", "-q", "-f", "patterns/kit"],
    );
}

/// Give alpha's remote a submodule (`patterns/kit`, with a `README` and a submodule of its own, `vendor/inner`)
/// on a branch merged by a merge commit, and one commit after it, fetch alpha, and add worktrees of alpha at the
/// branch's commit, each landed (old), with no upstream. In each but `uninit` the submodules are initialized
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
/// - `deinit-published`: `patterns/kit` deinitialized, everything on its remote;
/// - the cases of [`lost_cases`]: `orphan`, `nested-orphan`, `tag`, `reflog`, `notes`, `keep`, `subworktree`,
///   `badhead`, `relative`, `partial`;
///
/// and `ROOT/tmp/vault-sync`, a worktree under the world's temporary directory (outside home), dirty.
pub fn build(world: &World) -> Worktrees {
    seed(world);
    let alpha = world.src("alpha");
    world.git(&alpha, &["fetch", "-q", "origin"]);
    let dir = world.home.join("src/worktrees/alpha");
    let temporary = world.root.join("tmp/vault-sync");
    let add = |path: &PathBuf, branch: &str| {
        // One worktree records relative paths (git 2.48 and later), as some setups do.
        let relative = if branch == "relative" { "true" } else { "false" };
        world.git(
            &alpha,
            &[
                "-c",
                &format!("worktree.useRelativePaths={relative}"),
                "worktree",
                "add",
                "-q",
                "--no-track",
                "-b",
                branch,
                path.to_str().unwrap(),
                "origin/main~1^2",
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
