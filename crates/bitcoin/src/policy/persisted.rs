#![doc = "Forward-compatible persisted deserialization for Bitcoin wallet policies."]

use super::BitcoinWalletPolicy;
use serde::Deserialize;
use serde_json::Value;

pub(super) fn deserialize_persisted<'de, D>(
    deserializer: D,
) -> Result<BitcoinWalletPolicy, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let mut value = Value::deserialize(deserializer)?;
    prune_wallet_policy(&mut value);
    BitcoinWalletPolicy::deserialize(value).map_err(serde::de::Error::custom)
}

pub(super) fn deserialize_persisted_option<'de, D>(
    deserializer: D,
) -> Result<Option<BitcoinWalletPolicy>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let Some(mut value) = Option::<Value>::deserialize(deserializer)? else {
        return Ok(None);
    };
    prune_wallet_policy(&mut value);
    BitcoinWalletPolicy::deserialize(value)
        .map(Some)
        .map_err(serde::de::Error::custom)
}

pub(super) fn from_persisted_json(bytes: &[u8]) -> Result<BitcoinWalletPolicy, serde_json::Error> {
    let mut value: Value = serde_json::from_slice(bytes)?;
    prune_wallet_policy(&mut value);
    serde_json::from_value(value)
}

fn retain_keys(value: &mut Value, allowed: &[&str]) {
    if let Some(map) = value.as_object_mut() {
        map.retain(|key, _| allowed.contains(&key.as_str()));
    }
}

fn for_each_array_item(parent: &mut Value, field: &str, mut apply: impl FnMut(&mut Value)) {
    if let Some(items) = parent
        .as_object_mut()
        .and_then(|map| map.get_mut(field))
        .and_then(Value::as_array_mut)
    {
        for item in items {
            apply(item);
        }
    }
}

fn field_mut<'a>(parent: &'a mut Value, field: &str) -> Option<&'a mut Value> {
    parent.as_object_mut().and_then(|map| map.get_mut(field))
}

fn prune_evidence(value: &mut Value) {
    retain_keys(value, &["source", "record"]);
}

fn prune_outpoint(value: &mut Value) {
    retain_keys(value, &["txid", "vout"]);
}

fn prune_payload(value: &mut Value) {
    retain_keys(value, &["bytes", "encoding", "length"]);
}

fn prune_active_spend(value: &mut Value) {
    retain_keys(
        value,
        &[
            "evidence",
            "payload",
            "txid",
            "block_hash",
            "height",
            "timestamp",
            "tip_hash",
            "tip_height",
            "chain_evidence",
        ],
    );
    if let Some(evidence) = field_mut(value, "evidence") {
        prune_evidence(evidence);
    }
    if let Some(payload) = field_mut(value, "payload") {
        prune_payload(payload);
    }
    if let Some(chain_evidence) = field_mut(value, "chain_evidence") {
        prune_evidence(chain_evidence);
    }
}

fn prune_wallet_policy(value: &mut Value) {
    retain_keys(
        value,
        &[
            "ownership",
            "purposes",
            "spend_sets",
            "channel_coverage_complete",
            "funding",
            "closing",
            "allocations",
        ],
    );
    for_each_array_item(value, "ownership", |item| {
        retain_keys(item, &["target", "owned"]);
        if let Some(outpoint) = field_mut(item, "target").and_then(|t| field_mut(t, "OutPoint")) {
            prune_outpoint(outpoint);
        }
    });
    for_each_array_item(value, "purposes", |item| {
        retain_keys(item, &["txid", "target", "purpose"]);
        if let Some(outpoint) = field_mut(item, "target").and_then(|t| field_mut(t, "Input")) {
            prune_outpoint(outpoint);
        }
    });
    for_each_array_item(value, "spend_sets", prune_spend_set);
    if let Some(funding) = field_mut(value, "funding") {
        prune_funding(funding);
    }
    if let Some(closing) = field_mut(value, "closing") {
        prune_closing(closing);
    }
    if let Some(allocations) = field_mut(value, "allocations").and_then(Value::as_object_mut) {
        for allocation in allocations.values_mut() {
            prune_allocation(allocation);
        }
    }
}

fn prune_spend_set(item: &mut Value) {
    retain_keys(item, &["outpoint", "complete", "candidates"]);
    if let Some(outpoint) = field_mut(item, "outpoint") {
        prune_outpoint(outpoint);
    }
    for_each_array_item(item, "candidates", |candidate| {
        retain_keys(candidate, &["txid", "evidence"]);
        if let Some(evidence) = field_mut(candidate, "evidence") {
            prune_evidence(evidence);
        }
    });
}

fn prune_allocation(value: &mut Value) {
    retain_keys(value, &["prevouts", "wallets", "internal", "outside"]);
    let share_keys = &["received_sats", "paid_sats", "fee_sats", "burn_sats"];
    if let Some(outside) = field_mut(value, "outside") {
        retain_keys(outside, share_keys);
    }
    if let Some(wallets) = field_mut(value, "wallets").and_then(Value::as_object_mut) {
        for share in wallets.values_mut() {
            retain_keys(share, share_keys);
        }
    }
    for_each_array_item(value, "internal", |transfer| {
        retain_keys(transfer, &["from", "to", "amount_sats"]);
    });
}

