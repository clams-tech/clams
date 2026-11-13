#![doc = "Plain `--plain` rendering of one result document as tab-separated key/value lines."]

use serde_json::Value;

#[doc = "Renders `value` as one `key<TAB>value` line per field for `--plain`."]
#[doc = ""]
#[doc = "Nested object fields use dotted keys and array elements their zero-based index, so"]
#[doc = "`networks.0.rows.1.quantity` names one field of a report row. Strings print as stored, null"]
#[doc = "prints `unset`, empty objects and arrays print `{}` and `[]`, and strings containing tabs or"]
#[doc = "line breaks print JSON-quoted so each field stays on one line. A value that is not an object"]
#[doc = "prints under the `value` key."]
#[must_use]
pub(crate) fn plain_record(value: &Value) -> String {
    let mut lines = Vec::new();
    match value {
        Value::Object(_) => push_fields(&mut lines, "", value),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            push_fields(&mut lines, "value", value);
        }
    }
    lines.join("\n")
}

fn push_fields(lines: &mut Vec<String>, prefix: &str, value: &Value) {
    match value {
        Value::Object(fields) => {
            if fields.is_empty() && !prefix.is_empty() {
                lines.push(format!("{prefix}\t{{}}"));
            }
            for (name, field) in fields {
                push_fields(lines, &key(prefix, name), field);
            }
        }
        Value::Array(items) => {
            if items.is_empty() {
                lines.push(format!("{prefix}\t[]"));
            }
            for (index, item) in items.iter().enumerate() {
                push_fields(lines, &key(prefix, &index.to_string()), item);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            lines.push(format!("{prefix}\t{}", scalar(value)));
        }
    }
}

fn key(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}.{name}")
    }
}

fn scalar(value: &Value) -> String {
    match value {
        Value::Null => "unset".to_owned(),
        Value::String(text) if !text.contains(['\t', '\n', '\r']) => text.clone(),
        Value::String(_)
        | Value::Bool(_)
        | Value::Number(_)
        | Value::Array(_)
        | Value::Object(_) => value.to_string(),
    }
}
