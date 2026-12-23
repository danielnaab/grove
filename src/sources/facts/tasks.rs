//! notebook-kit's `tasks/1` (`tests/contracts/tasks-1.schema.json`): a notebook's tasks, with `active` and
//! `surface_on` (the earlier of `review_on` and `due`, for an active task) worked out by the kit. grove checks the
//! schema's shape (required fields and their types, dates as `YYYY-MM-DD`) and reads leniently otherwise: unknown
//! fields are ignored, and a `status` or `priority` it does not know is kept as it is, never acted on.

use serde_json::{Map, Value};

use crate::date::Date;

pub const CONTRACT: &str = "tasks/1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tasks {
    /// The notebook's tasks folder, in the tree.
    pub tasks_path: String,
    pub tasks: Vec<Task>,
    /// Files the kit could not read as tasks.
    pub skipped: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub id: String,
    /// The task's file, in the tree.
    pub path: String,
    pub title: String,
    pub status: Option<String>,
    pub updated: Option<Date>,
    pub due: Option<Date>,
    pub review_on: Option<Date>,
    pub active: bool,
    pub surface_on: Option<Date>,
}

impl Task {
    /// Whether the task asks to be looked at by `today`: active, and its `surface_on` on or before it.
    pub fn surfaces(&self, today: Date) -> bool {
        self.active && self.surface_on.is_some_and(|d| d <= today)
    }

    /// The task's short name: its file's name without `.md`, or its folder's for a `README.md`.
    pub fn slug(&self) -> &str {
        let mut parts = self.path.rsplit('/');
        let file = parts.next().unwrap_or(&self.path);
        if file.eq_ignore_ascii_case("README.md") {
            if let Some(dir) = parts.next() {
                return dir;
            }
        }
        file.strip_suffix(".md").unwrap_or(file)
    }
}

impl Tasks {
    pub fn active(&self) -> usize {
        self.tasks.iter().filter(|t| t.active).count()
    }

    pub fn to_review(&self, today: Date) -> usize {
        self.tasks.iter().filter(|t| t.surfaces(today)).count()
    }

    /// `3 active, 1 to review`.
    pub fn summary(&self, today: Date) -> String {
        format!("{} active, {} to review", self.active(), self.to_review(today))
    }
}

/// A `tasks/1` document, checked against the schema's shape.
pub fn parse(value: &Value) -> Result<Tasks, String> {
    let top = value.as_object().ok_or("not a JSON object")?;
    let producer = field(top, "producer")?
        .as_object()
        .ok_or("producer is not an object")?;
    for key in ["tool", "version"] {
        string(producer, key).map_err(|e| format!("producer.{e}"))?;
    }
    let tasks_path = string(top, "tasks_path")?;
    if tasks_path.is_empty() {
        return Err("tasks_path is empty".into());
    }
    let skipped = field(top, "skipped")?.as_array().ok_or("skipped is not a list")?;
    for (i, s) in skipped.iter().enumerate() {
        let s = s
            .as_object()
            .ok_or_else(|| format!("skipped[{i}] is not an object"))?;
        for key in ["path", "reason"] {
            string(s, key).map_err(|e| format!("skipped[{i}].{e}"))?;
        }
    }
    let tasks = field(top, "tasks")?
        .as_array()
        .ok_or("tasks is not a list")?
        .iter()
        .enumerate()
        .map(|(i, t)| task(t).map_err(|e| format!("tasks[{i}].{e}")))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Tasks {
        tasks_path: tasks_path.to_string(),
        tasks,
        skipped: skipped.len(),
    })
}

fn task(value: &Value) -> Result<Task, String> {
    let t = value.as_object().ok_or("is not an object")?;
    let id = string(t, "id")?;
    let path = string(t, "path")?;
    for (key, v) in [("id", id), ("path", path)] {
        if v.is_empty() {
            return Err(format!("{key} is empty"));
        }
    }
    let title = string(t, "title")?;
    for key in ["description", "status", "owner", "project", "priority"] {
        optional_string(t, key)?;
    }
    for key in ["contexts", "blocked_by", "blockers_open"] {
        let list = field(t, key)?
            .as_array()
            .ok_or_else(|| format!("{key} is not a list"))?;
        if list.iter().any(|v| !v.is_string()) {
            return Err(format!("{key} is not a list of strings"));
        }
    }
    for key in ["created", "completed"] {
        date(t, key)?;
    }
    let active = field(t, "active")?
        .as_bool()
        .ok_or("active is not true or false")?;
    Ok(Task {
        id: id.to_string(),
        path: path.to_string(),
        title: title.to_string(),
        status: optional_string(t, "status")?.map(str::to_string),
        updated: date(t, "updated")?,
        due: date(t, "due")?,
        review_on: date(t, "review_on")?,
        active,
        surface_on: date(t, "surface_on")?,
    })
}

fn field<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a Value, String> {
    object.get(key).ok_or_else(|| format!("{key} is missing"))
}

fn string<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a str, String> {
    field(object, key)?
        .as_str()
        .ok_or_else(|| format!("{key} is not a string"))
}

fn optional_string<'a>(object: &'a Map<String, Value>, key: &str) -> Result<Option<&'a str>, String> {
    match field(object, key)? {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s)),
        _ => Err(format!("{key} is not a string or null")),
    }
}

fn date(object: &Map<String, Value>, key: &str) -> Result<Option<Date>, String> {
    match optional_string(object, key) {
        Ok(None) => Ok(None),
        Ok(Some(text)) => Date::parse(text)
            .map(Some)
            .ok_or_else(|| format!("{key} is not a date (YYYY-MM-DD)")),
        Err(_) => Err(format!("{key} is not a date or null")),
    }
}
