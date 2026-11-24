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
    holding_period_start: Option<DateTime<Utc>>,
    loss_basis: Option<Amount>,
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
            holding_period_start: None,
            loss_basis: None,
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

    #[doc = r" Start of the lot's holding period: either an explicitly carried or tacked instant"]
    #[doc = r" (for carryover-basis gifts or wash sales) or [`Self::recognized_at`]."]
    #[must_use]
    pub const fn holding_period_start(&self) -> DateTime<Utc> {
        match self.holding_period_start {
            Some(at) => at,
            None => self.recognized_at,
        }
    }

    #[doc = r" Sets an earlier holding-period start instant without altering [`Self::recognized_at`]."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`LotError::InvalidRecognitionTime`] when `start` follows [`Self::recognized_at`]."]
    pub fn with_holding_period_start(mut self, start: DateTime<Utc>) -> Result<Self, LotError> {
        if start > self.recognized_at {
            return Err(LotError::InvalidRecognitionTime);
        }
        self.holding_period_start = Some(start);
        Ok(self)
    }

    #[doc = r" Optional FMV loss basis floor for dual-basis gifts (IRC s.1015), strictly below the"]
    #[doc = r" gain basis when present."]
    #[must_use]
    pub const fn loss_basis(&self) -> Option<Amount> {
        self.loss_basis
    }

    #[doc = r" Sets the optional dual-basis FMV floor used when a gifted lot is sold at a loss."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`LotError::InvalidBasis`] when the gain basis is unknown, precisions differ, or"]
    #[doc = r" `loss_basis` exceeds the known gain basis."]
    pub fn with_loss_basis(mut self, loss_basis: Amount) -> Result<Self, LotError> {
        let Basis::Known(gain_basis) = self.detail else {
            return Err(LotError::InvalidBasis);
        };
        if loss_basis.precision() != gain_basis.precision()
            || loss_basis.value() > gain_basis.value()
        {
            return Err(LotError::InvalidBasis);
        }
        self.loss_basis = Some(loss_basis);
        Ok(self)
    }

    #[doc = r" The same acquisition restated with an explicit quantity, basis and optional loss-basis floor."]
    pub(crate) fn with_quantity_basis_and_loss_basis(
        &self,
        quantity: Amount,
        basis: Basis,
        loss_basis: Option<Amount>,
    ) -> Result<Self, LotError> {
        validate_quantity(quantity)?;
        let loss_basis = match (loss_basis, &basis) {
            (Some(floor), Basis::Known(new_gain)) => Some(if floor.value() > new_gain.value() {
                *new_gain
            } else {
                floor
            }),
            _ => None,
        };
        Ok(Self {
            quantity,
            loss_basis,
            detail: basis,
            ..self.clone()
        })
    }

    #[doc = r" The same acquisition restated as a part with its own quantity and basis."]
    pub(crate) fn with_quantity_and_basis(
        &self,
        quantity: Amount,
        basis: Basis,
    ) -> Result<Self, LotError> {
        let loss_basis = match self.loss_basis {
            Some(floor) if quantity == self.quantity => Some(floor),
            Some(floor) if quantity.value() < self.quantity.value() => {
                Some(floor.split_proportional_floor(quantity, self.quantity)?.0)
            }
            _ => None,
        };
        self.with_quantity_basis_and_loss_basis(quantity, basis, loss_basis)
    }

    #[doc = r" The same acquisition under another identity at the same causal time."]
    pub(crate) fn with_id(&self, id: super::EventId) -> Self {
        Self {
            key: self.key.with_id(id),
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
