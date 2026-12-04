#![doc = "NWC incoming receipt treatment."]

use serde::{Deserialize, Serialize};

#[doc = "Explicit treatment of the NWC `fees_paid` routing-fee field."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RoutingFeeTreatment {
    #[doc = "The reported routing fee is not a debit from the recipient receipt."]
    NotRecipientDebit,
}

#[doc = "One exact authority for an incoming NWC receipt, keyed by the wallet service's transaction id."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NwcReceiptPolicyEntry {
    #[doc = "The wallet service's transaction id."]
    pub transaction_id: String,
    #[doc = "Amount the payer sent, in millisatoshis."]
    pub gross_msat: u64,
    #[doc = "Amount credited to the wallet, in millisatoshis."]
    pub net_msat: u64,
    #[doc = "Liquidity fee the recipient's service kept, in millisatoshis."]
    pub recipient_liquidity_fee_msat: u64,
    #[doc = "Independent reference for the amounts."]
    pub evidence: String,
    #[doc = "How the reported routing fee is treated."]
    pub routing_fee_treatment: RoutingFeeTreatment,
}

impl NwcReceiptPolicyEntry {
    #[doc = "Deserializes a persisted NWC receipt policy entry, ignoring unknown fields for forward compatibility."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a serde deserialization error when required fields are missing or have invalid types."]
    pub fn deserialize_persisted<'de, D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let mut value = serde_json::Value::deserialize(deserializer)?;
        prune_entry(&mut value);
        Self::deserialize(value).map_err(serde::de::Error::custom)
    }

    #[doc = "Deserializes persisted NWC receipt policy entries, ignoring unknown fields for forward compatibility."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a serde deserialization error when an element is missing required fields or has invalid types."]
    pub fn deserialize_persisted_vec<'de, D>(deserializer: D) -> Result<Vec<Self>, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let values = Vec::<serde_json::Value>::deserialize(deserializer)?;
        values
            .into_iter()
            .map(|mut value| {
                prune_entry(&mut value);
                Self::deserialize(value).map_err(serde::de::Error::custom)
            })
            .collect()
    }

    #[doc = "Parses one persisted NWC receipt policy entry from JSON bytes, ignoring unknown fields."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a JSON error when the bytes are malformed or required fields are missing or invalid."]
    pub fn from_persisted_json(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let mut value: serde_json::Value = serde_json::from_slice(bytes)?;
        prune_entry(&mut value);
        serde_json::from_value(value)
    }
}

fn prune_entry(value: &mut serde_json::Value) {
    if let Some(map) = value.as_object_mut() {
        map.retain(|key, _| {
            matches!(
                key.as_str(),
                "transaction_id"
                    | "gross_msat"
                    | "net_msat"
                    | "recipient_liquidity_fee_msat"
                    | "evidence"
                    | "routing_fee_treatment"
            )
        });
    }
}

