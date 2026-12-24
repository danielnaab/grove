//! The CLI reference in `docs/reference/cli/` is the spec: run every transcript against a fixture world.
//!
//! `sync.md` fetches, which moves remote-tracking refs, so it gets a world of its own; so does `do.md`, which runs
//! steps and writes the action log. `rollout.md`, `here.md`,
//! `inbox.md`, `show.md` and `watch.md` run in the estate (providers, consumers, host reports, pot runs). The other
//! transcripts only read and share one. `forge.md` runs against fake forges, in `tests/forge.rs`.
//! `TRYCMD=overwrite cargo test` rewrites expected output; review that diff like code.

mod common;

use common::World;

fn cases(world: &World) -> trycmd::TestCases {
    let cases = trycmd::TestCases::new();
    cases.register_bin("grove", world.grove_bin());
    for (key, value) in world.env() {
        cases.env(key, value);
    }
    cases
        .insert_var("[HOME]", world.home.display().to_string())
        .expect("[HOME] substitution");
    cases
}

#[test]
fn read_only_transcripts() {
    let world = World::build();
    cases(&world)
        .case("docs/reference/cli/*.md")
        .skip("docs/reference/cli/sync.md")
        .skip("docs/reference/cli/rollout.md")
        .skip("docs/reference/cli/here.md")
        .skip("docs/reference/cli/inbox.md")
        .skip("docs/reference/cli/show.md")
        .skip("docs/reference/cli/do.md")
        .skip("docs/reference/cli/log.md")
        .skip("docs/reference/cli/snooze.md")
        .skip("docs/reference/cli/forge.md")
        .skip("docs/reference/cli/merge.md")
        .skip("docs/reference/cli/watch.md")
        .skip("docs/reference/cli/runner.md")
        .skip("docs/reference/cli/facts.md")
        .skip("docs/reference/cli/tasks.md")
        .skip("docs/reference/cli/checks.md")
        .run();
}

#[test]
fn estate_transcripts() {
    let world = World::estate();
    cases(&world)
        .case("docs/reference/cli/rollout.md")
        .case("docs/reference/cli/here.md")
        .case("docs/reference/cli/inbox.md")
        .case("docs/reference/cli/show.md")
        .case("docs/reference/cli/watch.md")
        .run();
}

/// `grove do` runs steps and writes the action log, so it gets an estate of its own; `log.md` reads that log
/// afterwards.
#[test]
fn do_transcripts() {
    let world = World::estate();
    cases(&world).case("docs/reference/cli/do.md").run();
    cases(&world).case("docs/reference/cli/log.md").run();
}

/// Snoozing writes hidden.json, so it gets an estate of its own.
#[test]
fn hide_transcripts() {
    let world = World::estate();
    cases(&world).case("docs/reference/cli/snooze.md").run();
}

#[test]
fn sync_transcript() {
    let world = World::build();
    cases(&world).case("docs/reference/cli/sync.md").run();
}

/// pot runners' published status (`pot-runner-status/1`) gets a world of its own: `world.sh DIR runner`. Its status
/// files are the test's user's, which only the `test-hooks` feature trusts in place of root's.
#[cfg(feature = "test-hooks")]
#[test]
fn runner_transcript() {
    let world = World::runner();
    let cases = cases(&world);
    cases
        .insert_var("[ROOT]", world.root.display().to_string())
        .expect("[ROOT] substitution");
    cases.case("docs/reference/cli/runner.md").run();
}

/// Repository facts (`world.sh DIR facts`): `grove facts`, the status facts section, and `task.review` items, with
/// today pinned (`GROVE_TEST_TODAY`, which only the `test-hooks` feature reads).
#[cfg(feature = "test-hooks")]
#[test]
fn facts_transcripts() {
    let world = World::facts();
    cases(&world)
        .case("docs/reference/cli/facts.md")
        .case("docs/reference/cli/tasks.md")
        .run();
}

/// Commit facts (`world.sh DIR checks`): `check/1` notes on trees and `exports/1`, in `grove status`, `grove facts`
/// and the inbox (`check.failed`, `check.unrun`, `facts.unpushed`), with today pinned as for the facts transcripts.
#[cfg(feature = "test-hooks")]
#[test]
fn checks_transcript() {
    let world = World::checks();
    cases(&world).case("docs/reference/cli/checks.md").run();
}
