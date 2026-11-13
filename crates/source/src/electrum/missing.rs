#![doc = r" Recognizes an Electrum server's answer that a transaction does not exist."]
use super::rpc::parse_envelope;

const MISSING_TRANSACTION_MESSAGES: [&str; 3] = [
    "no such mempool or blockchain transaction",
    "missing transaction",
    "transaction not found",
];

#[doc = r" Whether one bounded `blockchain.transaction.get` reply is a JSON-RPC error"]
#[doc = r" saying the server has no such transaction."]
#[doc = r""]
#[doc = r" Electrum servers report this only as error text: `ElectrumX` and Fulcrum relay"]
#[doc = r" Bitcoin Core's `No such mempool or blockchain transaction`, and Esplora's"]
#[doc = r" electrs answers `missing transaction`. Any other error, or a result, is not a"]
#[doc = r" missing transaction."]
#[must_use]
pub fn reports_missing_transaction(bytes: &[u8], max_payload_bytes: usize) -> bool {
    let Ok(object) = parse_envelope(bytes, max_payload_bytes) else {
        return false;
    };
    let Some(message) = object
        .get("error")
        .and_then(|error| error.get("message").or(Some(error)))
        .and_then(serde_json::Value::as_str)
    else {
        return false;
    };
    let message = message.to_ascii_lowercase();
    MISSING_TRANSACTION_MESSAGES
        .iter()
        .any(|known| message.contains(known))
}
