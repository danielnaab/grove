//! Steps: what an item's `next` runs, as argv (never a shell string grove builds), and the class that says what
//! running it would change. A producer, not a parser of command lines, assigns each step its class.
//!
//! Classes, lowest to highest: `read` < `local` < `push` < `sign` < `merge` < `host`. An item's class is the
//! highest of its steps'; `manual` when a step is text grove cannot run, `none` when there is nothing to run.

use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Class {
    /// Nothing to run.
    None,
    /// Shows something; changes nothing.
    Read,
    /// Changes this host's checkouts or files only.
    Local,
    /// Publishes: changes a remote.
    Push,
    /// Signs, or grants, in the person's name.
    Sign,
    // Merges and host switches come with the release and host items (G2 v1, later slices).
    #[allow(dead_code)]
    Merge,
    /// Changes a host's system.
    #[allow(dead_code)]
    Host,
    /// Text a person follows; grove cannot run it.
    Manual,
}

impl Class {
    pub fn name(self) -> &'static str {
        match self {
            Class::None => "none",
            Class::Read => "read",
            Class::Local => "local",
            Class::Push => "push",
            Class::Sign => "sign",
            Class::Merge => "merge",
            Class::Host => "host",
            Class::Manual => "manual",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Step {
    /// Run `argv` in `cwd`, without a shell.
    Run {
        argv: Vec<String>,
        cwd: PathBuf,
        class: Class,
    },
    /// What a person does by hand.
    Manual { manual: String },
}

impl Step {
    pub fn run<S: Into<String>>(argv: impl IntoIterator<Item = S>, cwd: &Path, class: Class) -> Step {
        Step::Run {
            argv: argv.into_iter().map(Into::into).collect(),
            cwd: cwd.to_path_buf(),
            class,
        }
    }

    pub fn manual(text: impl Into<String>) -> Step {
        Step::Manual { manual: text.into() }
    }

    pub fn class(&self) -> Class {
        match self {
            Step::Run { class, .. } => *class,
            Step::Manual { .. } => Class::Manual,
        }
    }

    /// The step as one line for people. A step whose argv names its `cwd` after `-C` is the argv alone;
    /// otherwise `cd CWD && ARGV`. Words are quoted only when the shell would split or expand them.
    pub fn display(&self, tilde: impl Fn(&Path) -> String) -> String {
        match self {
            Step::Manual { manual } => manual.clone(),
            Step::Run { argv, cwd, .. } => {
                let names_cwd = argv
                    .windows(2)
                    .any(|w| w[0] == "-C" && Path::new(&w[1]) == cwd.as_path());
                let words: Vec<String> = argv
                    .iter()
                    .map(|a| {
                        if Path::new(a) == cwd.as_path() {
                            quote(&tilde(cwd))
                        } else {
                            quote(a)
                        }
                    })
                    .collect();
                if names_cwd {
                    words.join(" ")
                } else {
                    format!("cd {} && {}", quote(&tilde(cwd)), words.join(" "))
                }
            }
        }
    }
}

/// The highest class of these steps (`none` for no steps).
pub fn class_of(steps: &[Step]) -> Class {
    steps.iter().map(Step::class).max().unwrap_or(Class::None)
}

/// Quote a word for a POSIX shell when it needs it. A leading `~/` is left bare so it still expands.
fn quote(word: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "-_./:@%+=,{}~".contains(c);
    if !word.is_empty() && word.chars().all(safe) {
        return word.to_string();
    }
    if let Some(rest) = word.strip_prefix("~/") {
        return format!("~/{}", quote(rest));
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(step: &Step) -> String {
        step.display(|p| p.display().to_string().replace("/home/u", "~"))
    }

    #[test]
    fn display() {
        let cwd = Path::new("/home/u/src/beta");
        let git = Step::run(["git", "-C", "/home/u/src/beta", "push"], cwd, Class::Push);
        assert_eq!(shown(&git), "git -C ~/src/beta push");
        let pot = Step::run(["pot", "review", "a1b2", "--fetch"], cwd, Class::Read);
        assert_eq!(shown(&pot), "cd ~/src/beta && pot review a1b2 --fetch");
        let odd = Step::run(
            ["sh", "-c", "echo it's"],
            Path::new("/home/u/my dir"),
            Class::Local,
        );
        assert_eq!(shown(&odd), r"cd ~/'my dir' && sh -c 'echo it'\''s'");
        assert_eq!(shown(&Step::manual("ask the lead")), "ask the lead");
    }

    #[test]
    fn classes() {
        let cwd = Path::new("/");
        assert_eq!(class_of(&[]), Class::None);
        let steps = [
            Step::run(["a"], cwd, Class::Read),
            Step::run(["b"], cwd, Class::Sign),
        ];
        assert_eq!(class_of(&steps), Class::Sign);
        assert_eq!(class_of(&[steps[0].clone(), Step::manual("x")]), Class::Manual);
    }
}
