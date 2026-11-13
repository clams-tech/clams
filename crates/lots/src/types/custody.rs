#![doc = r" Custody credits and spends."]

use super::{DisposalOutcome, EventKey, EvidenceRef, LotError, PoolId};
use crate::CustodyId;
use clams_ledger::Amount;

#[doc = r" Maximum aggregated destination positions in one custody spend."]
pub const MAX_CUSTODY_CREDITS: usize = 4096;

#[doc = r" One positive, aggregated owned output quantity, including source change."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustodyCredit {
    custody_id: CustodyId,
    quantity: Amount,
}
impl CustodyCredit {
    #[doc = r" Validates a positive quantity in millisatoshis."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects zero or incorrect precision."]
    pub fn try_new(custody_id: CustodyId, quantity: Amount) -> Result<Self, LotError> {
        super::events::validate_quantity(quantity)?;
        Ok(Self {
            custody_id,
            quantity,
        })
    }
    #[doc = r" Receiving custody."]
    #[must_use]
    pub const fn custody_id(&self) -> &CustodyId {
        &self.custody_id
    }
    #[doc = r" Aggregated owned output quantity."]
    #[must_use]
    pub const fn quantity(&self) -> Amount {
        self.quantity
    }
}

#[doc = r" Complete gross spend funded by one custody, with independently consumed fee."]
#[doc = r" Residual after credits and fee requires explicit transfer or payment semantics."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustodySpend {
    custody_id: CustodyId,
    gross_input: Amount,
    credits: Vec<CustodyCredit>,
    fee: Amount,
    residual: Amount,
}
impl CustodySpend {
    #[doc = r" Validates bounds and conservation before copying aggregated credits."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid amounts, duplicate destinations, excessive credits or"]
    #[doc = r" credits plus fee exceeding gross inputs."]
    pub fn try_new(
        custody_id: CustodyId,
        gross_input: Amount,
        credits: &[CustodyCredit],
        fee: Amount,
    ) -> Result<Self, LotError> {
        if credits.len() > MAX_CUSTODY_CREDITS {
            return Err(LotError::CustodyCreditLimit);
        }
        super::events::validate_quantity(gross_input)?;
        if fee.precision() != 3 {
            return Err(LotError::InvalidQuantity);
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut total = fee;
        for credit in credits {
            if !seen.insert(&credit.custody_id) {
                return Err(LotError::DuplicateCustody);
            }
            total = total.checked_add(credit.quantity)?;
        }
        if total.value() > gross_input.value() {
            return Err(LotError::CustodyQuantityMismatch);
        }
        let residual = gross_input.checked_sub(total)?;
        let mut credits = credits.to_vec();
        credits.sort_by(|left, right| left.custody_id.cmp(&right.custody_id));
        Ok(Self {
            custody_id,
            gross_input,
            credits,
            fee,
            residual,
        })
    }
    #[doc = r" Funding custody."]
    #[must_use]
    pub const fn custody_id(&self) -> &CustodyId {
        &self.custody_id
    }
    #[doc = r" Full input quantity, which must be available before any output credits."]
    #[must_use]
    pub const fn gross_input(&self) -> Amount {
        self.gross_input
    }
    #[doc = r" Aggregated positive owned outputs, including change."]
    #[must_use]
    pub fn credits(&self) -> &[CustodyCredit] {
        &self.credits
    }
    #[doc = r" Separately consumed fee, possibly zero."]
    #[must_use]
    pub const fn fee(&self) -> Amount {
        self.fee
    }
    #[doc = r" Principal requiring explicit transit or external payment semantics."]
    #[must_use]
    pub const fn residual(&self) -> Amount {
        self.residual
    }
}

#[doc = r" One fully owned custody event preserving principal and consuming only its fee."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustodyEvent {
    key: EventKey,
    pool: PoolId,
    evidence: EvidenceRef,
    spend: CustodySpend,
}
impl CustodyEvent {
    #[doc = r" Binds a conserved spend to exact caller-retained source evidence."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects residual principal without a typed transit destination."]
    pub fn try_new(
        key: EventKey,
        pool: PoolId,
        evidence: EvidenceRef,
        spend: CustodySpend,
    ) -> Result<Self, LotError> {
        if !spend.residual.value().is_zero() {
            return Err(LotError::CustodyQuantityMismatch);
        }
        Ok(Self {
            key,
            pool,
            evidence,
            spend,
        })
    }
    #[doc = r" Chronological event identity."]
    #[must_use]
    pub const fn key(&self) -> &EventKey {
        &self.key
    }
    #[doc = r" Explicit economic owner pool."]
    #[must_use]
    pub const fn pool(&self) -> &PoolId {
        &self.pool
    }
    #[doc = r" Exact source and policy binding."]
    #[must_use]
    pub const fn evidence(&self) -> &EvidenceRef {
        &self.evidence
    }
    #[doc = r" Full custody change."]
    #[must_use]
    pub const fn spend(&self) -> &CustodySpend {
        &self.spend
    }
}

#[doc = r" Applied custody event and separate FIFO fee basis outcome."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustodyOutcome {
    #[doc = r" Complete accepted event binding."]
    pub event: CustodyEvent,
    #[doc = r" Fee outflow sharing the event key, absent when fee is zero."]
    pub fee: Option<DisposalOutcome>,
}
