#![doc = r" Open lots, custody balances and opening inventory."]

use crate::CustodyId;
use clams_ledger::Amount;

use super::{
    Acquisition, Basis, Disposal, EventKey, EvidenceRef, LotError, PoolScope, SelectionPolicy,
};

#[doc = r" An original acquisition and its positive unconsumed quantity."]
#[doc = r" Original quantities and cost are retained so cumulative rounding survives replay."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenLot {
    acquisition: Acquisition,
    remaining_quantity: Amount,
}

impl OpenLot {
    #[doc = r" Validates a positive remaining quantity no greater than the original."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`LotError::InvalidRemaining`] for zero, wrong precision or excess quantity."]
    pub fn try_new(acquisition: Acquisition, remaining_quantity: Amount) -> Result<Self, LotError> {
        if remaining_quantity.precision() != 3
            || remaining_quantity.value().is_zero()
            || remaining_quantity.value() > acquisition.quantity().value()
        {
            return Err(LotError::InvalidRemaining);
        }
        Ok(Self {
            acquisition,
            remaining_quantity,
        })
    }

    #[doc = r" Returns the original acquisition, including its original total basis."]
    #[must_use]
    pub const fn acquisition(&self) -> &Acquisition {
        &self.acquisition
    }

    #[doc = r" Returns the unconsumed quantity in satoshis at precision three."]
    #[must_use]
    pub const fn remaining_quantity(&self) -> Amount {
        self.remaining_quantity
    }

    #[doc = r" Returns original basis minus the floor allocation to all consumed quantity."]
    #[doc = r""]
    #[doc = r" This cumulative rule ensures disposal partitioning does not change the"]
    #[doc = r" allocation to the same cumulative quantity. Unknown basis retains its reference."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`LotError::Amount`] if exact quantity or basis arithmetic fails."]
    pub fn remaining_basis(&self) -> Result<Basis, LotError> {
        match self.acquisition.basis() {
            Basis::Known(original) => {
                let quantity = self.acquisition.quantity();
                let consumed = quantity.checked_sub(self.remaining_quantity)?;
                let (_, remaining) = original.split_proportional_floor(consumed, quantity)?;
                Ok(Basis::Known(remaining))
            }
            Basis::Unknown { reference } => Ok(Basis::Unknown {
                reference: reference.clone(),
            }),
        }
    }

    #[doc = r" Returns remaining dual-basis FMV loss floor minus the cumulative floor allocated to"]
    #[doc = r" already-consumed units, or `None` when the acquisition carries no loss-basis floor."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`LotError::Amount`] if exact quantity or basis arithmetic fails."]
    pub fn remaining_loss_basis(&self) -> Result<Option<Amount>, LotError> {
        let Some(original) = self.acquisition.loss_basis() else {
            return Ok(None);
        };
        let quantity = self.acquisition.quantity();
        let consumed = quantity.checked_sub(self.remaining_quantity)?;
        let (_, remaining) = original.split_proportional_floor(consumed, quantity)?;
        Ok(Some(remaining))
    }
}

#[doc = r" A custody position asserted by an opening inventory or reported by inventory."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustodyBalance {
    #[doc = r" The opaque custody identity; this does not prove beneficial ownership."]
    pub custody_id: CustodyId,
    #[doc = r" Positive satoshi quantity at precision three, validated on opening import."]
    pub quantity: Amount,
}

#[doc = r" Caller assertion of complete open lots, custody positions and pending transit"]
#[doc = r" through an inclusive key. Custody plus transit quantities must equal open lots."]
#[doc = r" This in-memory value neither authenticates history nor establishes global ID uniqueness."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpeningInventory {
    #[doc = r" Exact owner pool, Bitcoin unit and basis unit represented by this opening."]
    pub scope: PoolScope,
    #[doc = r" Economic selection policy under which the retained state was calculated."]
    pub policy: SelectionPolicy,
    #[doc = r" Evidence supporting the caller's completeness assertion."]
    pub reference: EvidenceRef,
    #[doc = r" Inclusive event cursor represented by this inventory."]
    pub through: EventKey,
    #[doc = r" Original acquisitions and their positive remaining quantities."]
    pub lots: Vec<OpenLot>,
    #[doc = r" Complete positive custody positions in the pool."]
    pub positions: Vec<CustodyBalance>,
    #[doc = r" Complete active principal custody between departure and arrival."]
    pub pending: Vec<super::PendingTransfer>,
}

#[doc = r" The explicit completeness assertion from which inventory calculation began."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InventoryOrigin {
    #[doc = r" Caller asserts there was no prior inventory."]
    Inception {
        #[doc = r" Evidence supporting inception."]
        reference: EvidenceRef,
    },
    #[doc = r" Caller supplies complete open inventory through a declared key."]
    Opening {
        #[doc = r" Evidence supporting opening inventory completeness."]
        reference: EvidenceRef,
        #[doc = r" Inclusive opening cursor."]
        through: EventKey,
    },
}

#[doc = r" Exact totals whose known basis is only a subtotal when unknown quantity is nonzero."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LotTotals {
    #[doc = r" Total bitcoin quantity in satoshis at precision three."]
    pub quantity: Amount,
    #[doc = r" Known basis subtotal at the pool's basis precision."]
    pub known_basis: Amount,
    #[doc = r" Bitcoin quantity whose cost is unknown, in satoshis at precision three."]
    pub unknown_basis_quantity: Amount,
}

impl std::fmt::Display for LotTotals {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "quantity {}, known basis {}, unknown-basis quantity {}",
            self.quantity, self.known_basis, self.unknown_basis_quantity
        )
    }
}

#[doc = r" Economic lot selection across the entire pool, not UTXO provenance or coin location."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LotSelection {
    #[doc = r" Original identity, causal and recognition times, evidence, custody and supplied basis."]
    pub acquisition: Acquisition,
    #[doc = r" Quantity consumed from this lot by the disposal."]
    pub quantity: Amount,
    #[doc = r" Cumulative allocated basis for this selection, or the retained unknown reference."]
    pub basis: Basis,
}

#[doc = r" Accepted disposal and its deterministic economic selections and disposal totals."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisposalOutcome {
    #[doc = r" Owner pool and declared units used for the calculation."]
    pub scope: PoolScope,
    #[doc = r" Accepted caller-supplied disposal."]
    pub disposal: Disposal,
    #[doc = r" FIFO selections retaining original acquisition evidence."]
    pub selections: Vec<LotSelection>,
    #[doc = r" Totals for the disposed selections, not the remaining inventory."]
    pub totals: LotTotals,
}
