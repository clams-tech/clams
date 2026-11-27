#![doc = r" One table row per previewed source row: its number, result and the detail that explains it."]

use serde_json::Value;

#[doc = r" The `ROW`, `RESULT` and `DETAIL` cells of one previewed row, read from any statement,"]
#[doc = r" Lightning, onchain or Liquid preview row."]
pub(super) fn row(row: &Value) -> Vec<String> {
    let number = row
        .get("row_number")
        .map_or_else(String::new, Value::to_string);
    let (result, detail) = match row.get("event") {
        Some(event) => statement(event),
        None => evidence(row),
    };
    vec![number, result, detail]
}

#[doc = r" A statement row's prepared event: its disposition and identity, or its review reason."]
fn statement(event: &Value) -> (String, String) {
    let Some(disposition) = event.get("disposition").and_then(Value::as_object) else {
        return ("skipped".to_owned(), String::new());
    };
    let Some((kind, facts)) = disposition.iter().next() else {
        return ("skipped".to_owned(), String::new());
    };
    let result = match kind.as_str() {
        "Review" | "Unavailable" => "review".to_owned(),
        other => other.to_lowercase(),
    };
    let detail = facts.get("reason").map_or_else(
        || {
            event
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        },
        describe,
    );
    (result, detail)
}

#[doc = r" A review reason as words: text as written, and a structured reason as its variant path,"]
#[doc = r" such as `Source: MissingAmount fee`."]
fn describe(reason: &Value) -> String {
    match reason {
        Value::String(text) => text.clone(),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, value)| match value {
                Value::Null => name.clone(),
                Value::Object(_) => format!("{name}: {}", describe(value)),
                Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
                    format!("{name} {}", describe(value))
                }
            })
            .collect::<Vec<_>>()
            .join(", "),
        Value::Array(items) => items.iter().map(describe).collect::<Vec<_>>().join(" "),
        Value::Null | Value::Bool(_) | Value::Number(_) => reason.to_string(),
    }
}

#[doc = r" A Lightning, onchain or Liquid row: its review reason, or the record it identifies."]
fn evidence(row: &Value) -> (String, String) {
    if let Some(reason) = row.get("review").and_then(Value::as_str) {
        return ("review".to_owned(), reason.to_owned());
    }
    let identity = row
        .get("txid")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            row.get("record")
                .and_then(Value::as_object)
                .and_then(|record| record.keys().next().cloned())
        })
        .unwrap_or_default();
    ("ready".to_owned(), identity)
}
