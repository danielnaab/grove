//! A fake forge on `127.0.0.1` for grove's forge tests (forge note §14). std only: HTTP/1.1, one thread per
//! connection, `Connection: close`.
//!
//! - Routes come from a fixture file, `tests/fixtures/forge/KIND.json`: `{"PATH?QUERY": {"body": JSON, "headers":
//!   {NAME: VALUE}}}`. `{base}` in a header value is the server's `http://127.0.0.1:PORT` (for `Link`).
//! - `etags`: every response carries an `ETag` (a digest of its body), and a matching `If-None-Match` gets a 304,
//!   as GitHub does. Forgejo sends none.
//! - A request without the expected `Authorization` gets a 401.
//! - `set(KEY, Override)` makes one route (or `*`, every route) answer a status, a rate limit, or stall.
//! - `sequence(KEY, BODIES)` answers `KEY` with each body in turn, the last for good (a forge that changes between
//!   reads). `stage(NAME, ROUTES)` holds routes until a request for `/__fake/apply/NAME` (no credential needed: a
//!   stub tool's way to change the forge, as `gh pr merge` would) puts them.
//! - Every request is logged: method, path and query, its `If-None-Match`, and whether `Authorization` was present
//!   and equal to the expected one. Never the header's value.
#![allow(dead_code)] // each test binary uses a different part of this module

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Logged {
    pub method: String,
    pub path: String,
    pub if_none_match: Option<String>,
    /// `ok` (present and expected), `wrong`, or `none`.
    pub auth: &'static str,
}

#[derive(Debug, Clone)]
pub enum Override {
    Status(u16),
    /// 403 with `X-RateLimit-Remaining: 0` and a reset this many seconds ahead.
    RateLimited(u64),
    Stall(Duration),
}

struct Route {
    body: String,
    headers: Vec<(String, String)>,
}

struct Inner {
    routes: BTreeMap<String, Route>,
    sequences: BTreeMap<String, std::collections::VecDeque<String>>,
    staged: BTreeMap<String, Vec<(String, String)>>,
    overrides: BTreeMap<String, Override>,
    log: Vec<Logged>,
}

pub struct FakeForge {
    pub port: u16,
    etags: bool,
    expected_auth: String,
    inner: Arc<Mutex<Inner>>,
}

impl FakeForge {
    /// Serve `tests/fixtures/forge/{kind}.json`. `scheme` is what `Authorization` must start with (`token`,
    /// `Bearer`), followed by `credential`.
    pub fn start(kind: &str, scheme: &str, credential: &str, etags: bool) -> FakeForge {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind 127.0.0.1");
        let port = listener.local_addr().expect("local addr").port();
        let base = format!("http://127.0.0.1:{port}");
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/forge")
            .join(format!("{kind}.json"));
        let text = std::fs::read_to_string(&file).expect("forge fixture");
        let fixture: BTreeMap<String, serde_json::Value> = serde_json::from_str(&text).expect("fixture JSON");
        let routes = fixture
            .into_iter()
            .filter(|(k, _)| k.starts_with('/'))
            .map(|(key, value)| {
                let body = serde_json::to_string(&value["body"]).expect("body");
                let headers = value["headers"]
                    .as_object()
                    .map(|h| {
                        h.iter()
                            .map(|(n, v)| {
                                (n.clone(), v.as_str().unwrap_or_default().replace("{base}", &base))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                (key, Route { body, headers })
            })
            .collect();
        let inner = Arc::new(Mutex::new(Inner {
            routes,
            sequences: BTreeMap::new(),
            staged: BTreeMap::new(),
            overrides: BTreeMap::new(),
            log: Vec::new(),
        }));
        let forge = FakeForge {
            port,
            etags,
            expected_auth: format!("{scheme} {credential}"),
            inner: inner.clone(),
        };
        let expected = forge.expected_auth.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let inner = inner.clone();
                let expected = expected.clone();
                std::thread::spawn(move || {
                    let _ = serve(stream, &inner, &expected, etags);
                });
            }
        });
        forge
    }

    /// `http://127.0.0.1:PORT`.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// `127.0.0.1:PORT`: the forge's host in canonical ids.
    pub fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    pub fn set(&self, key: &str, o: Override) {
        self.inner.lock().unwrap().overrides.insert(key.to_string(), o);
    }

    /// Replace `from` with `to` in every route's path and body: a test points a fixture SHA at a commit it made.
    pub fn replace(&self, from: &str, to: &str) {
        let mut inner = self.inner.lock().unwrap();
        let routes = std::mem::take(&mut inner.routes);
        inner.routes = routes
            .into_iter()
            .map(|(key, route)| {
                (
                    key.replace(from, to),
                    Route {
                        body: route.body.replace(from, to),
                        headers: route.headers,
                    },
                )
            })
            .collect();
    }

    /// Answer `key` with this JSON body (no headers).
    pub fn put(&self, key: &str, body: &serde_json::Value) {
        self.inner.lock().unwrap().routes.insert(
            key.to_string(),
            Route {
                body: body.to_string(),
                headers: Vec::new(),
            },
        );
    }

    /// The body `key` answers now, when it has a route.
    pub fn body(&self, key: &str) -> Option<serde_json::Value> {
        let inner = self.inner.lock().unwrap();
        inner
            .routes
            .get(key)
            .map(|r| serde_json::from_str(&r.body).expect("a JSON body"))
    }

    /// Answer `key` with each body in turn; the last stays.
    pub fn sequence(&self, key: &str, bodies: &[serde_json::Value]) {
        self.inner
            .lock()
            .unwrap()
            .sequences
            .insert(key.to_string(), bodies.iter().map(ToString::to_string).collect());
    }

    /// Hold these routes until a request for `/__fake/apply/{name}` puts them.
    pub fn stage(&self, name: &str, routes: &[(&str, serde_json::Value)]) {
        self.inner.lock().unwrap().staged.insert(
            name.to_string(),
            routes
                .iter()
                .map(|(k, v)| ((*k).to_string(), v.to_string()))
                .collect(),
        );
    }

    pub fn clear(&self) {
        self.inner.lock().unwrap().overrides.clear();
    }

    pub fn log(&self) -> Vec<Logged> {
        self.inner.lock().unwrap().log.clone()
    }

    /// Take the log, leaving it empty.
    pub fn take_log(&self) -> Vec<Logged> {
        std::mem::take(&mut self.inner.lock().unwrap().log)
    }
}

/// Put the routes staged as `name`.
fn apply(inner: &mut Inner, name: &str) {
    for (key, body) in inner.staged.remove(name).unwrap_or_default() {
        inner.sequences.remove(&key);
        inner.routes.insert(
            key,
            Route {
                body,
                headers: Vec::new(),
            },
        );
    }
}

/// The next body of `path`'s sequence, when it has one: the last stays.
fn next_in_sequence(inner: &mut Inner, path: &str) -> Option<String> {
    let queue = inner.sequences.get_mut(path)?;
    if queue.len() > 1 {
        queue.pop_front()
    } else {
        queue.front().cloned()
    }
}

fn etag_of(body: &str) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    body.hash(&mut h);
    format!("\"{:016x}\"", h.finish())
}

