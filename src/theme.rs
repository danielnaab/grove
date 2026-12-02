//! The dashboard's colors (`docs/concepts/inbox.md` §15): a few roles, each painted by `[theme]` in grove.toml or by
//! the default, which uses the terminal's own 16 ANSI colors so grove inherits the terminal's theme.
//!
//! A paint is a few words: a foreground color, `on` a background color, and modifiers.
//!
//! ```toml
//! [theme]
//! failure = "red bold"
//! selection = "on #3c3836"
//! class.push = "#fabd2f"
//! ```
//!
//! Colors: `default` (the terminal's), `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `white`, their
//! `bright-` forms, and `#rrggbb` (truecolor). Modifiers: `bold`, `dim`, `italic`, `underline`, `reverse`. `plain`
//! alone is no style at all. With `NO_COLOR` set (or `TERM=dumb`), no role has a color: the dashboard keeps only
//! bold, dim and reverse, and the selection marker `▸`.
//!
//! Plain types only, no terminal library: the config parses paints, the dashboard turns them into styles.

use std::collections::BTreeMap;

use crate::step::Class;

/// The roles a theme paints, besides the classes (`class.NAME`).
pub const ROLES: &[(&str, &str)] = &[
    (
        "failure",
        "red CI, a failed step, ✗ in the history, a refresh that failed",
    ),
    (
        "warning",
        "CI pending, a source grove could not read, an action not run",
    ),
    ("ok", "green CI, ✓ in the history"),
    ("dim", "housekeeping lines, ages, hints and the key bar"),
    (
        "accent",
        "the title and the group headings, the keys in the key bar",
    ),
    ("selection", "the selected row"),
];

/// The classes a theme paints, as `class.NAME`: each item's tag at the right edge, and its dialog.
pub const CLASSES: &[Class] = &[
    Class::Read,
    Class::Local,
    Class::Push,
    Class::Sign,
    Class::Merge,
    Class::Host,
    Class::Manual,
];

/// The default paints: the terminal's ANSI colors, so its theme (Gruvbox, Solarized, anything) carries over.
const DEFAULTS: &[(&str, &str)] = &[
    ("failure", "red"),
    ("warning", "yellow"),
    ("ok", "green"),
    ("dim", "dim"),
    ("accent", "cyan bold"),
    ("selection", "reverse"),
    ("class.read", "blue"),
    ("class.local", "blue"),
    ("class.push", "yellow"),
    ("class.sign", "magenta"),
    ("class.merge", "magenta bold"),
    ("class.host", "yellow"),
    ("class.manual", "plain"),
];

/// A color: one of the terminal's 16, its default, or an exact one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    Default,
    /// One of the 16 ANSI colors: 0-7 normal, 8-15 bright.
    Ansi(u8),
    Rgb(u8, u8, u8),
}

const NAMES: [&str; 8] = [
    "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
];

impl Color {
    fn parse(word: &str) -> Option<Color> {
        if word == "default" {
            return Some(Color::Default);
        }
        if let Some(hex) = word.strip_prefix('#') {
            if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
            return Some(Color::Rgb(byte(0)?, byte(2)?, byte(4)?));
        }
        let (bright, name) = match word.strip_prefix("bright-") {
            Some(name) => (8, name),
            None => (0, word),
        };
        let n = NAMES.iter().position(|n| *n == name)?;
        Some(Color::Ansi(bright + u8::try_from(n).ok()?))
    }
}

/// How one role is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)] // the terminal's independent modifiers
pub struct Paint {
    pub fg: Option<Color>,
    pub bg: Option<Color>,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub reverse: bool,
}

impl Paint {
    /// `"yellow bold"`, `"on #3c3836"`, `"reverse"`, `"plain"`. The error says what is wrong, for `config check`.
    pub fn parse(text: &str) -> Result<Paint, String> {
        let mut paint = Paint::default();
        let words: Vec<&str> = text.split_whitespace().collect();
        if words.is_empty() {
            return Err("empty (use \"plain\" for no style)".into());
        }
        if words == ["plain"] {
            return Ok(paint);
        }
        let mut words = words.into_iter();
        while let Some(word) = words.next() {
            match word {
                "bold" => paint.bold = true,
                "dim" => paint.dim = true,
                "italic" => paint.italic = true,
                "underline" => paint.underline = true,
                "reverse" => paint.reverse = true,
                "plain" => return Err("plain stands alone (no style at all)".into()),
                "on" => {
                    let Some(color) = words.next() else {
                        return Err("on needs a color after it".into());
                    };
                    let color = Color::parse(color).ok_or_else(|| unknown(color))?;
                    if paint.bg.replace(color).is_some() {
                        return Err("two background colors".into());
                    }
                }
                other => {
                    let color = Color::parse(other).ok_or_else(|| unknown(other))?;
                    if paint.fg.replace(color).is_some() {
                        return Err(format!(
                            "two colors ({other} is the second; on COLOR sets the background)"
                        ));
                    }
                }
            }
        }
        Ok(paint)
    }
}

