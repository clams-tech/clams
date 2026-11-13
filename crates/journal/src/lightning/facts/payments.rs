#![doc = "Settled Lightning payment fact, its HTLC parts and internal routing fees."]
use super::header::SettlementHeader;
use super::{
    BTreeSet, ConnectionId, DateTime, ForwardId, InvoiceHtlcPart, LightningFactsError, Network,
    PaymentAttemptAmounts, PaymentHash, PaymentHtlcPart, PaymentId, SettlementAssetLocation,
    SettlementCorrelation, SettlementLinkId, SettlementRail, Utc, checked_sum, source_journal_id,
    validate_maximum, validate_payment_amounts, validate_positive, validate_unique_lineage,
};
use clams_ledger::JournalId;
use std::ops::Deref;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum PaymentParts {
    Unspecified,
    Htlcs(Vec<PaymentHtlcPart>),
    Attempts(Vec<PaymentAttemptAmounts>),
}

impl InvoiceHtlcPart {
    #[doc = r" Returns the explicit recipient liquidity fee deducted from this HTLC."]
    #[must_use]
    pub const fn liquidity_fee_msats(&self) -> u64 {
        self.liquidity_fee_msats
    }

    #[doc = r" Returns the AMP child hash, when exposed."]
    #[must_use]
    pub const fn child_payment_hash(&self) -> Option<PaymentHash> {
        self.child_payment_hash
    }

    #[doc = r" Returns explicit per-HTLC custody evidence, if supplied."]
    #[must_use]
    pub const fn asset_location(&self) -> Option<&SettlementAssetLocation> {
        self.asset_location.as_ref()
    }
}
#[doc = r" An explicit reference proving that a paid fee was earned by an owned forward."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InternalRoutingFee {
    pub(super) forward_wallet: ConnectionId,
    pub(super) forward_id: ForwardId,
    pub(super) amount_msats: u64,
}
impl InternalRoutingFee {
    #[doc = r" Validates an explicit owned-forward fee reference."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error when the amount is zero or out of range."]
    pub fn try_new(
        forward_wallet: ConnectionId,
        forward_id: ForwardId,
        amount_msats: u64,
    ) -> Result<Self, LightningFactsError> {
        validate_positive(amount_msats, LightningFactsError::ZeroInternalRoutingFee)?;
        validate_maximum(amount_msats, |value, maximum_msats| {
            LightningFactsError::InternalRoutingFeeExceedsMaximum {
                amount_msats: value,
                maximum_msats,
            }
        })?;
        Ok(Self {
            forward_wallet,
            forward_id,
            amount_msats,
        })
    }

    #[doc = r" Returns the wallet that reported the referenced forward."]
    #[must_use]
    pub const fn forward_wallet(&self) -> ConnectionId {
        self.forward_wallet
    }

    #[doc = r" Returns the forwarding event ID."]
    #[must_use]
    pub const fn forward_id(&self) -> &ForwardId {
        &self.forward_id
    }

    #[doc = r" Returns the exact internally earned fee."]
    #[must_use]
    pub const fn amount_msats(&self) -> u64 {
        self.amount_msats
    }
}
#[doc = r" A complete successful outgoing settlement reported by one source."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SettledPayment {
    pub(super) header: SettlementHeader<PaymentId>,
    pub(super) principal_msats: u64,
    pub(super) fee_msats: u64,
    pub(super) parts: PaymentParts,
    pub(super) internal_routing_fees: Vec<InternalRoutingFee>,
    journal_id: JournalId,
}
impl Deref for SettledPayment {
    type Target = SettlementHeader<PaymentId>;

    fn deref(&self) -> &Self::Target {
        &self.header
    }
}
impl SettledPayment {
    #[doc = r" Returns the source settlement timestamp."]
    #[must_use]
    pub const fn settled_at(&self) -> DateTime<Utc> {
        self.header.settled_at
    }
}
impl SettledPayment {
    #[doc = r" Validates one source-native outgoing settlement aggregate."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a monetary validation error for invalid principal or fee values."]
    pub fn try_new(
        network: Network,
        id: PaymentId,
        correlation: SettlementCorrelation,
        rail: SettlementRail,
        wallet: ConnectionId,
        settled_at: DateTime<Utc>,
        amounts: crate::lightning::PaymentAmountsMsats,
    ) -> Result<Self, LightningFactsError> {
        let crate::lightning::PaymentAmountsMsats {
            principal: principal_msats,
            fee: fee_msats,
        } = amounts;
        validate_payment_amounts(principal_msats, fee_msats)?;
        let journal_id = source_journal_id(network, "payment", wallet, id.as_str())?;
        Ok(Self {
            header: SettlementHeader::lightning(network, id, correlation, rail, wallet, settled_at),
            principal_msats,
            fee_msats,
            parts: PaymentParts::Unspecified,
            internal_routing_fees: Vec::new(),
            journal_id,
        })
    }

