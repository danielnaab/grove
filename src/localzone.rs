//! The local zone's offset from UTC, std only (no new dependency, no command run).
//!
//! STUB: always UTC. To be implemented: `TZ` (a POSIX TZ string, or `:NAME`/`NAME` of a `TZif` file under `TZDIR`,
//! `/usr/share/zoneinfo`, `/etc/zoneinfo`), else `/etc/localtime`; UTC when none can be read.

/// Seconds to add to a UTC time `unix_secs` to get the local time.
pub fn offset(_unix_secs: i64) -> i64 {
    0
}
