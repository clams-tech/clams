#![doc = "JSON field projection for global `--fields` filtering across CLI outputs."]

use serde_json::{Map, Value};

#[doc = "Projects a JSON object to the requested field names at top level and inside collection arrays."]
pub(crate) fn project_json_fields(value: Value, fields: &[String]) -> Value {
    if fields.is_empty() {
        return value;
    }
    let Value::Object(mut map) = value else {
        return value;
    };
    let collection_keys = [
        "items",
        "rows",
        "networks",
        "connections",
        "accounts",
        "tiers",
    ];
    let mut out = Map::new();
    for meta in ["schema", "next", "next_command"] {
        if let Some(val) = map.remove(meta)
            && (meta == "schema" || fields.iter().any(|f| f == meta) || !val.is_null())
        {
            out.insert(meta.to_owned(), val);
        }
    }
    for (key, val) in map {
        if fields.iter().any(|f| f == &key) {
            out.insert(key, val);
            continue;
        }
        let sub_fields = sub_fields_for(&key, fields);
        if collection_keys.contains(&key.as_str())
            && let Value::Array(items) = val
        {
            let projected_items: Vec<Value> = items
                .into_iter()
                .map(|item| filter_object_keys(item, &sub_fields))
                .collect();
            let matched = projected_items
                .iter()
                .any(|item| item.as_object().is_some_and(|obj| !obj.is_empty()));
            if matched {
                out.insert(key, Value::Array(projected_items));
            }
        }
    }
    Value::Object(out)
}

fn sub_fields_for<'a>(collection: &str, fields: &'a [String]) -> Vec<&'a str> {
    let prefix = format!("{collection}.");
    fields
        .iter()
        .filter_map(|field| {
            if let Some(rest) = field.strip_prefix(&prefix) {
                Some(rest)
            } else if !field.contains('.') {
                Some(field.as_str())
            } else {
                None
            }
        })
        .collect()
}

fn filter_object_keys(value: Value, fields: &[&str]) -> Value {
    let Value::Object(map) = value else {
        return value;
    };
    let filtered: Map<String, Value> = map
        .into_iter()
        .filter(|(key, _)| fields.contains(&key.as_str()))
        .collect();
    Value::Object(filtered)
}
