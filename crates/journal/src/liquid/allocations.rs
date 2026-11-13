#![doc = "Liquid fee and burn share allocations among owners."]
use super::{
    AssetId, BTreeMap, BTreeSet, BlockHash, ConnectionId, EntrySide, JournalPlan, LineId,
    LiquidAssetBinding, LiquidAssetId, LiquidError, MAX_LIQUID_ALLOCATIONS,
};

#[doc = r" A proved share of a real fee output charged to one owned wallet."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiquidFeeShare {
    pub(super) fee_vout: u32,
    pub(super) wallet: ConnectionId,
    pub(super) atoms: u64,
}
impl LiquidFeeShare {
    #[doc = r" Creates a positive fee share."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Rejects a zero share."]
    pub const fn try_new(
        fee_vout: u32,
        wallet: ConnectionId,
        atoms: u64,
    ) -> Result<Self, LiquidError> {
        if atoms == 0 {
            return Err(LiquidError::Invalid("fee share must be positive"));
        }
        Ok(Self {
            fee_vout,
            wallet,
            atoms,
        })
    }
}
#[doc = r" A proved share of a real, provably unspendable output."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiquidBurnShare {
    pub(super) burn_vout: u32,
    pub(super) wallet: ConnectionId,
    pub(super) atoms: u64,
}
impl LiquidBurnShare {
    #[doc = r" Creates a positive burn share."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Rejects a zero share."]
    pub const fn try_new(
        burn_vout: u32,
        wallet: ConnectionId,
        atoms: u64,
    ) -> Result<Self, LiquidError> {
        if atoms == 0 {
            return Err(LiquidError::Invalid("burn share must be positive"));
        }
        Ok(Self {
            burn_vout,
            wallet,
            atoms,
        })
    }
}
#[doc = r" Explicit external principal attributed to one local wallet."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiquidCounterparty {
    pub(super) id: LineId,
    pub(super) wallet: ConnectionId,
    pub(super) asset: LiquidAssetId,
    pub(super) atoms: u64,
    pub(super) side: EntrySide,
}
impl LiquidCounterparty {
    #[doc = r" Creates a positive external-principal allocation."]
    #[doc = r""]
    #[doc = r" Debit records principal paid; credit records principal received."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Rejects a zero allocation."]
    pub fn try_new(
        id: LineId,
        wallet: ConnectionId,
        asset: LiquidAssetId,
        atoms: u64,
        side: EntrySide,
    ) -> Result<Self, LiquidError> {
        if atoms == 0 {
            return Err(LiquidError::Invalid(
                "counterparty allocation must be positive",
            ));
        }
        Ok(Self {
            id,
            wallet,
            asset,
            atoms,
            side,
        })
    }
}
#[doc = r" A directed share of value transferred between two owned Liquid wallets."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiquidTransferAllocation {
    pub(super) id: LineId,
    pub(super) from: ConnectionId,
    pub(super) to: ConnectionId,
    pub(super) asset: LiquidAssetId,
    pub(super) atoms: u64,
}
impl LiquidTransferAllocation {
    #[doc = r" Creates a positive directed internal-transfer allocation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Rejects zero value or a same-wallet edge."]
    pub fn try_new(
        id: LineId,
        from: ConnectionId,
        to: ConnectionId,
        asset: LiquidAssetId,
        atoms: u64,
    ) -> Result<Self, LiquidError> {
        if atoms == 0 {
            return Err(LiquidError::Invalid(
                "internal transfer allocation must be positive",
            ));
        }
        if from == to {
            return Err(LiquidError::Invalid(
                "internal transfer allocation must connect distinct wallets",
            ));
        }
        Ok(Self {
            id,
            from,
            to,
            asset,
            atoms,
        })
    }
}
#[doc = r" Caller-established economic allocation for a collaborative transaction."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiquidAllocation {
    pub(super) counterparties: Vec<LiquidCounterparty>,
    pub(super) transfers: Vec<LiquidTransferAllocation>,
    pub(super) fees: Vec<LiquidFeeShare>,
    pub(super) burns: Vec<LiquidBurnShare>,
}
impl LiquidAllocation {
    #[doc = r" Validates bounded, duplicate-free allocation identities."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Rejects empty, oversized, or duplicate allocation evidence."]
    pub fn try_new(
        mut counterparties: Vec<LiquidCounterparty>,
        mut transfers: Vec<LiquidTransferAllocation>,
        mut fees: Vec<LiquidFeeShare>,
        mut burns: Vec<LiquidBurnShare>,
    ) -> Result<Self, LiquidError> {
        if counterparties.is_empty() && transfers.is_empty() && fees.is_empty() && burns.is_empty()
        {
            return Err(LiquidError::Invalid("allocation must not be empty"));
        }
        if counterparties.len() > MAX_LIQUID_ALLOCATIONS
            || transfers.len() > MAX_LIQUID_ALLOCATIONS
            || fees.len() > MAX_LIQUID_ALLOCATIONS
            || burns.len() > MAX_LIQUID_ALLOCATIONS
        {
            return Err(LiquidError::Invalid("too many Liquid allocation items"));
        }
        let mut counterparty_ids = BTreeSet::new();
        if counterparties
            .iter()
            .any(|item| !counterparty_ids.insert(&item.id))
        {
            return Err(LiquidError::Invalid(
                "duplicate counterparty allocation identity",
            ));
        }
        let mut transfer_ids = BTreeSet::new();
        if transfers.iter().any(|item| !transfer_ids.insert(&item.id)) {
            return Err(LiquidError::Invalid(
                "duplicate internal transfer allocation identity",
            ));
        }
        let mut fee_ids = BTreeSet::new();
        if fees
            .iter()
            .any(|item| !fee_ids.insert((item.fee_vout, item.wallet)))
        {
            return Err(LiquidError::Invalid("duplicate local fee share"));
        }
        let mut burn_ids = BTreeSet::new();
        if burns
            .iter()
            .any(|item| !burn_ids.insert((item.burn_vout, item.wallet)))
        {
            return Err(LiquidError::Invalid("duplicate local burn share"));
        }
        counterparties.sort_by(|left, right| left.id.cmp(&right.id));
        transfers.sort_by(|left, right| left.id.cmp(&right.id));
        fees.sort_by_key(|item| (item.fee_vout, item.wallet));
        burns.sort_by_key(|item| (item.burn_vout, item.wallet));
        Ok(Self {
            counterparties,
            transfers,
            fees,
            burns,
        })
    }
}
#[doc = r" Why a Liquid transaction has not produced a journal."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiquidReviewReason {
    #[doc = r" Active-chain confirmation has not been established."]
    Unconfirmed,
    #[doc = r" Economically relevant ownership is unknown."]
    UnknownOwnership,
    #[doc = r" An owned, burned, or otherwise locally allocated quantity needs opening."]
    MissingOpening,
    #[doc = r" Joint transaction ownership requires explicit allocation."]
    AllocationRequired,
    #[doc = r" Allocation does not conserve each wallet and asset independently."]
    UnbalancedAllocation,
}
#[doc = r" A complete plan or explicit reason why it could not be produced."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiquidPlanOutcome {
    #[doc = r" Exact per-wallet, per-asset journal plan."]
    Planned(JournalPlan),
    #[doc = r" Caller-visible incomplete accounting."]
    NeedsReview(LiquidReviewReason),
    #[doc = r" No positive wallet value is present."]
    NoWalletValue,
}
pub(super) fn bindings_for(
    network: BlockHash,
    asset_bindings: &[LiquidAssetBinding],
) -> Result<BTreeMap<LiquidAssetId, AssetId>, LiquidError> {
    let mut bindings = BTreeMap::new();
    let mut ledger_ids = BTreeSet::new();
    for item in asset_bindings {
        if item.network != network {
            return Err(LiquidError::Invalid(
                "asset binding belongs to a different Liquid network",
            ));
        }
        if bindings
            .insert(item.liquid_asset, item.ledger_asset)
            .is_some()
            || !ledger_ids.insert(item.ledger_asset)
        {
            return Err(LiquidError::Invalid(
                "asset bindings must be one-to-one and unique",
            ));
        }
    }
    Ok(bindings)
}
pub(super) fn binding(
    asset: LiquidAssetId,
    bindings: &BTreeMap<LiquidAssetId, AssetId>,
) -> Result<AssetId, LiquidError> {
    bindings
        .get(&asset)
        .copied()
        .ok_or(LiquidError::MissingAsset(asset))
}
