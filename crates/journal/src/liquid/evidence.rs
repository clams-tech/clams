#![doc = "Owned wallet identities, provider confirmations and exact acquired Liquid amounts."]

use super::{BlockHash, ConnectionId, DateTime, LiquidAssetId, Utc};

#[doc = "Ledger precision used to represent one native Liquid atom exactly."]
pub const LIQUID_ATOM_PRECISION: u8 = 3;
#[doc = "Maximum externally supplied allocation shares."]
pub const MAX_LIQUID_ALLOCATIONS: usize = 4096;

#[doc = r" Ownership established against the caller's complete connected-wallet scope."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiquidOwnership {
    #[doc = r" Positive ownership of this complete output value."]
    Owned(ConnectionId),
    #[doc = r" Positively outside every connected wallet, not merely absent from one."]
    External,
    #[doc = r" Ownership across the complete scope is unresolved."]
    Unknown,
}
#[doc = r" Provider confirmation coordinates for a Liquid transaction."]
#[doc = r""]
#[doc = r" This type performs no I/O and does not independently establish consensus,"]
#[doc = r" block membership, height, or time."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiquidConfirmation {
    pub(super) block_hash: BlockHash,
    pub(super) height: u32,
    pub(super) timestamp: DateTime<Utc>,
}
impl LiquidConfirmation {
    #[doc = r" Records the chosen provider's confirmation coordinates."]
    #[must_use]
    pub const fn new(block_hash: BlockHash, height: u32, timestamp: DateTime<Utc>) -> Self {
        Self {
            block_hash,
            height,
            timestamp,
        }
    }

    #[doc = r" Returns the asserted sidechain block hash."]
    #[must_use]
    pub const fn block_hash(self) -> BlockHash {
        self.block_hash
    }

    #[doc = r" Returns the asserted sidechain block height."]
    #[must_use]
    pub const fn height(self) -> u32 {
        self.height
    }

    #[doc = r" Returns the asserted sidechain block time."]
    #[must_use]
    pub const fn timestamp(self) -> DateTime<Utc> {
        self.timestamp
    }
}
#[doc = r" An exact native asset and amount acquired for an output."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputValue {
    pub(super) asset: LiquidAssetId,
    pub(super) atoms: u64,
}
impl OutputValue {
    #[doc = "An exact asset and atomic quantity acquired from the chosen wallet source."]
    #[must_use]
    pub const fn new(asset: LiquidAssetId, atoms: u64) -> Self {
        Self { asset, atoms }
    }
    #[doc = "Native asset identity."]
    #[must_use]
    pub const fn asset(self) -> LiquidAssetId {
        self.asset
    }
    #[doc = "Exact atomic quantity."]
    #[must_use]
    pub const fn atoms(self) -> u64 {
        self.atoms
    }
}
