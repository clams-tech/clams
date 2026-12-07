#![doc = "Recursive JSON field projection for global `--fields` filtering across CLI outputs."]

use std::collections::BTreeMap;

use serde_json::{Map, Value};

const COLLECTION_KEYS: &[&str] = &[
    "items",
    "rows",
    "networks",
    "connections",
    "accounts",
    "tiers",
];

#[derive(Default)]
struct FieldNode {
    include_self: bool,
    children: BTreeMap<String, Self>,
}

impl FieldNode {
    fn insert(&mut self, path: &str) {
        let mut current = self;
        for segment in path.split('.').map(str::trim).filter(|s| !s.is_empty()) {
            current = current.children.entry(segment.to_owned()).or_default();
        }
        current.include_self = true;
    }

    fn leaf_keys(&self) -> Vec<&str> {
        self.children
            .iter()
            .filter(|(_, child)| child.include_self && child.children.is_empty())
            .map(|(key, _)| key.as_str())
            .collect()
    }
}

#[doc = "Projects a JSON object to the requested dotted or bare field paths, preserving pagination metadata."]
pub(crate) fn project_json_fields(value: Value, fields: &[String]) -> Value {
    if fields.is_empty() {
        return value;
    }
    let Value::Object(mut map) = value else {
        return value;
    };
    let mut tree = FieldNode::default();
    for field in fields {
        tree.insert(field);
    }
    let bare_leaves = tree.leaf_keys();
    let mut out = Map::new();
    for meta in ["schema", "next", "next_command"] {
        if let Some(val) = map.remove(meta)
            && (meta == "schema"
                || meta == "next"
                || tree.children.contains_key(meta)
                || !val.is_null())
        {
            out.insert(meta.to_owned(), val);
        }
    }
    for (key, val) in map {
        if let Some(node) = tree.children.get(&key) {
            out.insert(key, project_value(val, node));
            continue;
        }
        if COLLECTION_KEYS.contains(&key.as_str())
            && !bare_leaves.is_empty()
            && let Value::Array(items) = val
        {
            let projected_items: Vec<Value> = items
                .into_iter()
                .map(|item| filter_object_keys(item, &bare_leaves))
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

fn project_value(value: Value, node: &FieldNode) -> Value {
    if node.include_self || node.children.is_empty() {
        return value;
    }
    match value {
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, val) in map {
                if let Some(child) = node.children.get(&key) {
                    out.insert(key, project_value(val, child));
                }
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| project_value(item, node))
                .collect(),
        ),
        other @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)) => other,
    }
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
