//! Items from facts notes refs (`docs/concepts/commit-facts.md` §5): `facts.unpushed`, a local
//! `refs/notes/facts/X` with commits its remote-tracking `refs/notes/remotes/REMOTE/facts/X` lacks. (Stub: being
//! built.)

use std::collections::BTreeMap;

use serde_json::Value;

use super::Draft;
use crate::commands::Setup;
use crate::context::Context;
use crate::fact::Fact;
use crate::sources::State;

#[allow(dead_code)] // Until the producer is built.
pub const KIND: &str = "facts.unpushed";

pub fn items(_ctx: &Context, _setup: &Setup) -> (Vec<Draft>, State) {
    (Vec::new(), State::Ok)
}

/// A `facts.unpushed`'s sentence.
pub fn sentence(title: &str, _facts: &BTreeMap<String, Fact<Value>>) -> String {
    format!("{title}.")
}
