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
    cases.register_bin("grove", std::path::Path::new(env!("CARGO_BIN_EXE_grove")));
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
        .skip("docs/reference/cli/watch.md")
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
