//! From a remote URL to a forge page and an `owner/name`.
//!
//! `git@host:owner/name.git`, `ssh://[user@]host[:port]/owner/name.git`, `git://host/owner/name.git` and
//! `https://[user[:pass]@]host[:port]/owner/name[.git]` all become `https://host[:port]/owner/name` (an SSH port
//! is dropped, an HTTPS port kept). Userinfo is always dropped. A local path or `file://` remote has no forge page.
//!
//! A remote whose host is a configured forge's (its `url`'s host, or one of its `hosts`) is rewritten to that
//! forge's URL: its **canonical identity** (forge note §5, decision 6). `ssh://git@platform-vm:2222/daniel/notes`
//! becomes `https://git.example.org/daniel/notes` when `[forges.NAME] url = "https://git.example.org"` and
//! `hosts = ["platform-vm"]`, so `grove ls`, `grove open` and the inbox's ids do not change with a remote's spelling.
//!
//! The read-only forge adapters live below: `api` (the trait, its calls and conditional requests), `forgejo` and
//! `github` (one implementation each), `http` (the one `GET` seam), `secret` (the credential command), `cache`
//! (grove's forge cache) and `read` (a refresh, and the facts it gives).

pub mod api;
pub mod cache;
mod forgejo;
mod github;
pub mod http;
pub mod read;
pub mod secret;

use crate::config::{ForgeConfig, ForgeKind};
use crate::git::Remote;

/// A forge page: `https://host/owner/name`, and the `owner/name` part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Forge {
    pub url: String,
    pub slug: String,
    /// The `[forges.NAME]` this repository is on, when one is configured.
    pub configured: Option<String>,
    pub kind: Option<ForgeKind>,
}

impl Forge {
    /// The identity in ids: `host/owner/name`, the URL without its scheme.
    pub fn id(&self) -> &str {
        self.url
            .strip_prefix("https://")
            .or_else(|| self.url.strip_prefix("http://"))
            .unwrap_or(&self.url)
    }

    /// The host part of the URL as `parse` gave it.
    fn host(&self) -> &str {
        self.id().split('/').next().unwrap_or_default()
    }

    /// The owner: the slug's first part.
    pub fn owner(&self) -> &str {
        self.slug.split('/').next().unwrap_or_default()
    }

    /// The page of pull request `number`: `/pulls/N` on Forgejo (and on any forge grove does not know), `/pull/N`
    /// on GitHub.
    pub fn pull_url(&self, number: u64) -> String {
        let github =
            self.kind == Some(ForgeKind::GitHub) || (self.kind.is_none() && self.host() == "github.com");
        if github {
            format!("{}/pull/{number}", self.url)
        } else {
            format!("{}/pulls/{number}", self.url)
        }
    }

    /// Where CI runs are listed: `/actions` on both forges.
    pub fn ci_url(&self) -> String {
        format!("{}/actions", self.url)
    }
}

/// Rewrite a parsed remote to its forge's URL, when its host is one a configured forge serves.
pub fn canonical(forges: &[ForgeConfig], parsed: Forge) -> Forge {
    let host = parsed.host().to_string();
    match forges.iter().find(|f| f.serves(&host)) {
        Some(f) => Forge {
            url: format!("{}/{}", f.url, parsed.slug),
            slug: parsed.slug,
            configured: Some(f.name.clone()),
            kind: Some(f.kind),
        },
        None => parsed,
    }
}

/// The remote whose forge page grove shows: `origin` if present, else the first.
pub fn primary(remotes: &[Remote]) -> Option<&Remote> {
    remotes
        .iter()
        .find(|r| r.name == "origin")
        .or_else(|| remotes.first())
}

