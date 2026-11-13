#![doc = "Electrum JSON-RPC method and key shapes."]
use super::{decode::DecodeError, request::Request};
use crate::Cause;
use serde_json::error::Category;
use serde_json::{Map, Value, json};

pub(crate) const RPC_ID: u64 = 1;

#[derive(Clone, Copy)]
pub(crate) enum Method {
    HeadersSubscribe,
    BlockHeader,
    ScriptHistory,
    ScriptSubscribe,
    Transaction,
}

pub(crate) enum KeyParts {
    None,
    Height(u32),
    Identifier(String),
    Transaction(String),
}

impl Method {
    pub(crate) const fn for_request(request: &Request) -> Self {
        match request {
            Request::HeadersSubscribe => Self::HeadersSubscribe,
            Request::BlockHeader { .. } => Self::BlockHeader,
            Request::ScriptHistory { .. } => Self::ScriptHistory,
            Request::ScriptSubscribe { .. } => Self::ScriptSubscribe,
            Request::Transaction { .. } => Self::Transaction,
        }
    }

    #[cfg(feature = "liquid")]
    pub(crate) const fn for_liquid_request(request: &crate::liquid_electrum::Request) -> Self {
        use crate::liquid_electrum::Request as LiquidRequest;

        match request {
            LiquidRequest::HeadersSubscribe => Self::HeadersSubscribe,
            LiquidRequest::BlockHeader { .. } => Self::BlockHeader,
            LiquidRequest::ScriptHistory { .. } => Self::ScriptHistory,
            LiquidRequest::Transaction { .. } => Self::Transaction,
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::HeadersSubscribe => "blockchain.headers.subscribe",
            Self::BlockHeader => "blockchain.block.header",
            Self::ScriptHistory => "blockchain.scripthash.get_history",
            Self::ScriptSubscribe => "blockchain.scripthash.subscribe",
            Self::Transaction => "blockchain.transaction.get",
        }
    }

    #[cfg(feature = "liquid")]
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        [
            Self::HeadersSubscribe,
            Self::BlockHeader,
            Self::ScriptHistory,
            Self::ScriptSubscribe,
            Self::Transaction,
        ]
        .into_iter()
        .find(|method| method.as_str() == name)
    }

    #[cfg(feature = "liquid")]
    pub(crate) const fn is_subscription(self) -> bool {
        matches!(self, Self::HeadersSubscribe | Self::ScriptSubscribe)
    }
}

pub(crate) fn rpc_line(method: Method, params: Value, id: u64) -> String {
    let mut payload = Map::new();
    payload.insert("id".to_owned(), Value::from(id));
    payload.insert(
        "method".to_owned(),
        Value::String(method.as_str().to_owned()),
    );
    payload.insert("params".to_owned(), params);
    let payload = Value::Object(payload);
    format!("{payload}\n")
}

pub(crate) fn params(parts: KeyParts) -> Value {
    match parts {
        KeyParts::None => json!([]),
        KeyParts::Height(height) => json!([height]),
        KeyParts::Identifier(identifier) => json!([identifier]),
        KeyParts::Transaction(txid) => json!([txid, false]),
    }
}

pub(crate) fn work_key(method: Method, parts: KeyParts) -> String {
    match parts {
        KeyParts::None => method.as_str().to_owned(),
        KeyParts::Height(height) => format!("{}:{height}", method.as_str()),
        KeyParts::Identifier(identifier) | KeyParts::Transaction(identifier) => {
            format!("{}:{identifier}", method.as_str())
        }
    }
}

#[doc = r" Parse one bounded strict Source JSON-RPC envelope before its result is consumed."]
pub(crate) fn parse_response(
    bytes: &[u8],
    max_payload_bytes: usize,
) -> Result<Map<String, Value>, DecodeError> {
    let object = parse_envelope(bytes, max_payload_bytes)?;
    if object.get("error").is_some_and(|error| !error.is_null()) {
        return Err(DecodeError::InvalidField(Cause::Rejected));
    }
    Ok(object)
}

#[doc = r" Parse one bounded strict Source JSON-RPC object without interpreting its fields."]
pub(crate) fn parse_envelope(
    bytes: &[u8],
    max_payload_bytes: usize,
) -> Result<Map<String, Value>, DecodeError> {
    if bytes.len() > max_payload_bytes {
        return Err(DecodeError::PayloadTooLarge);
    }
    crate::native_json::object(bytes).map_err(DecodeError::InvalidJson)
}

#[doc = r" Remove and return the already-parsed response result without cloning it."]
pub(crate) fn take_result(mut object: Map<String, Value>) -> Result<Value, DecodeError> {
    object
        .remove("result")
        .ok_or(DecodeError::InvalidJson(Cause::Rejected))
}

#[doc = r" Return the unsigned JSON-RPC response id from one bounded JSON value."]
#[doc = r""]
#[doc = r" This preserves the adapter's permissive `serde_json::Value` parsing; it does"]
#[doc = r" not validate the envelope or correlate the id with a request."]
#[must_use]
pub fn response_id(bytes: &[u8], max_payload_bytes: usize) -> Option<u64> {
    parse_bounded_value(bytes, max_payload_bytes).and_then(|value| numeric_id(&value))
}

#[doc = r" Report whether one bounded JSON value has no id or a null id."]
#[doc = r""]
#[doc = r" Invalid or oversized JSON is not a notification. A present non-null id is"]
#[doc = r" not a notification even when it is not numeric."]
#[must_use]
pub fn is_notification(bytes: &[u8], max_payload_bytes: usize) -> bool {
    parse_bounded_value(bytes, max_payload_bytes)
        .is_some_and(|value| matches!(id_field(&value), None | Some(Value::Null)))
}

#[doc = r" Parses one bounded frame; every oversized or malformed frame has no inspectable id."]
fn parse_bounded_value(bytes: &[u8], max_payload_bytes: usize) -> Option<Value> {
    if bytes.len() > max_payload_bytes {
        return None;
    }
    match serde_json::from_slice(bytes) {
        Ok(value) => Some(value),
        Err(error) => match error.classify() {
            Category::Io | Category::Syntax | Category::Data | Category::Eof => None,
        },
    }
}

fn numeric_id(value: &Value) -> Option<u64> {
    id_field(value)?.as_u64()
}

fn id_field(value: &Value) -> Option<&Value> {
    value.get("id")
}
