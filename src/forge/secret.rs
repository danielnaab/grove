//! The forge read credential: obtained by running the argv in `[forges.NAME] credential`, held in memory for one
//! refresh, and never printed, logged or stored (forge note §6; AGENTS.md, "No stored secrets").
//!
//! - The argv runs without a shell, with `~` expanded in its words, stdin closed, stderr discarded, and 10 seconds
//!   to finish. The first line of stdout, trimmed, is the credential.
//! - `Secret`'s `Debug` and `Display` print `***`. Its bytes leave it only through `header_value`, which the HTTP
//!   seam puts in the `Authorization` header and nowhere else.
//! - A failure is reported by what happened (not found, exit status, no output), never with the command's output.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::context::Context;

const DEADLINE: Duration = Duration::from_secs(10);

/// A credential. It is never shown: `Debug` and `Display` print `***`.
pub struct Secret(String);

impl Secret {
    /// `SCHEME VALUE`, for the `Authorization` header only.
    pub fn header_value(&self, scheme: &str) -> String {
        format!("{scheme} {}", self.0)
    }

    /// A secret for unit tests.
    #[cfg(test)]
    pub fn from_test(text: &str) -> Secret {
        Secret(text.to_string())
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}

impl std::fmt::Display for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}

/// Why there is no credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Missing {
    /// No `credential` in the forge's config.
    NotConfigured,
    /// The program is not on `PATH` (like an absent tool: not partial).
    Absent(String),
    /// It ran and failed, timed out, or printed nothing usable.
    Failed(String),
}

impl Missing {
    pub fn reason(&self) -> String {
        match self {
            Missing::NotConfigured => "no credential configured".into(),
            Missing::Absent(r) | Missing::Failed(r) => r.clone(),
        }
    }
}

/// Run the credential command. The value it prints is returned only inside a `Secret`.
pub fn obtain(ctx: &Context, argv: Option<&[String]>) -> Result<Secret, Missing> {
    let Some((program, words)) = argv.and_then(<[String]>::split_first) else {
        return Err(Missing::NotConfigured);
    };
    let program = ctx.expand(program);
    let shown = program.display().to_string();
    let found = if program.components().count() > 1 {
        program.is_file().then(|| program.clone())
    } else {
        crate::sources::on_path(&shown)
    };
    let Some(path) = found else {
        return Err(Missing::Absent(format!("credential command {shown} not found")));
    };
    let mut child = Command::new(path)
        .args(words.iter().map(|a| ctx.expand(a)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| Missing::Failed(format!("credential command {shown} did not start: {}", e.kind())))?;
    let mut stdout = child.stdout.take().expect("stdout is piped");
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.read_to_end(&mut out);
        out
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < DEADLINE => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Missing::Failed(format!(
                    "credential command {shown} did not finish in {}s",
                    DEADLINE.as_secs()
                )));
            }
        }
    };
    let out = reader.join().unwrap_or_default();
    if !status.success() {
        let how = status
            .code()
            .map_or_else(|| "was killed".to_string(), |c| format!("exited {c}"));
        return Err(Missing::Failed(format!("credential command {shown} {how}")));
    }
    let text = String::from_utf8(out).unwrap_or_default();
    let first = text.lines().next().unwrap_or_default().trim();
    if first.is_empty() {
        return Err(Missing::Failed(format!(
            "credential command {shown} printed nothing"
        )));
    }
    if !first.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Missing::Failed(format!(
            "credential command {shown} printed something that cannot be a credential"
        )));
    }
    Ok(Secret(first.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_shown() {
        let s = Secret::from_test("hunter2");
        assert_eq!(format!("{s} {s:?}"), "*** ***");
        assert_eq!(s.header_value("token"), "token hunter2");
    }
}