fn unknown(word: &str) -> String {
    format!(
        "unknown word {word:?} (a color is default, black, red, green, yellow, blue, magenta, cyan, white, \
         bright-NAME or #rrggbb; modifiers are bold, dim, italic, underline and reverse)"
    )
}

/// Every role's paint: the defaults, with what `[theme]` sets on top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    paints: BTreeMap<String, Paint>,
}

impl Default for Theme {
    fn default() -> Theme {
        let paints = DEFAULTS
            .iter()
            .map(|(key, text)| {
                (
                    (*key).to_string(),
                    Paint::parse(text).expect("a valid default paint"),
                )
            })
            .collect();
        Theme { paints }
    }
}

impl Theme {
    /// Every key `[theme]` accepts: the roles, then `class.NAME`.
    pub fn keys() -> Vec<String> {
        ROLES
            .iter()
            .map(|(r, _)| (*r).to_string())
            .chain(CLASSES.iter().map(|c| format!("class.{}", c.name())))
            .collect()
    }

    /// Set a role's paint from its words. Errors name what is wrong (an unknown key or word).
    pub fn set(&mut self, key: &str, text: &str) -> Result<(), String> {
        if !Theme::keys().iter().any(|k| k == key) {
            return Err(format!("unknown key theme.{key}"));
        }
        let paint = Paint::parse(text)?;
        self.paints.insert(key.to_string(), paint);
        Ok(())
    }

    /// A role's paint (`failure`, `class.push`); plain for anything else.
    pub fn paint(&self, key: &str) -> Paint {
        self.paints.get(key).copied().unwrap_or_default()
    }

    /// A class's paint (`class.NAME`).
    pub fn class(&self, class: Class) -> Paint {
        self.paint(&format!("class.{}", class.name()))
    }
}

/// Whether to draw colors: not when `NO_COLOR` is set to anything but the empty string (no-color.org), nor on a
/// terminal that says it has none (`TERM=dumb`).
pub fn color_enabled(no_color: Option<&std::ffi::OsStr>, term: Option<&std::ffi::OsStr>) -> bool {
    no_color.is_none_or(std::ffi::OsStr::is_empty) && term.is_none_or(|t| t != "dumb")
}

/// `color_enabled` for this process's environment.
pub fn color_from_env() -> bool {
    color_enabled(
        std::env::var_os("NO_COLOR").as_deref(),
        std::env::var_os("TERM").as_deref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paints_parse_colors_backgrounds_and_modifiers() {
        assert_eq!(
            Paint::parse("bright-red bold").unwrap(),
            Paint {
                fg: Some(Color::Ansi(9)),
                bold: true,
                ..Paint::default()
            }
        );
        assert_eq!(
            Paint::parse("#8ec07c on #3c3836 underline").unwrap(),
            Paint {
                fg: Some(Color::Rgb(0x8e, 0xc0, 0x7c)),
                bg: Some(Color::Rgb(0x3c, 0x38, 0x36)),
                underline: true,
                ..Paint::default()
            }
        );
        assert_eq!(Paint::parse("plain").unwrap(), Paint::default());
        assert_eq!(Paint::parse("default").unwrap().fg, Some(Color::Default));
        for bad in ["", "orange", "#12345", "red blue", "on", "plain bold", "#gggggg"] {
            assert!(Paint::parse(bad).is_err(), "{bad:?} parsed");
        }
    }

    #[test]
    fn a_theme_knows_its_keys() {
        let mut theme = Theme::default();
        assert_eq!(theme.paint("failure").fg, Some(Color::Ansi(1)));
        assert!(theme.set("class.push", "#fabd2f").is_ok());
        assert_eq!(theme.class(Class::Push).fg, Some(Color::Rgb(0xfa, 0xbd, 0x2f)));
        assert!(theme.set("class.deploy", "red").is_err());
        assert!(theme.set("needs", "red").is_err());
    }

    #[test]
    fn no_color_is_any_non_empty_value() {
        use std::ffi::OsStr;
        assert!(color_enabled(None, Some(OsStr::new("xterm-256color"))));
        assert!(color_enabled(Some(OsStr::new("")), None));
        assert!(!color_enabled(Some(OsStr::new("1")), None));
        assert!(!color_enabled(Some(OsStr::new("0")), None));
        assert!(!color_enabled(None, Some(OsStr::new("dumb"))));
    }
}
