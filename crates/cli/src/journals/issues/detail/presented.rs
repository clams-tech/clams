#![doc = r" Line builder and value formats shared by issue-detail presentations."]

use std::fmt::Display;

use serde::Serialize;
use serde_json::Value;

use crate::storage::CliResult;

#[doc = r" One issue detail as its JSON value and its readable lines."]
pub(in crate::journals::issues) struct Presented {
    pub(in crate::journals::issues) json: Value,
    pub(in crate::journals::issues) lines: Vec<String>,
}

impl Presented {
    pub(super) fn new(kind: &str, json: Value) -> Self {
        Self {
            json,
            lines: vec![format!("Detail: {kind}")],
        }
    }

    pub(super) fn tagged(kind: &str, detail: &impl Serialize) -> CliResult<Self> {
        let Value::Object(mut fields) = serde_json::to_value(detail)? else {
            return Err("journal issue detail is not a JSON object".into());
        };
        fields.insert("detail_kind".to_owned(), Value::String(kind.to_owned()));
        Ok(Self::new(kind, Value::Object(fields)))
    }

    pub(super) fn json_field(mut self, key: &str, value: Value) -> Self {
        if let Value::Object(fields) = &mut self.json {
            fields.insert(key.to_owned(), value);
        }
        self
    }

    pub(super) fn field(mut self, label: &str, value: impl Display) -> Self {
        self.lines.push(format!("{label}: {value}"));
        self
    }

    pub(super) fn list(mut self, label: &str, items: impl IntoIterator<Item = String>) -> Self {
        let items = items
            .into_iter()
            .map(|item| format!("  {item}"))
            .collect::<Vec<_>>();
        if items.is_empty() {
            self.lines.push(format!("{label}: none"));
        } else {
            self.lines.push(format!("{label}:"));
            self.lines.extend(items);
        }
        self
    }
}

pub(super) fn optional(value: Option<impl Display>) -> String {
    value.map_or_else(|| "-".to_owned(), |value| value.to_string())
}

pub(super) fn serde_name(value: &impl Serialize) -> CliResult<String> {
    serde_json::to_value(value)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "journal issue detail value has no name".into())
}
