#![doc = "Per-attempt principal and fee amounts of a settled Lightning payment."]
use super::{LightningFactsError, checked_sum, validate_payment_amounts};

#[doc = r" A successful payment attempt whose source exposes amounts but no channel"]
#[doc = r" or HTLC lineage. The ID is unique only within its containing payment."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PaymentAttemptAmounts {
    attempt_id: u64,
    principal_msats: u64,
    fee_msats: u64,
}

impl PaymentAttemptAmounts {
    #[doc = r" Validates one source-local amount-only payment attempt."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`LightningFactsError`] when the principal or fee is outside"]
    #[doc = r" the supported monetary bounds, or when their sum overflows or exceeds"]
    #[doc = r" the supported monetary maximum."]
    pub fn try_new(
        attempt_id: u64,
        principal_msats: u64,
        fee_msats: u64,
    ) -> Result<Self, LightningFactsError> {
        validate_payment_amounts(principal_msats, fee_msats)?;
        Ok(Self {
            attempt_id,
            principal_msats,
            fee_msats,
        })
    }

    #[doc = r" Returns the source-local attempt identity."]
    #[must_use]
    pub const fn attempt_id(&self) -> u64 {
        self.attempt_id
    }

    #[doc = r" Returns the value delivered by this attempt."]
    #[must_use]
    pub const fn principal_msats(&self) -> u64 {
        self.principal_msats
    }

    #[doc = r" Returns the fee paid by this attempt."]
    #[must_use]
    pub const fn fee_msats(&self) -> u64 {
        self.fee_msats
    }
}

pub(super) fn totals(
    attempts: &[PaymentAttemptAmounts],
) -> Result<(u64, u64), LightningFactsError> {
    let principal = checked_sum(
        attempts.iter().map(PaymentAttemptAmounts::principal_msats),
        LightningFactsError::PaymentAttemptTotalOverflow,
    )?;
    let fee = checked_sum(
        attempts.iter().map(PaymentAttemptAmounts::fee_msats),
        LightningFactsError::PaymentAttemptTotalOverflow,
    )?;
    Ok((principal, fee))
}
