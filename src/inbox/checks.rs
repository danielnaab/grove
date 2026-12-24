//! Items from commit facts (`docs/concepts/commit-facts.md` §5): `check.failed` and `check.unrun`, from `check/1`
//! notes on the main checkout's `HEAD^{tree}` and `exports/1` at its `HEAD`. (Stub: being built.)

use std::collections::BTreeMap;

use serde_json::Value;

use super::Draft;
use crate::commands::Setup;
use crate::context::Context;
use crate::fact::Fact;
use crate::sources::State;

#[allow(dead_code)] // Until the producer is built.
pub const FAILED: &str = "check.failed";
#[allow(dead_code)]
pub const UNRUN: &str = "check.unrun";

pub fn items(_ctx: &Context, _setup: &Setup) -> (Vec<Draft>, State) {
    (Vec::new(), State::Ok)
}

/// A `check.failed`'s sentence.
pub fn failed_sentence(title: &str, _facts: &BTreeMap<String, Fact<Value>>) -> String {
    format!("{title}.")
}

/// A `check.unrun`'s sentence.
pub fn unrun_sentence(title: &str, _facts: &BTreeMap<String, Fact<Value>>) -> String {
    format!("{title}.")
}
