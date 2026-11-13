#![doc = r" Selection policies, basis and pool scope."]

use super::{EvidenceRef, LotError, PoolId};
use clams_ledger::{Amount, AssetId};

#[doc = r" Explicit economic selection policy, independent of coin location."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionPolicy {
    #[doc = r" Consume the earliest acquisition key first throughout the owner pool."]
    Fifo,
    #[doc = r" Consume the latest acquisition key first throughout the owner pool."]
    Lifo,
    #[doc = r" Consume the highest original unit cost first; ties go to the earlier key and"]
    #[doc = r" lots with unknown basis follow every known-basis lot in key order."]
    Hifo,
    #[doc = r" Consume the lowest original unit cost first; ties go to the earlier key and"]
    #[doc = r" lots with unknown basis follow every known-basis lot in key order."]
    Lofo,
    #[doc = r" Consume every open lot of the owner pool pro rata to its remaining quantity,"]
    #[doc = r" which disposes of the pool's average cost."]
    AverageCost,
}

impl SelectionPolicy {
    #[doc = r" Returns the stable lowercase name used in policy documents and reports."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fifo => "fifo",
            Self::Lifo => "lifo",
            Self::Hifo => "hifo",
            Self::Lofo => "lofo",
            Self::AverageCost => "average_cost",
        }
    }
}

impl std::str::FromStr for SelectionPolicy {
    type Err = LotError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        [
            Self::Fifo,
            Self::Lifo,
            Self::Hifo,
            Self::Lofo,
            Self::AverageCost,
        ]
        .into_iter()
        .find(|policy| policy.as_str() == value)
        .ok_or(LotError::InvalidSelectionPolicy)
    }
}

#[doc = r" Supplied total acquisition cost; absence is never treated as zero."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Basis {
    #[doc = r" Caller-chosen costs, expressed in the pool's basis asset and precision."]
    Known(Amount),
    #[doc = r" Cost is unavailable; evidence explaining the gap is retained."]
    Unknown {
        #[doc = r" Caller-retained provenance for the missing cost."]
        reference: EvidenceRef,
    },
}

#[doc = r" One caller-asserted economic owner, BTC unit and separate basis unit."]
#[doc = r" Custody control does not establish beneficial ownership or pool membership."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolScope {
    id: PoolId,
    bitcoin_asset: AssetId,
    basis_asset: AssetId,
    basis_zero: Amount,
}
impl PoolScope {
    #[doc = r" Declares asset identities and the precision used for every known basis."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`LotError::InvalidScope`] for equal assets or unsupported precision."]
    pub fn try_new(
        id: PoolId,
        bitcoin_asset: AssetId,
        basis_asset: AssetId,
        basis_precision: u8,
    ) -> Result<Self, LotError> {
        if bitcoin_asset == basis_asset {
            return Err(LotError::InvalidScope);
        }
        let basis_zero = Amount::zero(basis_precision).or(Err(LotError::InvalidScope))?;
        Ok(Self {
            id,
            bitcoin_asset,
            basis_asset,
            basis_zero,
        })
    }
    #[doc = r" Returns the economic owner pool identity."]
    #[must_use]
    pub const fn id(&self) -> &PoolId {
        &self.id
    }
    #[doc = r" Returns the asset identity for BTC quantities measured in satoshis."]
    #[must_use]
    pub const fn bitcoin_asset(&self) -> AssetId {
        self.bitcoin_asset
    }
    #[doc = r" Returns the asset identity for supplied cost basis."]
    #[must_use]
    pub const fn basis_asset(&self) -> AssetId {
        self.basis_asset
    }
    #[doc = r" Returns the fixed precision of known basis amounts."]
    #[must_use]
    pub const fn basis_precision(&self) -> u8 {
        self.basis_zero.precision()
    }

    pub(crate) const fn zero_basis(&self) -> Amount {
        self.basis_zero
    }
}

#[doc = r" Positive caller bounds for retained state and one disposal's selections."]
#[doc = r" Limits do not eagerly allocate capacity."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InventoryLimits {
    open_lots: usize,
    positions: usize,
    selections: usize,
    pending_transfers: usize,
}
impl InventoryLimits {
    #[doc = r" Constructs explicit positive inventory limits."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`LotError::InvalidLimits`] if any bound is zero."]
    pub const fn try_new(
        max_open_lots: usize,
        max_custody_positions: usize,
        max_selections: usize,
        max_pending_transfers: usize,
    ) -> Result<Self, LotError> {
        if max_open_lots == 0
            || max_custody_positions == 0
            || max_selections == 0
            || max_pending_transfers == 0
        {
            return Err(LotError::InvalidLimits);
        }
        Ok(Self {
            open_lots: max_open_lots,
            positions: max_custody_positions,
            selections: max_selections,
            pending_transfers: max_pending_transfers,
        })
    }
    #[doc = r" Returns the maximum number of active transfers in transit."]
    #[must_use]
    pub const fn max_pending_transfers(&self) -> usize {
        self.pending_transfers
    }
    #[doc = r" Returns the maximum number of open acquisition lots."]
    #[must_use]
    pub const fn max_open_lots(&self) -> usize {
        self.open_lots
    }
    #[doc = r" Returns the maximum number of positive custody positions."]
    #[must_use]
    pub const fn max_custody_positions(&self) -> usize {
        self.positions
    }
    #[doc = r" Returns the maximum number of lot selections in one disposal."]
    #[must_use]
    pub const fn max_selections(&self) -> usize {
        self.selections
    }
}
