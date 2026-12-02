//! The one HTTP seam: `get`. There is no other method, so grove has no way to write to a forge, whatever its
//! credential could do (forge note §6, "Read-only by construction").
//!
//! - HTTPS only, except a loopback address (the tests' fake forge).
//! - Redirects are not followed, so the credential never reaches another host.
//! - Timeouts: 5 s to connect, 15 s per request, and never past the refresh's deadline.
//! - Errors are built from the URL's path and the error's kind, never from a request or its headers.

use std::time::{Duration, Instant};

use super::secret::Secret;

const CONNECT: Duration = Duration::from_secs(5);
const PER_REQUEST: Duration = Duration::from_secs(15);
/// The largest body grove reads (a page of 100 pull requests is well under 1 MiB).
const BODY_LIMIT: u64 = 8 * 1024 * 1024;

/// A response: status, headers (names lowercase) and the body as text.
#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// A request that got no response: why, in words that hold no header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transport(pub String);

/// GET, and nothing else.
pub trait Http: Sync {
    /// GET `url` with `headers`, and `Authorization: SCHEME CREDENTIAL` when `auth` is given, before `deadline`.
    fn get(
        &self,
        url: &str,
        auth: Option<(&str, &Secret)>,
        headers: &[(&str, &str)],
        deadline: Instant,
    ) -> Result<Response, Transport>;
}

/// The real client: ureq, blocking, TLS by the platform (native-tls).
pub struct Ureq {
    agent: ureq::Agent,
}

impl Default for Ureq {
    fn default() -> Self {
        Ureq::new()
    }
}

impl Ureq {
    pub fn new() -> Ureq {
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_connect(Some(CONNECT))
            .timeout_global(Some(PER_REQUEST))
            .user_agent(concat!("grove/", env!("CARGO_PKG_VERSION")))
            .tls_config(tls)
            .build();
        Ureq { agent: config.into() }
    }
}

impl Http for Ureq {
    fn get(
        &self,
        url: &str,
        auth: Option<(&str, &Secret)>,
        headers: &[(&str, &str)],
        deadline: Instant,
    ) -> Result<Response, Transport> {
        let shown = path_of(url);
        if !(url.starts_with("https://") || loopback_http(url)) {
            return Err(Transport(format!("{shown}: not an https URL")));
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Transport(format!("{shown}: the refresh's deadline passed")));
        }
        let mut request = self.agent.get(url);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        if let Some((scheme, secret)) = auth {
            request = request.header("Authorization", secret.header_value(scheme));
        }
        let mut request = request
            .config()
            .timeout_global(Some(left.min(PER_REQUEST)))
            .build();
        if loopback_http(url) {
            // A proxy from the environment must never see a plain-text credential.
            request = request.config().proxy(None).build();
        }
        let mut response = request
            .call()
            .map_err(|e| Transport(format!("{shown}: {}", kind(&e))))?;
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .filter_map(|(n, v)| Some((n.as_str().to_ascii_lowercase(), v.to_str().ok()?.to_string())))
            .collect();
        let body = response
            .body_mut()
            .with_config()
            .limit(BODY_LIMIT)
            .read_to_string()
            .map_err(|e| Transport(format!("{shown}: reading the body: {}", kind(&e))))?;
        Ok(Response {
            status,
            headers,
            body,
        })
    }
}

/// `http://` to a loopback address.
fn loopback_http(url: &str) -> bool {
    url.strip_prefix("http://")
        .and_then(|rest| rest.split('/').next())
        .is_some_and(crate::config::loopback)
}

/// A URL's path and query, for messages: `/api/v1/user`.
pub fn path_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.find('/').map_or("/", |i| &rest[i..])
}

/// A transport error's kind, in words. Never the error's own text, which could quote a request.
fn kind(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Timeout(_) => "timed out".into(),
        ureq::Error::HostNotFound => "host not found".into(),
        ureq::Error::ConnectionFailed => "connection failed".into(),
        ureq::Error::Io(io) => format!("i/o error ({})", io.kind()),
        ureq::Error::Tls(_) | ureq::Error::NativeTls(_) | ureq::Error::Der(_) => "TLS error".into(),
        ureq::Error::BodyExceedsLimit(_) => "the response is too large".into(),
        ureq::Error::TooManyRedirects | ureq::Error::RedirectFailed => "redirected".into(),
        ureq::Error::Protocol(_) => "HTTP protocol error".into(),
        _ => "request failed".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_loopback() {
        assert_eq!(path_of("https://h.example/api/v1/user?x=1"), "/api/v1/user?x=1");
        assert_eq!(path_of("https://h.example"), "/");
        assert!(loopback_http("http://127.0.0.1:4000/api"));
        assert!(!loopback_http("http://git.example.org/api"));
    }
}
