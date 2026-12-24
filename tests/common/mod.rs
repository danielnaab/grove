//! The fixture world for integration tests: a throwaway HOME built by `tests/fixtures/world.sh`.
//!
//! grove runs with a clean environment pointed at the world, so no test touches the real `~/src`,
//! `~/.workstation` or `~/.local/state`. `PATH` holds only `git` (plus any stubs a test adds), so `tuteur`,
//! `graft`, `pot` and `xdg-open` are absent.
#![allow(dead_code)] // each test binary uses a different part of this module

use std::path::{Path, PathBuf};
use std::process::Command;

/// Today, for the facts world's transcripts and tests (`GROVE_TEST_TODAY`).
pub const TODAY: &str = "2027-01-05";

pub mod submodules;

pub struct World {
    _dir: tempfile::TempDir,
    /// The world's root: `home/` and `remotes/` live here.
    pub root: PathBuf,
    pub home: PathBuf,
    /// The only directory on grove's `PATH`.
    pub bin: PathBuf,
}

impl World {
    pub fn build() -> World {
        World::build_with(&[])
    }

    /// The world plus the estate (providers, consumers, host reports), with the fixture's `tuteur` and `pot` stubs
    /// and `ssh-keygen` on grove's `PATH`.
    pub fn estate() -> World {
        let world = World::build_with(&["estate"]);
        std::os::unix::fs::symlink(world.root.join("stubs/tuteur"), world.bin.join("tuteur"))
            .expect("tuteur stub");
        std::os::unix::fs::symlink(world.root.join("stubs/pot"), world.bin.join("pot")).expect("pot stub");
        std::os::unix::fs::symlink(which("ssh-keygen"), world.bin.join("ssh-keygen"))
            .expect("ssh-keygen symlink");
        world
    }

    /// The world plus pot runners' status files and the repository they run (`world.sh DIR runner`).
    pub fn runner() -> World {
        World::build_with(&["runner"])
    }

    /// The world plus repositories that commit `*.facts.json` documents (`world.sh DIR facts`). Today is pinned to
    /// 2027-01-05 (`GROVE_TEST_TODAY`, read with the `test-hooks` feature).
    pub fn facts() -> World {
        World::build_with(&["facts"])
    }

    /// The world plus gate results as git notes on trees and the exports that name their recipes (`world.sh DIR
    /// checks`: commit facts, step 2).
    pub fn checks() -> World {
        World::build_with(&["checks"])
    }

    fn build_with(args: &[&str]) -> World {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let root = dir
            .path()
            .canonicalize()
            .expect("canonical temp dir")
            .join("world");
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/world.sh");
        let status = Command::new("bash")
            .arg(&script)
            .arg(&root)
            .args(args)
            .status()
            .expect("bash runs world.sh");
        assert!(status.success(), "world.sh failed");

        let bin = dir.path().join("bin");
        std::fs::create_dir(&bin).expect("bin dir");
        std::os::unix::fs::symlink(which("git"), bin.join("git")).expect("git symlink");

        let home = root.join("home");
        World {
            _dir: dir,
            root,
            home,
            bin,
        }
    }

    /// The environment grove runs with. Every variable that could reach outside the world is set here.
    pub fn env(&self) -> Vec<(&'static str, String)> {
        let home = self.home.display().to_string();
        vec![
            ("HOME", home.clone()),
            ("PATH", self.bin.display().to_string()),
            ("GROVE_HOST", "testhost".into()),
            ("XDG_STATE_HOME", format!("{home}/.local/state")),
            ("XDG_CONFIG_HOME", format!("{home}/.config")),
            ("GIT_CONFIG_NOSYSTEM", "1".into()),
            // Config passed in the environment (an agent's commit signing key) reaches past GIT_CONFIG_GLOBAL, and
            // trycmd inherits the test's environment: empty them.
            ("GIT_CONFIG_COUNT", "0".into()),
            ("GIT_CONFIG_PARAMETERS", String::new()),
            // The world's own global config: the estate's holds the person's signing key path (a throwaway key).
            ("GIT_CONFIG_GLOBAL", format!("{home}/.gitconfig")),
            ("BROWSER", String::new()),
            ("NO_COLOR", "1".into()),
            ("TZ", "UTC".into()),
            ("LC_ALL", "C".into()),
            // With the test-hooks feature, a pot runner's status file owned by the test's user stands in for a
            // root-owned one (src/sources/runner.rs); without it the variable is ignored.
            ("GROVE_TEST_RUNNER_OWNER", self.uid().to_string()),
            // With the test-hooks feature, today's date (src/date.rs), so the facts world's task dates do not age.
            ("GROVE_TEST_TODAY", TODAY.into()),
        ]
    }

