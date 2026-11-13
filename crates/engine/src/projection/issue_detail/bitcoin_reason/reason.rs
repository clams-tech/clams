#![doc = r" Readable form of the domain reason a Bitcoin outcome retains when it does not post."]
#![doc = r""]
#![doc = r" Each stage retains its reason through the domain type's serde form: a failure's"]
#![doc = r#" text, an externally tagged variant such as `{"Accounting":"Unconfirmed"}`, or"#]
#![doc = r" a list of `kind`-tagged routing reviews. Variant names become snake case codes,"]
#![doc = r" and variant fields become named facts."]

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Map, Value};

const MAX_VARIANT_NAME: usize = 128;

#[doc = r" A named reason code with its facts and, for a wrapping variant, the inner reason."]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ReasonCode {
    #[doc = r" Snake case reason code."]
    pub code: String,
    #[doc = r" Named facts, with nested fields joined by `.`."]
    pub facts: BTreeMap<String, String>,
    #[doc = r" Reason wrapped by this one, such as the accounting reason behind `accounting`."]
    pub detail: Option<Box<OutcomeReason>>,
}

#[doc = r" One reason an interpretation concluded without posting."]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum OutcomeReason {
    #[doc = r" A coded domain reason."]
    Code(ReasonCode),
    #[doc = r" Readable failure text."]
    Message {
        #[doc = r" Failure text."]
        message: String,
    },
    #[doc = r" Facts retained without a reason code."]
    Facts {
        #[doc = r" Named facts."]
        facts: BTreeMap<String, String>,
    },
}

pub(super) fn reasons(value: Value) -> Vec<OutcomeReason> {
    match value {
        Value::Array(items) => items.into_iter().map(reason).collect(),
        other @ (Value::Null
        | Value::Bool(_)
        | Value::Number(_)
        | Value::String(_)
        | Value::Object(_)) => vec![reason(other)],
    }
}

fn reason(value: Value) -> OutcomeReason {
    match value {
        Value::String(text) => match variant_code(&text) {
            Some(code) => OutcomeReason::Code(bare(code)),
            None => OutcomeReason::Message { message: text },
        },
        Value::Object(fields) => object_reason(fields),
        other @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_)) => {
            OutcomeReason::Message {
                message: fact_text(other),
            }
        }
    }
}

fn bare(code: String) -> ReasonCode {
    ReasonCode {
        code,
        facts: BTreeMap::new(),
        detail: None,
    }
}

fn object_reason(mut fields: Map<String, Value>) -> OutcomeReason {
    if let Some(code) = single_variant(&fields) {
        let payload = fields.into_values().next().unwrap_or(Value::Null);
        return OutcomeReason::Code(tagged(code, payload));
    }
    if let Some(Value::String(kind)) = fields.get("kind") {
        let code = kind.clone();
        fields.remove("kind");
        return OutcomeReason::Code(ReasonCode {
            code,
            facts: facts(fields),
            detail: None,
        });
    }
    OutcomeReason::Facts {
        facts: facts(fields),
    }
}

fn tagged(code: String, payload: Value) -> ReasonCode {
    match payload {
        Value::Object(fields) if single_variant(&fields).is_none() => ReasonCode {
            code,
            facts: facts(fields),
            detail: None,
        },
        Value::Object(_) | Value::String(_) => ReasonCode {
            code,
            facts: BTreeMap::new(),
            detail: Some(Box::new(reason(payload))),
        },
        Value::Null => bare(code),
        other @ (Value::Bool(_) | Value::Number(_) | Value::Array(_)) => ReasonCode {
            code,
            facts: BTreeMap::from([("value".to_owned(), fact_text(other))]),
            detail: None,
        },
    }
}

fn single_variant(fields: &Map<String, Value>) -> Option<String> {
    let mut keys = fields.keys();
    match (keys.next(), keys.next()) {
        (Some(key), None) => variant_code(key),
        _ => None,
    }
}

fn facts(fields: Map<String, Value>) -> BTreeMap<String, String> {
    let mut named = BTreeMap::new();
    for (name, value) in fields {
        add_fact(&mut named, field_name(&name), value);
    }
    named
}

fn add_fact(named: &mut BTreeMap<String, String>, name: String, value: Value) {
    match value {
        Value::Object(fields) => {
            for (child, value) in fields {
                add_fact(named, format!("{name}.{}", field_name(&child)), value);
            }
        }
        other @ (Value::Null
        | Value::Bool(_)
        | Value::Number(_)
        | Value::String(_)
        | Value::Array(_)) => {
            named.insert(name, fact_text(other));
        }
    }
}

fn fact_text(value: Value) -> String {
    match value {
        Value::Null => "none".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => variant_code(&text).unwrap_or(text),
        Value::Array(items) if items.is_empty() => "none".to_owned(),
        Value::Array(items) => items
            .into_iter()
            .map(fact_text)
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(fields) => facts(fields)
            .into_iter()
            .map(|(name, text)| format!("{name}: {text}"))
            .collect::<Vec<_>>()
            .join("; "),
    }
}

fn field_name(name: &str) -> String {
    variant_code(name).unwrap_or_else(|| name.to_owned())
}

fn variant_code(text: &str) -> Option<String> {
    let mut chars = text.chars();
    let named = text.len() <= MAX_VARIANT_NAME
        && chars.next().is_some_and(|first| first.is_ascii_uppercase())
        && chars.all(|next| next.is_ascii_alphanumeric());
    named.then(|| snake_case(text))
}

fn snake_case(name: &str) -> String {
    let mut snake = String::with_capacity(name.len().saturating_mul(2));
    for (index, letter) in name.char_indices() {
        if letter.is_ascii_uppercase() && index > 0 {
            snake.push('_');
        }
        snake.push(letter.to_ascii_lowercase());
    }
    snake
}
