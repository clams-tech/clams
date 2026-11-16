#![doc = "Per-attempt principal and fee amounts of a settled Lightning payment."]
use super::{LightningFactsError, checked_sum, validate_payment_amounts};

#[doc = r" A successful payment attempt with its amounts and, when the node reports it, the funding"]
#[doc = r" outpoint of its first-hop channel. The ID is unique only within its containing payment."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PaymentAttemptAmounts {
    attempt_id: u64,
    principal_msats: u64,
    fee_msats: u64,
    first_hop_channel: Option<super::ChannelId>,
    pub(super) first_hop: Option<bitcoin::OutPoint>,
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
            first_hop_channel: None,
            first_hop: None,
        })
    }

    #[doc = r" The same attempt leaving through the channel the node names `channel`."]
    #[must_use]
    pub fn with_first_hop_channel(mut self, channel: super::ChannelId) -> Self {
        self.first_hop_channel = Some(channel);
        self
    }

    pub(crate) const fn with_first_hop(mut self, first_hop: Option<bitcoin::OutPoint>) -> Self {
        self.first_hop = first_hop;
        self
    }

    #[doc = r" Returns the node's native identifier of the attempt's first-hop channel, when known."]
    #[must_use]
    pub const fn first_hop_channel(&self) -> Option<&super::ChannelId> {
        self.first_hop_channel.as_ref()
    }

    #[doc = r" Returns the funding outpoint of the attempt's first-hop channel, when known."]
    #[must_use]
    pub const fn first_hop(&self) -> Option<bitcoin::OutPoint> {
        self.first_hop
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
