#![doc = "Owns credential-free example settings for each configurable connection kind."]

use serde_json::{Value, json};

pub(super) fn core_ln() -> Value {
    json!({
        "sync_profile": "settlement_history",
        "transport": "rest",
        "endpoint": "https://cln.example:3010",
        "node_id": "<node-public-key>",
        "network": "bitcoin"
    })
}

pub(super) fn lnd() -> Value {
    json!({
        "profile": {"kind": "settlement_history"},
        "transport": "grpc",
        "endpoint": "https://lnd.example:10009",
        "node_id": "<node-public-key>",
        "network": "bitcoin"
    })
}

pub(super) fn phoenixd() -> Value {
    json!({
        "endpoint": "https://phoenixd.example:9740",
        "node_id": "<node-public-key>",
        "network": "bitcoin",
        "history_from_millis": 0
    })
}

pub(super) fn address() -> Value {
    json!({
        "network": "bitcoin",
        "addresses": ["<bitcoin-address>"],
        "source_id": "<onchain-source-uuid>"
    })
}

pub(super) fn xpub() -> Value {
    wallet(&json!({
        "xpub": "<public-extended-key>",
        "origin": null,
        "suffix": "m/0",
        "script_type": "wpkh",
        "wildcard": "unhardened",
        "target": {"start": 0, "end": 100, "policy": "finite"}
    }))
}

pub(super) fn descriptor() -> Value {
    wallet(&json!({
        "descriptor": "<ranged-public-bitcoin-descriptor>",
        "target": {"start": 0, "end": 100, "policy": "finite"}
    }))
}

fn wallet(definition: &Value) -> Value {
    json!({
        "network": "bitcoin",
        "definitions": [definition],
        "provider": {"source_id": "<onchain-source-uuid>"}
    })
}

pub(super) fn liquid_descriptor() -> Value {
    json!({
        "members": [{
            "descriptor": "<watch-only-ct(slip77(...),elwpkh(...))-descriptor-with-checksum>",
            "start": 0,
            "end_exclusive": 100
        }],
        "source_id": "<liquid-onchain-source-uuid>"
    })
}