fn prune_party(party: &mut Value) {
    retain_keys(party, &["funding_key", "party", "evidence"]);
    if let Some(evidence) = field_mut(party, "evidence") {
        prune_evidence(evidence);
    }
    if let Some(scope) = field_mut(party, "party") {
        retain_keys(scope, &["kind", "value"]);
        if let Some(inner) = field_mut(scope, "value") {
            retain_keys(inner, &["lightning_wallet", "onchain_wallet"]);
        }
    }
}

fn prune_funding(value: &mut Value) {
    retain_keys(
        value,
        &[
            "evidence",
            "original",
            "txid",
            "observed_transaction",
            "protocol",
            "channels",
            "fees",
            "active_spend",
            "claims",
        ],
    );
    if let Some(evidence) = field_mut(value, "evidence") {
        prune_evidence(evidence);
    }
    if let Some(original) = field_mut(value, "original") {
        prune_payload(original);
    }
    if let Some(observed) = field_mut(value, "observed_transaction") {
        prune_evidence(observed);
    }
    if let Some(active) = field_mut(value, "active_spend") {
        prune_active_spend(active);
    }
    for_each_array_item(value, "protocol", prune_funding_protocol);
    for_each_array_item(value, "channels", prune_funding_channel);
    for_each_array_item(value, "fees", prune_funding_fee);
    for_each_array_item(value, "claims", |claim| {
        retain_keys(
            claim,
            &["input_index", "commitment_txid", "commitment_application"],
        );
        if let Some(evidence) = field_mut(claim, "commitment_application") {
            prune_evidence(evidence);
        }
    });
}

fn prune_funding_protocol(item: &mut Value) {
    retain_keys(item, &["evidence", "outpoint", "funding_keys", "terms"]);
    if let Some(evidence) = field_mut(item, "evidence") {
        prune_evidence(evidence);
    }
    if let Some(outpoint) = field_mut(item, "outpoint") {
        prune_outpoint(outpoint);
    }
    if let Some(terms) = field_mut(item, "terms") {
        retain_keys(terms, &["kind", "value"]);
        if let Some(inner) = field_mut(terms, "value") {
            retain_keys(inner, &["funder", "push_msat", "contributions"]);
            for_each_array_item(inner, "contributions", |contribution| {
                retain_keys(contribution, &["funding_key", "amount_sat"]);
            });
        }
    }
}

fn prune_funding_channel(item: &mut Value) {
    retain_keys(
        item,
        &["outpoint", "parties", "push_treatment", "policy_evidence"],
    );
    if let Some(outpoint) = field_mut(item, "outpoint") {
        prune_outpoint(outpoint);
    }
    for_each_array_item(item, "parties", prune_party);
    if let Some(push) = field_mut(item, "push_treatment") {
        retain_keys(push, &["kind", "value"]);
    }
    if let Some(evidence) = field_mut(item, "policy_evidence") {
        prune_evidence(evidence);
    }
}

fn prune_funding_fee(item: &mut Value) {
    retain_keys(item, &["source", "treatment", "amount_msats", "evidence"]);
    if let Some(source) = field_mut(item, "source") {
        retain_keys(source, &["kind", "value"]);
    }
    if let Some(treatment) = field_mut(item, "treatment") {
        retain_keys(treatment, &["kind", "value"]);
    }
    if let Some(evidence) = field_mut(item, "evidence") {
        prune_evidence(evidence);
    }
}

fn prune_closing(value: &mut Value) {
    retain_keys(value, &["application", "support"]);
    for_each_array_item(value, "support", |item| {
        retain_keys(item, &["evidence", "payload"]);
        if let Some(evidence) = field_mut(item, "evidence") {
            prune_evidence(evidence);
        }
        if let Some(payload) = field_mut(item, "payload") {
            prune_payload(payload);
        }
    });
    if let Some(app) = field_mut(value, "application") {
        prune_closing_application(app);
    }
}

fn prune_closing_application(app: &mut Value) {
    retain_keys(
        app,
        &[
            "active_spend",
            "evidence",
            "original",
            "txid",
            "observed_transaction",
            "funding_transaction",
            "protocol",
            "parties",
        ],
    );
    if let Some(active) = field_mut(app, "active_spend") {
        prune_active_spend(active);
    }
    if let Some(evidence) = field_mut(app, "evidence") {
        prune_evidence(evidence);
    }
    if let Some(original) = field_mut(app, "original") {
        prune_payload(original);
    }
    if let Some(observed) = field_mut(app, "observed_transaction") {
        prune_evidence(observed);
    }
    if let Some(funding) = field_mut(app, "funding_transaction") {
        prune_evidence(funding);
    }
    if let Some(protocol) = field_mut(app, "protocol") {
        prune_closing_protocol(protocol);
    }
    for_each_array_item(app, "parties", prune_party);
}

fn prune_closing_protocol(protocol: &mut Value) {
    retain_keys(
        protocol,
        &[
            "network",
            "funding_outpoint",
            "funding_keys",
            "final_balances_msat",
            "scripts",
            "fee_sat",
            "protocol",
            "shutdown_anysegwit",
            "settled",
            "evidence",
        ],
    );
    if let Some(outpoint) = field_mut(protocol, "funding_outpoint") {
        prune_outpoint(outpoint);
    }
    if let Some(terms) = field_mut(protocol, "protocol") {
        retain_keys(terms, &["kind", "value"]);
        if let Some(inner) = field_mut(terms, "value") {
            retain_keys(inner, &["funder", "dust_limits_sat", "closer"]);
        }
    }
    for_each_array_item(protocol, "evidence", prune_evidence);
}