pub fn parse(url: &str) -> Option<Forge> {
    let (host, path) = if let Some((scheme, rest)) = url.split_once("://") {
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        let host = match scheme {
            "https" | "http" => host,
            "ssh" | "git" | "git+ssh" | "ssh+git" => host.split(':').next()?,
            _ => return None,
        };
        (host, path)
    } else {
        // scp-like: [user@]host:path. A colon after a slash is a local path, not a host.
        let (left, path) = url.split_once(':')?;
        if left.contains('/') || left.is_empty() || path.starts_with("//") {
            return None;
        }
        (left.rsplit_once('@').map_or(left, |(_, h)| h), path)
    };
    let slug = path
        .trim_matches('/')
        .trim_end_matches(".git")
        .trim_end_matches('/');
    if host.is_empty() || slug.is_empty() || !slug.contains('/') {
        return None;
    }
    Some(Forge {
        url: format!("https://{host}/{slug}"),
        slug: slug.to_string(),
        configured: None,
        kind: None,
    })
}

/// A URL's identity, for matching a pin with a repository: `host/owner/name`, lowercase, with no scheme, user,
/// SSH port, `.git`, `git+` prefix (flake URLs) or query. `None` for a local path.
pub fn identity(url: &str) -> Option<String> {
    let url = url.strip_prefix("git+").unwrap_or(url);
    let url = url.split(['?', '#']).next()?;
    parse(url).map(|f| f.url.trim_start_matches("https://").to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identities() {
        for url in [
            "git+https://github.com/DanielNaab/grove.git?ref=refs/tags/v0.1.0&shallow=1",
            "https://github.com/danielnaab/grove",
            "git@github.com:danielnaab/grove.git",
            "ssh://git@github.com:22/danielnaab/grove",
        ] {
            assert_eq!(
                identity(url).as_deref(),
                Some("github.com/danielnaab/grove"),
                "{url}"
            );
        }
        assert_eq!(identity("/srv/git/grove.git"), None);
    }

    fn page(url: &str) -> Option<String> {
        parse(url).map(|f| f.url)
    }

    #[test]
    fn forge_urls() {
        let want = Some("https://git.example.org/daniel/beta".to_string());
        for url in [
            "git@git.example.org:daniel/beta.git",
            "ssh://git@git.example.org:2222/daniel/beta.git",
            "ssh://git.example.org/daniel/beta",
            "https://git.example.org/daniel/beta.git",
            "https://daniel:hunter2@git.example.org/daniel/beta.git",
            "https://git.example.org/daniel/beta/",
            "git://git.example.org/daniel/beta.git",
        ] {
            assert_eq!(page(url), want, "{url}");
        }
        assert_eq!(
            page("https://host:8443/a/b.git").as_deref(),
            Some("https://host:8443/a/b")
        );
        assert_eq!(
            parse("git@host:group/sub/name.git").unwrap().slug,
            "group/sub/name"
        );
    }

    #[test]
    fn canonical_identity() {
        let forges = crate::config::Config::parse_text(
            "version = 1\n[forges.home]\nkind = \"forgejo\"\nurl = \"https://git.example.org\"\nhosts = [\"platform-vm\"]\nowners = [\"daniel\"]\n",
        )
        .forges;
        for url in [
            "ssh://git@platform-vm:2222/daniel/notes.git",
            "git@git.example.org:daniel/notes.git",
            "https://git.example.org/daniel/notes",
        ] {
            let f = canonical(&forges, parse(url).unwrap());
            assert_eq!(f.id(), "git.example.org/daniel/notes", "{url}");
            assert_eq!(f.configured.as_deref(), Some("home"));
            assert_eq!(f.pull_url(4), "https://git.example.org/daniel/notes/pulls/4");
        }
        let other = canonical(&forges, parse("git@github.com:danielnaab/grove.git").unwrap());
        assert_eq!(
            (other.id(), other.configured.as_deref()),
            ("github.com/danielnaab/grove", None)
        );
        assert_eq!(
            parse("git@github.com:danielnaab/grove.git").unwrap().pull_url(2),
            "https://github.com/danielnaab/grove/pull/2"
        );
    }

    #[test]
    fn local_remotes_have_no_forge_page() {
        for url in [
            "/srv/git/beta.git",
            "../beta",
            "file:///srv/git/beta.git",
            "./x:y/z",
            "beta",
        ] {
            assert_eq!(page(url), None, "{url}");
        }
    }
}
