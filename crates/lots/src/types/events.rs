#![doc = r" Position events: acquisitions and disposals."]

use super::{Basis, EventKey, EvidenceRef, LotError, PoolId};
use crate::CustodyId;
use clams_ledger::{Amount, DateTime, Utc};

pub(super) const fn validate_quantity(quantity: Amount) -> Result<(), LotError> {
    if quantity.precision() != 3 || quantity.value().is_zero() {
        return Err(LotError::InvalidQuantity);
    }
    Ok(())
}

#[doc = r" An explicit inventory event in one custody of an owner pool; `Detail` carries"]
#[doc = r" the data only one event kind has. Use [`Acquisition`] or [`Disposal`]."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PositionEvent<Detail> {
    key: EventKey,
    recognized_at: DateTime<Utc>,
    pool: PoolId,
    evidence: EvidenceRef,
    custody_id: CustodyId,
    quantity: Amount,
    detail: Detail,
}

#[doc = r" An explicit acquisition with its original total supplied cost."]
pub type Acquisition = PositionEvent<Basis>;

#[doc = r" An explicit economic disposal from one custody in an owner pool."]
pub type Disposal = PositionEvent<()>;

impl<Detail> PositionEvent<Detail> {
    fn validated(
        key: EventKey,
        pool: PoolId,
        evidence: EvidenceRef,
        custody_id: CustodyId,
        quantity: Amount,
        detail: Detail,
    ) -> Result<Self, LotError> {
        validate_quantity(quantity)?;
        let recognized_at = key.at();
        Ok(Self {
            key,
            recognized_at,
            pool,
            evidence,
            custody_id,
            quantity,
            detail,
        })
    }
    #[doc = r" Sets the economic recognition time independently of causal inventory order."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`LotError::InvalidRecognitionTime`] when economic recognition follows"]
    #[doc = r" the causal event key."]
    pub fn with_recognition_time(mut self, recognized_at: DateTime<Utc>) -> Result<Self, LotError> {
        if recognized_at > self.key.at() {
            return Err(LotError::InvalidRecognitionTime);
        }
        self.recognized_at = recognized_at;
        Ok(self)
    }
    #[doc = r" Stable identity and causal inventory order."]
    #[must_use]
    pub const fn key(&self) -> &EventKey {
        &self.key
    }
    #[doc = r" Economic recognition time used for reporting."]
    #[must_use]
    pub const fn recognized_at(&self) -> DateTime<Utc> {
        self.recognized_at
    }
    #[doc = r" Caller-asserted economic pool."]
    #[must_use]
    pub const fn pool(&self) -> &PoolId {
        &self.pool
    }
    #[doc = r" Caller-retained event evidence."]
    #[must_use]
    pub const fn evidence(&self) -> &EvidenceRef {
        &self.evidence
    }
    #[doc = r" Custody whose position the event increases or reduces."]
    #[must_use]
    pub const fn custody_id(&self) -> &CustodyId {
        &self.custody_id
    }
    #[doc = r" Quantity in satoshis at precision three."]
    #[must_use]
    pub const fn quantity(&self) -> Amount {
        self.quantity
    }
}

impl PositionEvent<Basis> {
    #[doc = r" Validates the explicit event input. Pool and event-order checks occur when applied."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`LotError::InvalidQuantity`] for zero or incorrect quantity precision."]
    pub fn try_new(
        key: EventKey,
        pool: PoolId,
        evidence: EvidenceRef,
        custody_id: CustodyId,
        quantity: Amount,
        basis: Basis,
    ) -> Result<Self, LotError> {
        Self::validated(key, pool, evidence, custody_id, quantity, basis)
    }
    #[doc = r" Original total basis, including caller-chosen costs only."]
    #[must_use]
    pub const fn basis(&self) -> &Basis {
        &self.detail
    }

    #[doc = r" The same acquisition restated as a part with its own quantity and basis."]
    pub(crate) fn with_quantity_and_basis(
        &self,
        quantity: Amount,
        basis: Basis,
    ) -> Result<Self, LotError> {
        validate_quantity(quantity)?;
        Ok(Self {
            quantity,
            detail: basis,
            ..self.clone()
        })
    }

    #[doc = r" The same acquisition under another identity at the same causal time."]
    pub(crate) fn with_id(&self, id: super::EventId) -> Self {
        Self {
            key: EventKey::new(self.key.at(), id),
            ..self.clone()
        }
    }
}

impl PositionEvent<()> {
    #[doc = r" Validates the explicit event input. Pool and event-order checks occur when applied."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`LotError::InvalidQuantity`] for zero or incorrect quantity precision."]
    pub fn try_new(
        key: EventKey,
        pool: PoolId,
        evidence: EvidenceRef,
        custody_id: CustodyId,
        quantity: Amount,
    ) -> Result<Self, LotError> {
        Self::validated(key, pool, evidence, custody_id, quantity, ())
    }
}

#[doc = r" An internal move of custody position preserving economic lots and basis."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustodyTransfer {
    key: EventKey,
    pool: PoolId,
    evidence: EvidenceRef,
    from: CustodyId,
    to: CustodyId,
    quantity: Amount,
}
impl CustodyTransfer {
    pub(crate) fn into_key(self) -> EventKey {
        self.key
    }

    #[doc = r" Validates the explicit event input. Pool and event-order checks occur when applied."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`LotError::InvalidQuantity`] for zero or incorrect quantity precision."]
    #[doc = r" Returns [`LotError::SameCustody`] when source and destination match."]
    pub fn try_new(
        key: EventKey,
        pool: PoolId,
        evidence: EvidenceRef,
        from: CustodyId,
        to: CustodyId,
        quantity: Amount,
    ) -> Result<Self, LotError> {
        validate_quantity(quantity)?;
        if from == to {
            return Err(LotError::SameCustody);
        }
        Ok(Self {
            key,
            pool,
            evidence,
            from,
            to,
            quantity,
        })
    }
    #[doc = r" Stable chronological identity."]
    #[must_use]
    pub const fn key(&self) -> &EventKey {
        &self.key
    }
    #[doc = r" Caller-asserted economic pool."]
    #[must_use]
    pub const fn pool(&self) -> &PoolId {
        &self.pool
    }
    #[doc = r" Caller-retained event evidence."]
    #[must_use]
    pub const fn evidence(&self) -> &EvidenceRef {
        &self.evidence
    }
    #[doc = r" Source custody."]
    #[must_use]
    pub const fn from(&self) -> &CustodyId {
        &self.from
    }
    #[doc = r" Destination custody."]
    #[must_use]
    pub const fn to(&self) -> &CustodyId {
        &self.to
    }
    #[doc = r" Quantity in satoshis at precision three."]
    #[must_use]
    pub const fn quantity(&self) -> Amount {
        self.quantity
    }
}
