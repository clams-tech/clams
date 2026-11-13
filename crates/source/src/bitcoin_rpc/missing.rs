#![doc = r" Recognizes Bitcoin Core's answer that a transaction does not exist."]

const RPC_INVALID_ADDRESS_OR_KEY: i64 = -5;

#[doc = r" Whether one bounded `getrawtransaction` reply is Bitcoin Core's JSON-RPC error"]
#[doc = r" `-5` (`RPC_INVALID_ADDRESS_OR_KEY`), which it returns for `No such mempool or"]
#[doc = r" blockchain transaction`. Any other error, or a result, is not a missing"]
#[doc = r" transaction."]
#[must_use]
pub fn reports_missing_transaction(bytes: &[u8], max_payload_bytes: usize) -> bool {
    if bytes.len() > max_payload_bytes {
        return false;
    }
    let Ok(object) = crate::native_json::object(bytes) else {
        return false;
    };
    object
        .get("error")
        .and_then(|error| error.get("code"))
        .and_then(serde_json::Value::as_i64)
        == Some(RPC_INVALID_ADDRESS_OR_KEY)
}
