#![doc = "Native asset bindings and exact Liquid accounting errors."]

use super::{AssetId, BlockHash, LiquidAssetId, MovementError};
use thiserror::Error;

#[doc = r" A network-scoped mapping from an Elements asset ID to a ledger asset ID."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiquidAssetBinding {
    pub(super) network: BlockHash,
    pub(super) liquid_asset: LiquidAssetId,
    pub(super) ledger_asset: AssetId,
}
impl LiquidAssetBinding {
    #[doc = r" Creates a binding for one exact Liquid genesis hash."]
    #[must_use]
    pub const fn new(
        network: BlockHash,
        liquid_asset: LiquidAssetId,
        ledger_asset: AssetId,
    ) -> Self {
        Self {
            network,
            liquid_asset,
            ledger_asset,
        }
    }

    #[doc = r" Returns the sidechain genesis hash that scopes this asset identity."]
    #[must_use]
    pub const fn network(self) -> BlockHash {
        self.network
    }

    #[doc = r" Returns the Elements asset ID."]
    #[must_use]
    pub const fn liquid_asset(self) -> LiquidAssetId {
        self.liquid_asset
    }

    #[doc = r" Returns the ledger asset ID."]
    #[must_use]
    pub const fn ledger_asset(self) -> AssetId {
        self.ledger_asset
    }
}
#[doc = r" Invalid or incomplete Liquid accounting facts."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum LiquidError {
    #[doc = r" Structural or monetary facts conflict with the transaction."]
    #[error("invalid Liquid accounting facts: {0}")]
    Invalid(&'static str),
    #[doc = r" No ledger asset binding was supplied for an acquired Elements asset."]
    #[error("missing ledger asset binding for {0}")]
    MissingAsset(LiquidAssetId),
    #[doc = r" Blinded external outputs have no positive value left after known amounts."]
    #[error(
        "Liquid transaction {txid} does not conserve value: its owned inputs do not exceed its known outputs and fee, yet it has blinded external outputs; the acquired amounts are incomplete or inconsistent; inspect the connection history"
    )]
    Unconserved {
        #[doc = r" Offending transaction."]
        txid: elements::Txid,
    },
    #[doc = r" Exact arithmetic or a derived identifier failed."]
    #[error(transparent)]
    Movement(#[from] MovementError),
    #[doc = r" A transaction index or count did not fit its addressing type."]
    #[error(transparent)]
    Index(#[from] crate::IndexConversionError),
}
