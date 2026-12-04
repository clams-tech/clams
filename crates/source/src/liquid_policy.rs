#![doc = "Explicit Liquid asset mappings and cross-chain peg bindings."]

use serde::{Deserialize, Serialize};

#[doc = r" One network-scoped mapping from a native Liquid asset to a ledger asset."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiquidAccountingAssetBinding {
    #[doc = r" Canonical Liquid genesis hash."]
    pub network: String,
    #[doc = r" Canonical native Elements asset ID."]
    pub liquid_asset: String,
    #[doc = r" Canonical ledger asset ID."]
    pub ledger_asset: String,
}

#[doc = "One explicit correspondence between Liquid peg activity and a Bitcoin output."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiquidPegBinding {
    #[doc = "Canonical Liquid transaction id, on the network this connection's source reported."]
    pub liquid_txid: String,
    #[doc = "Peg-in input or peg-out output index within the Liquid transaction."]
    pub endpoint: LiquidPegEndpoint,
    #[doc = "Bitcoin network containing the bound output."]
    pub bitcoin_network: bitcoin::Network,
    #[doc = "Canonical Bitcoin txid:vout naming the funding or arrival output."]
    pub bitcoin_outpoint: String,
}

#[doc = "The exact side of a Liquid transaction that participates in a peg."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiquidPegEndpoint {
    #[doc = "Peg-in input index."]
    Input(u32),
    #[doc = "Peg-out output index."]
    Output(u32),
}

#[doc = "Optional native-to-ledger asset choices for a Liquid connection."]
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LiquidPolicy {
    #[doc = "Corresponding Bitcoin outputs for Liquid peg inputs and outputs."]
    #[serde(default)]
    pub pegs: Vec<LiquidPegBinding>,
    #[doc = "Explicit mappings; omitted assets use their registered native token reference."]
    #[serde(default)]
    pub asset_bindings: Vec<LiquidAccountingAssetBinding>,
}

#[cfg(feature = "liquid")]
impl LiquidPolicy {
    #[doc = "Whether a native peg endpoint in this transaction lacks an explicit Bitcoin binding."]
    #[must_use]
    pub fn unbound_peg(&self, txid: &str, transaction: &elements::Transaction) -> bool {
        let bound = |endpoint| {
            self.pegs
                .iter()
                .any(|binding| binding.liquid_txid == txid && binding.endpoint == endpoint)
        };
        transaction.input.iter().enumerate().any(|(index, input)| {
            input.is_pegin
                && !bound(LiquidPegEndpoint::Input(
                    u32::try_from(index).unwrap_or(u32::MAX),
                ))
        }) || transaction
            .output
            .iter()
            .enumerate()
            .any(|(index, output)| {
                output.pegout_data().is_some()
                    && !bound(LiquidPegEndpoint::Output(
                        u32::try_from(index).unwrap_or(u32::MAX),
                    ))
            })
    }
}

impl LiquidPolicy {
    #[doc = "Deserializes a persisted Liquid policy, ignoring unknown fields for forward compatibility."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a serde deserialization error when known fields have invalid shapes or types."]
    pub fn deserialize_persisted<'de, D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let mut value = serde_json::Value::deserialize(deserializer)?;
        prune_liquid_policy(&mut value);
        Self::deserialize(value).map_err(serde::de::Error::custom)
    }

    #[doc = "Deserializes an optional persisted Liquid policy, ignoring unknown fields for forward compatibility."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a serde deserialization error when known fields have invalid shapes or types."]
    pub fn deserialize_persisted_option<'de, D>(deserializer: D) -> Result<Option<Self>, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let Some(mut value) = Option::<serde_json::Value>::deserialize(deserializer)? else {
            return Ok(None);
        };
        prune_liquid_policy(&mut value);
        Self::deserialize(value)
            .map(Some)
            .map_err(serde::de::Error::custom)
    }

    #[doc = "Parses a persisted Liquid policy from JSON bytes, ignoring unknown fields."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns a JSON error when the bytes are malformed or known fields have invalid types."]
    pub fn from_persisted_json(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let mut value: serde_json::Value = serde_json::from_slice(bytes)?;
        prune_liquid_policy(&mut value);
        serde_json::from_value(value)
    }
}

fn prune_liquid_policy(value: &mut serde_json::Value) {
    let Some(root) = value.as_object_mut() else {
        return;
    };
    root.retain(|key, _| matches!(key.as_str(), "pegs" | "asset_bindings"));
    if let Some(pegs) = root
        .get_mut("pegs")
        .and_then(serde_json::Value::as_array_mut)
    {
        for peg in pegs {
            if let Some(map) = peg.as_object_mut() {
                map.retain(|key, _| {
                    matches!(
                        key.as_str(),
                        "liquid_txid" | "endpoint" | "bitcoin_network" | "bitcoin_outpoint"
                    )
                });
            }
        }
    }
    if let Some(bindings) = root
        .get_mut("asset_bindings")
        .and_then(serde_json::Value::as_array_mut)
    {
        for binding in bindings {
            if let Some(map) = binding.as_object_mut() {
                map.retain(|key, _| {
                    matches!(key.as_str(), "network" | "liquid_asset" | "ledger_asset")
                });
            }
        }
    }
}