    pub(in crate::lightning) const fn journal_id(&self) -> &JournalId {
        &self.journal_id
    }

    #[doc = r" Attaches complete source-provided HTLC lineage and custody allocation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error for duplicate HTLCs or aggregate differences."]
    pub fn try_with_htlc_parts(
        mut self,
        mut parts: Vec<PaymentHtlcPart>,
    ) -> Result<Self, LightningFactsError> {
        if !matches!(self.parts, PaymentParts::Unspecified) {
            return Err(LightningFactsError::PaymentPartsAlreadySet);
        }
        validate_unique_lineage(parts.iter().map(PaymentHtlcPart::lineage))?;
        let principal_msats = checked_sum(
            parts.iter().map(PaymentHtlcPart::principal_msats),
            LightningFactsError::HtlcPartTotalOverflow,
        )?;
        let fee_msats = checked_sum(
            parts.iter().map(PaymentHtlcPart::fee_msats),
            LightningFactsError::HtlcPartTotalOverflow,
        )?;
        if principal_msats != self.principal_msats || fee_msats != self.fee_msats {
            return Err(LightningFactsError::PaymentHtlcTotalMismatch);
        }
        parts.sort_by(|left, right| left.lineage.cmp(&right.lineage));
        if !parts.is_empty() {
            self.parts = PaymentParts::Htlcs(parts);
        }
        Ok(self)
    }

    #[doc = r" Attaches source-local payment attempt amounts without inventing HTLC"]
    #[doc = r" channel lineage. IDs are canonicalized within this payment."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error for duplicate IDs, aggregate differences, or mixing"]
    #[doc = r" this representation with native HTLC parts."]
    pub fn try_with_attempt_amounts(
        mut self,
        mut attempts: Vec<PaymentAttemptAmounts>,
    ) -> Result<Self, LightningFactsError> {
        if !matches!(self.parts, PaymentParts::Unspecified) {
            return Err(LightningFactsError::PaymentPartsAlreadySet);
        }
        let mut ids = BTreeSet::new();
        for attempt in &attempts {
            if !ids.insert(attempt.attempt_id()) {
                return Err(LightningFactsError::DuplicatePaymentAttemptId);
            }
        }
        let (principal_msats, fee_msats) = super::payment_attempts::totals(&attempts)?;
        if principal_msats != self.principal_msats || fee_msats != self.fee_msats {
            return Err(LightningFactsError::PaymentAttemptTotalMismatch);
        }
        attempts.sort_by_key(PaymentAttemptAmounts::attempt_id);
        if !attempts.is_empty() {
            self.parts = PaymentParts::Attempts(attempts);
        }
        Ok(self)
    }

    #[doc = r" Attaches explicit references to fees earned by owned forwards."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error for duplicate references or a total above the paid fee."]
    pub fn try_with_internal_routing_fees(
        mut self,
        mut fees: Vec<InternalRoutingFee>,
    ) -> Result<Self, LightningFactsError> {
        let mut identities = BTreeSet::new();
        for fee in &fees {
            if !identities.insert((fee.forward_wallet(), fee.forward_id().clone())) {
                return Err(LightningFactsError::DuplicateInternalRoutingReference);
            }
        }
        let internal_msats = checked_sum(
            fees.iter().map(InternalRoutingFee::amount_msats),
            LightningFactsError::InternalRoutingFeeTotalOverflow,
        )?;
        if internal_msats > self.fee_msats {
            return Err(LightningFactsError::InternalRoutingFeeExceedsPaymentFee);
        }
        fees.sort_by(|left, right| {
            (left.forward_wallet(), left.forward_id())
                .cmp(&(right.forward_wallet(), right.forward_id()))
        });
        self.internal_routing_fees = fees;
        Ok(self)
    }

    #[doc = r" Marks principal as linked to another explicitly identified internal event."]
    #[must_use]
    pub fn with_settlement_link(mut self, link: SettlementLinkId) -> Self {
        self.header = self.header.linked(link);
        self
    }

    #[doc = r" Routes the physical asset leg through an explicitly established claim."]
    #[doc = r""]
    #[doc = r" This is separate from internal-counterparty evidence carried by"]
    #[doc = r" [`Self::with_settlement_link`]."]
    #[must_use]
    pub fn with_asset_location(mut self, location: SettlementAssetLocation) -> Self {
        self.header = self.header.located(location);
        self
    }

    #[doc = r" Returns value delivered to the recipient."]
    #[must_use]
    pub const fn principal_msats(&self) -> u64 {
        self.principal_msats
    }

    #[doc = r" Returns routing fee paid by the sender."]
    #[must_use]
    pub const fn fee_msats(&self) -> u64 {
        self.fee_msats
    }
}
