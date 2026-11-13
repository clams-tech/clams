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
