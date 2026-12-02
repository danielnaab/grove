//! Output that a transcript cannot show: stdout closed by its reader (`grove … | head -1`).

mod common;

use common::World;

/// A reader that has gone away: grove's first write gets `EPIPE`. Output stops quietly; the exit code is the
/// command's own, not a panic's 101.
#[test]
#[allow(clippy::incompatible_msrv)] // std::io::pipe (1.87) in a test only; the crate itself keeps 1.85
fn a_closed_stdout_ends_output_quietly() {
    let world = World::build();
    for args in [&["ls"][..], &["ls", "--json"], &["config", "check"]] {
        let (reader, writer) = std::io::pipe().expect("pipe");
        drop(reader);
        let mut cmd = world.grove(args);
        cmd.stdout(writer).stderr(std::process::Stdio::piped());
        let out = cmd.output().expect("run grove");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!stderr.contains("panicked"), "grove {args:?} panicked: {stderr}");
        assert_eq!(out.status.code(), Some(0), "grove {args:?}: {stderr}");
    }
}