    /// The uid that owns the world's files: the test's user.
    pub fn uid(&self) -> u32 {
        std::os::unix::fs::MetadataExt::uid(&std::fs::metadata(&self.root).expect("the world's root"))
    }

    /// `grove ARGS` in the world, from `cwd` (default: HOME).
    pub fn grove(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_grove"));
        cmd.env_clear()
            .envs(self.env())
            .current_dir(&self.home)
            .args(args);
        cmd
    }

    /// The grove binary for trycmd, which runs it with the test's own environment plus `env()`: a wrapper that
    /// drops the test's `POT_*` variables and agent markers (`CLAUDECODE`, `CODEX_SANDBOX`, `POT`) first, so tests
    /// run by an agent or inside a pot run behave as on the host. (Removing them from the test process would need
    /// `unsafe`; `grove()` clears the environment instead.)
    ///
    /// A variable is dropped only while it still holds the value the test inherited: a transcript's own
    /// `$ POT_POLICY=… grove …` reaches grove, whatever the test runs under.
    pub fn grove_bin(&self) -> PathBuf {
        let pot: Vec<(String, String)> = std::env::vars_os()
            .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
            .filter(|(k, _)| {
                k.starts_with("POT_") || ["CLAUDECODE", "CODEX_SANDBOX", "POT"].contains(&k.as_str())
            })
            .filter(|(k, _)| k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
            .collect();
        if pot.is_empty() {
            return PathBuf::from(env!("CARGO_BIN_EXE_grove"));
        }
        let quote = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
        let unset = pot.iter().fold(String::new(), |mut out, (k, v)| {
            use std::fmt::Write;
            let v = quote(v);
            writeln!(
                out,
                "if [ \"${{{k}+x}}\" = x ] && [ \"${k}\" = {v} ]; then unset {k}; fi"
            )
            .expect("a String");
            out
        });
        let script = format!(
            "#!/bin/sh\n{unset}exec {} \"$@\"\n",
            quote(env!("CARGO_BIN_EXE_grove"))
        );
        let path = self.root.join("grove-without-pot");
        std::fs::write(&path, script).expect("write the grove wrapper");
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                .expect("chmod the wrapper");
        }
        path
    }

    /// Put an executable script named `name` on grove's `PATH`.
    pub fn stub(&self, name: &str, script: &str) {
        use std::os::unix::fs::PermissionsExt;
        let path = self.bin.join(name);
        std::fs::write(&path, script).expect("write stub");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod stub");
    }
}

/// The absolute path of a program on the test's own `PATH`.
pub fn which(program: &str) -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join(program))
        .find(|path| path.is_file())
        .unwrap_or_else(|| panic!("{program} not found on PATH"))
}

impl World {
    /// Run git in the world (to set up a case), with the world's environment. Panics on failure.
    pub fn git(&self, dir: &Path, args: &[&str]) -> String {
        let out = Command::new(which("git"))
            .env_clear()
            .envs(self.env())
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
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// `git ARGS` in `dir` as [`World::git`], with the author and committer date `date` (`2027-01-03T12:00:00Z`).
    pub fn git_at(&self, dir: &Path, date: &str, args: &[&str]) -> String {
        let out = Command::new(which("git"))
            .env_clear()
            .envs(self.env())
            .env("GIT_AUTHOR_NAME", "Fixture")
            .env("GIT_AUTHOR_EMAIL", "fixture@example.org")
            .env("GIT_COMMITTER_NAME", "Fixture")
            .env("GIT_COMMITTER_EMAIL", "fixture@example.org")
            .env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_DATE", date)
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
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    pub fn src(&self, name: &str) -> PathBuf {
        self.home.join("src").join(name)
    }
}

/// What grove ran: exit code, stdout, stderr.
pub struct Run {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Run {
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.stdout).unwrap_or_else(|e| panic!("not JSON ({e}): {}", self.stdout))
    }
}

pub fn run(mut cmd: Command) -> Run {
    let out = cmd.output().expect("grove runs");
    Run {
        code: out.status.code().expect("an exit code"),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}
