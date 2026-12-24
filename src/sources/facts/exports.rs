//! pot's `exports/1` (`tests/contracts/exports-1.schema.json`): a committed `exports.facts.json` listing every recipe
//! a repository's kits declare (`docs/concepts/commit-facts.md` §1). grove checks the shape it reads (each export's
//! `name`, `params` and `produces`, and each param's `required` and `default`) and reads leniently otherwise:
//! unknown fields are ignored, a `produces` it does not know is no `check/1`, and a name is kept as it is (only a
//! caller decides whether it is fit for a step: `check::export_name_ok`). Nothing in it is ever run: `command` is
//! for display only, and grove does not keep it.

use serde_json::{Map, Value};

pub const CONTRACT: &str = "exports/1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exports {
    pub exports: Vec<Export>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export {
    pub name: String,
    pub kit: Option<String>,
    /// `check/1`, another contract, or `None`.
    pub produces: Option<String>,
    /// The names of its params that are required and have no default (`default` null or absent).
    pub required: Vec<String>,
}

impl Export {
    /// Whether it produces `check/1`.
    pub fn produces_check(&self) -> bool {
        self.produces.as_deref() == Some(super::check::CONTRACT)
    }

    /// Whether it can run with `--params {}`: no param is required without a default.
    pub fn runs_without_params(&self) -> bool {
        self.required.is_empty()
    }
}

impl Exports {
    /// `4 recipes, 1 produces check/1`.
    pub fn summary(&self) -> String {
        let n = self.exports.len();
        let checks = self.exports.iter().filter(|e| e.produces_check()).count();
        let recipes = if n == 1 {
            "1 recipe".into()
        } else {
            format!("{n} recipes")
        };
        let verb = if checks == 1 { "produces" } else { "produce" };
        format!("{recipes}, {checks} {verb} check/1")
    }
}

/// An `exports/1` document, checked against the shape grove reads.
pub fn parse(value: &Value) -> Result<Exports, String> {
    let top = value.as_object().ok_or("not a JSON object")?;
    let list = field(top, "exports")?.as_array().ok_or("exports is not a list")?;
    let exports = list
        .iter()
        .enumerate()
        .map(|(i, e)| export(e).map_err(|why| format!("exports[{i}].{why}")))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Exports { exports })
}

fn export(value: &Value) -> Result<Export, String> {
    let e = value.as_object().ok_or("is not an object")?;
    let name = field(e, "name")?.as_str().ok_or("name is not a string")?;
    if name.is_empty() {
        return Err("name is empty".into());
    }
    let kit = e.get("kit").and_then(Value::as_str).map(str::to_string);
    let produces = match field(e, "produces")? {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        _ => return Err("produces is not a string or null".into()),
    };
    let params = field(e, "params")?.as_array().ok_or("params is not a list")?;
    let mut required = Vec::new();
    for (i, p) in params.iter().enumerate() {
        let p = p
            .as_object()
            .ok_or_else(|| format!("params[{i}] is not an object"))?;
        let pname = p
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("params[{i}].name is not a string"))?;
        let is_required = field(p, "required")
            .map_err(|why| format!("params[{i}].{why}"))?
            .as_bool()
            .ok_or_else(|| format!("params[{i}].required is not true or false"))?;
        let has_default = p.get("default").is_some_and(|d| !d.is_null());
        if is_required && !has_default {
            required.push(pname.to_string());
        }
    }
    Ok(Export {
        name: name.to_string(),
        kit,
        produces,
        required,
    })
}

fn field<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a Value, String> {
    object.get(key).ok_or_else(|| format!("{key} is missing"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_exports() {
        let doc = json!({"contract": "exports/1", "exports": [
            {"name": "gate", "kit": "self", "params": [], "produces": "check/1"},
            {"name": "brief", "params": [
                {"name": "m", "required": true, "default": null},
                {"name": "d", "required": false, "default": true},
                {"name": "k", "required": true, "default": "x"}
            ], "produces": null},
            {"name": "review", "params": [], "produces": "review/1"},
        ]});
        let e = parse(&doc).unwrap();
        assert_eq!(e.summary(), "3 recipes, 1 produces check/1");
        assert!(e.exports[0].produces_check() && e.exports[0].runs_without_params());
        assert_eq!(e.exports[1].required, ["m"]);
        assert!(!e.exports[2].produces_check());
    }

    #[test]
    fn rejects_the_wrong_shape() {
        let bad = |doc: Value| parse(&doc).unwrap_err();
        assert_eq!(bad(json!({})), "exports is missing");
        assert_eq!(
            bad(json!({"exports": [{"name": "g", "params": []}]})),
            "exports[0].produces is missing"
        );
        assert_eq!(
            bad(json!({"exports": [{"name": "g", "params": [{"name": "p"}], "produces": null}]})),
            "exports[0].params[0].required is missing"
        );
    }
}
