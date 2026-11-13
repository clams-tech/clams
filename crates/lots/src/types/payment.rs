#![doc = r" Payment events and allocations."]

use super::{
    CustodySpend, DisposalOutcome, EventKey, EvidenceRef, LotError, LotSelection, LotTotals, PoolId,
};
use clams_ledger::Amount;

#[doc = r" Explicit allocation of the combined FIFO outflow between principal and fee."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaymentAllocation {
    #[doc = r" Consume principal first, then fee, using original cumulative basis rounding."]
    PrincipalThenFee,
    #[doc = r" Split each selected lot between legs using cumulative quantity floors;"]
    #[doc = r" split its basis by actual allocated quantity, flooring principal basis."]
    Proportional,
}

impl PaymentAllocation {
    #[doc = r" Returns the stable lowercase name of the allocation."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PrincipalThenFee => "principal then fee",
            Self::Proportional => "proportional",
        }
    }
}

#[doc = r" External principal and fee bound to a complete one-custody gross custody spend."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentEvent {
    key: EventKey,
    pool: PoolId,
    evidence: EvidenceRef,
    spend: CustodySpend,
    allocation: PaymentAllocation,
}
impl PaymentEvent {
    #[doc = r" Binds positive external residual principal and explicit allocation policy."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects zero external principal."]
    pub fn try_new(
        key: EventKey,
        pool: PoolId,
        evidence: EvidenceRef,
        spend: CustodySpend,
        allocation: PaymentAllocation,
    ) -> Result<Self, LotError> {
        super::events::validate_quantity(spend.residual())?;
        Ok(Self {
            key,
            pool,
            evidence,
            spend,
            allocation,
        })
    }
    #[doc = r" Chronological event identity shared by both outcome legs."]
    #[must_use]
    pub const fn key(&self) -> &EventKey {
        &self.key
    }
    #[doc = r" Explicit economic owner pool."]
    #[must_use]
    pub const fn pool(&self) -> &PoolId {
        &self.pool
    }
    #[doc = r" Caller-retained source and policy evidence."]
    #[must_use]
    pub const fn evidence(&self) -> &EvidenceRef {
        &self.evidence
    }
    #[doc = r" Complete gross custody change."]
    #[must_use]
    pub const fn spend(&self) -> &CustodySpend {
        &self.spend
    }
    #[doc = r" Explicit split policy."]
    #[must_use]
    pub const fn allocation(&self) -> PaymentAllocation {
        self.allocation
    }
    #[doc = r" Aggregate external principal; output-level details remain caller-retained."]
    #[must_use]
    pub const fn principal(&self) -> Amount {
        self.spend.residual()
    }
}

#[doc = r" Separate economic principal and inventory fee outcomes; no proceeds are inferred."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentOutcome {
    #[doc = r" Complete accepted event and allocation policy."]
    pub event: PaymentEvent,
    #[doc = r" Aggregate external principal disposal."]
    pub principal: DisposalOutcome,
    #[doc = r" Fee inventory outflow, absent when zero."]
    pub fee: Option<DisposalOutcome>,
}

#[doc = r" Economic FIFO selections for one aggregate outflow, without invented custody attribution."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllocatedOutflow {
    #[doc = r" Original acquisition identities and separately allocated quantities and basis."]
    pub selections: Vec<LotSelection>,
    #[doc = r" Exact outflow quantity and known/unknown basis subtotals."]
    pub totals: LotTotals,
}