#[allow(clippy::too_many_lines)] // one request, read, answered and written in order
fn serve(stream: TcpStream, inner: &Mutex<Inner>, expected: &str, etags: bool) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut words = line.split_whitespace();
    let method = words.next().unwrap_or_default().to_string();
    let path = words.next().unwrap_or_default().to_string();
    let mut auth = "none";
    let mut if_none_match = None;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 || header.trim().is_empty() {
            break;
        }
        let Some((name, value)) = header.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "authorization" => auth = if value == expected { "ok" } else { "wrong" },
            "if-none-match" => if_none_match = Some(value.to_string()),
            _ => {}
        }
    }
    // The key is the path under the API base: the fixture's keys start at /api/....
    let (status, headers, body, stall) = {
        let mut inner = inner.lock().unwrap();
        inner.log.push(Logged {
            method: method.clone(),
            path: path.clone(),
            if_none_match: if_none_match.clone(),
            auth,
        });
        let o = inner
            .overrides
            .get(&path)
            .or_else(|| inner.overrides.get("*"))
            .cloned();
        let mut stall = None;
        let answer: (u16, Vec<(String, String)>, String) = match o {
            Some(Override::Status(s)) => (s, Vec::new(), format!("{{\"message\":\"status {s}\"}}")),
            Some(Override::RateLimited(ahead)) => {
                let reset = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_secs()
                    + ahead;
                (
                    403,
                    vec![
                        ("X-RateLimit-Remaining".into(), "0".into()),
                        ("X-RateLimit-Reset".into(), reset.to_string()),
                    ],
                    "{\"message\":\"API rate limit exceeded\"}".into(),
                )
            }
            other => {
                if let Some(Override::Stall(d)) = other {
                    stall = Some(d);
                }
                if let Some(name) = path.strip_prefix("/__fake/apply/") {
                    apply(&mut inner, name);
                    (200, Vec::new(), "{}".into())
                } else if method != "GET" {
                    (405, Vec::new(), "{\"message\":\"Method Not Allowed\"}".into())
                } else if auth != "ok" {
                    (401, Vec::new(), "{\"message\":\"Unauthorized\"}".into())
                } else if let Some(body) = next_in_sequence(&mut inner, &path) {
                    let tag = etag_of(&body);
                    let headers = if etags {
                        vec![("ETag".into(), tag)]
                    } else {
                        Vec::new()
                    };
                    (200, headers, body)
                } else if let Some(route) = inner.routes.get(&path) {
                    let mut headers = route.headers.clone();
                    let tag = etag_of(&route.body);
                    if etags && if_none_match.as_deref() == Some(tag.as_str()) {
                        (304, vec![("ETag".into(), tag)], String::new())
                    } else {
                        if etags {
                            headers.push(("ETag".into(), tag));
                        }
                        (200, headers, route.body.clone())
                    }
                } else {
                    (404, Vec::new(), "{\"message\":\"Not Found\"}".into())
                }
            }
        };
        (answer.0, answer.1, answer.2, stall)
    };
    if let Some(d) = stall {
        std::thread::sleep(d);
    }
    let mut out = stream;
    let mut text = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (n, v) in headers {
        let _ = std::fmt::Write::write_fmt(&mut text, format_args!("{n}: {v}\r\n"));
    }
    text.push_str("\r\n");
    text.push_str(&body);
    out.write_all(text.as_bytes())?;
    out.flush()
}
