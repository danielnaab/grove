//! Steps: what an item's `next` runs, as argv (never a shell string grove builds), and the class that says what
//! running it would change. A producer, not a parser of command lines, assigns each step its class.
//!
//! Classes, lowest to highest: `read` < `local` < `push` < `sign` < `merge` < `host`. An item's class is the
//! highest of its steps'; `manual` when a step is text grove cannot run, `none` when there is nothing to run.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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
    /// Merges on a forge: a landing plan's lander.
    Merge,
    /// Changes a host's system.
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
        let (cd, words) = self.parts(tilde);
        match cd {
            Some(dir) => format!("cd {dir} && {}", words.join(" ")),
            None => words.join(" "),
        }
    }

    /// The step as lines for people: `cd CWD` on a line of its own (unless the argv names its `cwd` after `-C`),
    /// then the argv; a manual step is its text. The detail pane and `grove show` print a command this way, so a
    /// long path never pushes the command off the line.
    pub fn lines(&self, tilde: impl Fn(&Path) -> String) -> Vec<String> {
        let (cd, words) = self.parts(tilde);
        cd.map(|dir| format!("cd {dir}"))
            .into_iter()
            .chain([words.join(" ")])
            .collect()
    }

    /// The step as an ask shows it (`quote_literal`): `cd CWD && ARGV`, the cwd absolute and every word literal,
    /// anything outside printable ASCII escaped. A manual step is its text, escaped.
    pub fn literal(&self) -> String {
        self.literal_lines().join(" && ")
    }

    /// `literal` as lines: `cd CWD`, then the argv.
    pub fn literal_lines(&self) -> Vec<String> {
        match self {
            Step::Manual { manual } => vec![crate::asks::ascii(manual)],
            Step::Run { argv, cwd, .. } => vec![
                format!("cd {}", quote_literal(&cwd.display().to_string())),
                argv.iter()
                    .map(|w| quote_literal(w))
                    .collect::<Vec<_>>()
                    .join(" "),
            ],
        }
    }

    /// The directory to `cd` to first (none when the argv names it after `-C`, or for a manual step), and the
    /// argv's words, quoted for a shell, the `cwd` shown as `tilde` makes it.
    pub fn parts(&self, tilde: impl Fn(&Path) -> String) -> (Option<String>, Vec<String>) {
        match self {
            Step::Manual { manual } => (None, vec![manual.clone()]),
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
                let cd = (!names_cwd).then(|| quote(&tilde(cwd)));
                (cd, words)
            }
        }
    }
}

/// The highest class of these steps (`none` for no steps).
pub fn class_of(steps: &[Step]) -> Class {
    steps.iter().map(Step::class).max().unwrap_or(Class::None)
}

/// Quote a word for a POSIX shell when it needs it. A leading `~/` is left bare so it still expands. A word with a
/// control character or a bidi control is written in bash's `$'…'` form with those characters escaped, so what is
/// shown cannot hide or reorder what runs.
pub fn quote(word: &str) -> String {
    if word.chars().any(crate::asks::hides_text) {
        return escaped(word);
    }
    let safe = |c: char| c.is_ascii_alphanumeric() || "-_./:@%+=,{}~".contains(c);
    if !word.is_empty() && word.chars().all(safe) {
        return word.to_string();
    }
    if let Some(rest) = word.strip_prefix("~/") {
        return format!("~/{}", quote(rest));
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// A word as an ask's dialog shows it (`docs/reference/cli/ask.md`): plain ASCII and never expanded by a shell. A word
/// with any character outside printable ASCII is written in `$'…'` form with each such character escaped
/// (`\u200b`, `\u0430`), so a zero-width or look-alike character cannot pass for nothing or for a Latin letter; a
/// word with a shell character, `~` included, is single-quoted, so `'~/x'` is the literal word.
pub fn quote_literal(word: &str) -> String {
    if !word.chars().all(|c| (' '..='~').contains(&c)) {
        return escaped_all(word);
    }
    let safe = |c: char| c.is_ascii_alphanumeric() || "-_./:@%+=,".contains(c);
    if !word.is_empty() && word.chars().all(safe) {
        return word.to_string();
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// Whether a word holds a character outside printable ASCII (`quote_literal` escapes it).
pub fn has_non_ascii(word: &str) -> bool {
    !word.chars().all(|c| (' '..='~').contains(&c))
}

/// `$'…'` with every character outside printable ASCII escaped.
fn escaped_all(word: &str) -> String {
    use std::fmt::Write;
    let mut out = String::from("$'");
    for c in word.chars() {
        match c {
            '\'' => out.push_str("\\'"),
            '\\' => out.push_str("\\\\"),
            ' '..='~' => out.push(c),
            c if c.is_ascii() => {
                let _ = write!(out, "\\x{:02x}", u32::from(c));
            }
            c if u32::from(c) <= 0xffff => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => {
                let _ = write!(out, "\\U{:08x}", u32::from(c));
            }
        }
    }
    out.push('\'');
    out
}

/// `$'…'`: `\'`, `\\`, `\xNN` for an ASCII control character, `\uNNNN` for any other that hides text.
fn escaped(word: &str) -> String {
    use std::fmt::Write;
    let mut out = String::from("$'");
    for c in word.chars() {
        match c {
            '\'' => out.push_str("\\'"),
            '\\' => out.push_str("\\\\"),
            c if c.is_ascii_control() => {
                let _ = write!(out, "\\x{:02x}", u32::from(c));
            }
            c if crate::asks::hides_text(c) && u32::from(c) <= 0xffff => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c if crate::asks::hides_text(c) => {
                let _ = write!(out, "\\U{:08x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('\'');
    out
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
        assert_eq!(quote_literal("~/x"), "'~/x'");
        assert_eq!(quote_literal("a\u{200b}b"), r"$'a\u200bb'");
        assert_eq!(quote_literal("\u{430}pple"), r"$'\u0430pple'");
        assert_eq!(quote_literal("plain-word"), "plain-word");
        assert_eq!(quote("a\u{1b}[2J'\\\u{202e}"), r"$'a\x1b[2J\'\\\u202e'");
        let tilde = |p: &Path| p.display().to_string().replace("/home/u", "~");
        assert_eq!(pot.lines(tilde), ["cd ~/src/beta", "pot review a1b2 --fetch"]);
        assert_eq!(git.lines(tilde), ["git -C ~/src/beta push"]);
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
