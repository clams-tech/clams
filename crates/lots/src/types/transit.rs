#![doc = r" Transfer endpoints and custody in transit."]

use crate::CustodyId;
use clams_ledger::Amount;

use super::{DisposalOutcome, EventKey, EvidenceRef, LotError, PoolId, TransferId};

#[doc = r" A preserved transfer endpoint and its separately consumed Bitcoin fee."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferEndpoint {
    key: EventKey,
    custody_id: CustodyId,
    fee: Amount,
    custody: Option<super::CustodySpend>,
}
impl TransferEndpoint {
    #[doc = r" Validates a fee in millisatoshis; zero denotes no Bitcoin fee."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects fee precision other than three."]
    pub fn try_new(key: EventKey, custody_id: CustodyId, fee: Amount) -> Result<Self, LotError> {
        if fee.precision() != 3 {
            return Err(LotError::InvalidQuantity);
        }
        Ok(Self {
            key,
            custody_id,
            fee,
            custody: None,
        })
    }
    #[doc = r" Constructs a departure endpoint carrying the complete gross custody spend."]
    #[must_use]
    pub fn custody(key: EventKey, spend: super::CustodySpend) -> Self {
        Self {
            key,
            custody_id: spend.custody_id().clone(),
            fee: spend.fee(),
            custody: Some(spend),
        }
    }
    #[doc = r" Complete departure spend, absent for ordinary managed endpoints."]
    #[must_use]
    pub const fn custody_spend(&self) -> Option<&super::CustodySpend> {
        self.custody.as_ref()
    }
    #[doc = r" Original endpoint chronological key."]
    #[must_use]
    pub const fn key(&self) -> &EventKey {
        &self.key
    }
    #[doc = r" Actual endpoint custody, never a synthetic transit custody."]
    #[must_use]
    pub const fn custody_id(&self) -> &CustodyId {
        &self.custody_id
    }
    #[doc = r" Bitcoin fee consumed separately from principal at this endpoint."]
    #[must_use]
    pub const fn fee(&self) -> Amount {
        self.fee
    }
}

#[doc = r" Complete bound plan for two endpoints of one same-owner transfer."]
#[doc = r""]
#[doc = r" Evidence must identify the full source revisions and caller policy. Arrival"]
#[doc = r" requires exact equality with the pending plan. Historical identity uniqueness"]
#[doc = r" and correction replay remain caller responsibilities."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferPlan {
    id: TransferId,
    pool: PoolId,
    evidence: EvidenceRef,
    departure: TransferEndpoint,
    arrival: TransferEndpoint,
    principal: Amount,
}
impl TransferPlan {
    #[doc = r" Validates positive principal, distinct positions and strictly ordered endpoints."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid quantities, matching positions, matching endpoint identities"]
    #[doc = r" or arrival keys preceding or equal to departure."]
    pub fn try_new(
        id: TransferId,
        pool: PoolId,
        evidence: EvidenceRef,
        departure: TransferEndpoint,
        arrival: TransferEndpoint,
        principal: Amount,
    ) -> Result<Self, LotError> {
        super::events::validate_quantity(principal)?;
        if departure.custody_id == arrival.custody_id {
            return Err(LotError::SameCustody);
        }
        if departure.key >= arrival.key || departure.key.id() == arrival.key.id() {
            return Err(LotError::InvalidTransferOrder);
        }
        principal.checked_add(departure.fee)?;
        if arrival.custody.is_some()
            || departure
                .custody
                .as_ref()
                .is_some_and(|spend| spend.residual() != principal)
        {
            return Err(LotError::CustodyQuantityMismatch);
        }
        Ok(Self {
            id,
            pool,
            evidence,
            departure,
            arrival,
            principal,
        })
    }
    #[doc = r" Stable identity independent of source revisions."]
    #[must_use]
    pub const fn id(&self) -> &TransferId {
        &self.id
    }
    #[doc = r" Caller-asserted owner pool."]
    #[must_use]
    pub const fn pool(&self) -> &PoolId {
        &self.pool
    }
    #[doc = r" Binding to caller-retained complete evidence and policy."]
    #[must_use]
    pub const fn evidence(&self) -> &EvidenceRef {
        &self.evidence
    }
    #[doc = r" Preserved departure endpoint."]
    #[must_use]
    pub const fn departure(&self) -> &TransferEndpoint {
        &self.departure
    }
    #[doc = r" Preserved arrival endpoint."]
    #[must_use]
    pub const fn arrival(&self) -> &TransferEndpoint {
        &self.arrival
    }
    #[doc = r" Principal held in transit between endpoints."]
    #[must_use]
    pub const fn principal(&self) -> Amount {
        self.principal
    }
}

#[doc = r" Active principal custody with the complete plan needed to validate arrival."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingTransfer {
    plan: TransferPlan,
}
impl PendingTransfer {
    #[doc = r" Asserts a pending plan for opening input; cursor and conservation are"]
    #[doc = r" validated by inventory restoration."]
    #[must_use]
    pub const fn new(plan: TransferPlan) -> Self {
        Self { plan }
    }
    #[doc = r" Returns the exact departure-bound plan."]
    #[must_use]
    pub const fn plan(&self) -> &TransferPlan {
        &self.plan
    }
}

#[doc = r" Which chronological endpoint was applied."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferPhase {
    #[doc = r" Principal leaves source custody position."]
    Departure,
    #[doc = r" Principal enters destination custody position."]
    Arrival,
}

#[doc = r" Accepted endpoint with separate historical fee basis allocation."]
#[doc = r" No fee fiat valuation or tax treatment is inferred."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferOutcome {
    #[doc = r" Complete accepted transfer binding."]
    pub plan: TransferPlan,
    #[doc = r" Applied endpoint."]
    pub endpoint: TransferPhase,
    #[doc = r" FIFO Bitcoin fee outflow, absent for a zero fee. Its disposal key is the"]
    #[doc = r" containing endpoint key; it is an outcome component, not another event."]
    pub fee: Option<DisposalOutcome>,
}
