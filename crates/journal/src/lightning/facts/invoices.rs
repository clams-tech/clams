#![doc = "Settled Lightning invoice fact and its HTLC part accessors."]
use super::header::SettlementHeader;
use super::{
    ConnectionId, DateTime, InternalRoutingFee, InvoiceHtlcPart, InvoiceId, LightningFactsError,
    Network, PaymentAttemptAmounts, PaymentHtlcPart, SettledPayment, SettlementAssetLocation,
    SettlementCorrelation, SettlementLinkId, SettlementRail, Utc, checked_sum,
    payments::PaymentParts, source_journal_id, validate_maximum, validate_positive,
    validate_unique_lineage,
};
use clams_ledger::JournalId;
use std::ops::Deref;

impl SettledPayment {
    #[doc = r" Returns complete HTLC lineage when supplied."]
    #[must_use]
    pub fn htlc_parts(&self) -> &[PaymentHtlcPart] {
        match &self.parts {
            PaymentParts::Htlcs(parts) => parts,
            PaymentParts::Unspecified | PaymentParts::Attempts(_) => &[],
        }
    }

    #[doc = r" Returns amount-only attempts when the source did not expose HTLC lineage."]
    #[must_use]
    pub fn attempt_amounts(&self) -> &[PaymentAttemptAmounts] {
        match &self.parts {
            PaymentParts::Attempts(attempts) => attempts,
            PaymentParts::Unspecified | PaymentParts::Htlcs(_) => &[],
        }
    }

    #[doc = r" Returns explicit owned-forward fee references."]
    #[must_use]
    pub fn internal_routing_fees(&self) -> &[InternalRoutingFee] {
        &self.internal_routing_fees
    }
}
#[doc = r" A complete successful incoming invoice settlement reported by one source."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SettledInvoice {
    pub(super) header: SettlementHeader<InvoiceId>,
    pub(super) requested_msats: Option<u64>,
    pub(super) gross_msats: u64,
    pub(super) net_msats: u64,
    pub(super) liquidity_fee_msats: u64,
    pub(super) htlc_parts: Vec<InvoiceHtlcPart>,
    journal_id: JournalId,
}
impl Deref for SettledInvoice {
    type Target = SettlementHeader<InvoiceId>;

    fn deref(&self) -> &Self::Target {
        &self.header
    }
}
impl SettledInvoice {
    #[doc = r" Returns the source settlement timestamp."]
    #[must_use]
    pub const fn settled_at(&self) -> DateTime<Utc> {
        self.header.settled_at
    }
}
impl SettledInvoice {
    #[doc = r" Validates gross settlement, net wallet cash, and recipient liquidity fee."]
    #[doc = r""]
    #[doc = r" Net plus liquidity fee cannot exceed gross. Any lower explained total and"]
    #[doc = r" any settlement below a fixed request remain available to reconciliation"]
    #[doc = r" as explicit review cases instead of failing the complete input batch."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a monetary validation error for inconsistent values."]
    pub fn try_new(
        network: Network,
        id: InvoiceId,
        correlation: SettlementCorrelation,
        rail: SettlementRail,
        wallet: ConnectionId,
        settled_at: DateTime<Utc>,
        amounts: crate::lightning::InvoiceAmountsMsats,
    ) -> Result<Self, LightningFactsError> {
        let crate::lightning::InvoiceAmountsMsats {
            requested: requested_msats,
            gross: gross_msats,
            net: net_msats,
            liquidity_fee: liquidity_fee_msats,
        } = amounts;
        validate_positive(gross_msats, LightningFactsError::ZeroInvoiceGross)?;
        validate_maximum(gross_msats, |value, maximum_msats| {
            LightningFactsError::InvoiceGrossExceedsMaximum {
                gross_msats: value,
                maximum_msats,
            }
        })?;
        validate_maximum(net_msats, |value, maximum_msats| {
            LightningFactsError::InvoiceNetExceedsMaximum {
                net_msats: value,
                maximum_msats,
            }
        })?;
        validate_maximum(liquidity_fee_msats, |value, maximum_msats| {
            LightningFactsError::LiquidityFeeExceedsMaximum {
                liquidity_fee_msats: value,
                maximum_msats,
            }
        })?;
        if let Some(requested_msats) = requested_msats {
            validate_positive(requested_msats, LightningFactsError::ZeroInvoiceRequested)?;
            validate_maximum(requested_msats, |value, maximum_msats| {
                LightningFactsError::InvoiceRequestedExceedsMaximum {
                    requested_msats: value,
                    maximum_msats,
                }
            })?;
        }
        let explained = net_msats
            .checked_add(liquidity_fee_msats)
            .ok_or(LightningFactsError::InvoiceGrossCompositionOverflow)?;
        if explained > gross_msats {
            return Err(LightningFactsError::InvoiceDeductionsExceedGross);
        }
        let journal_id = source_journal_id(network, "invoice", wallet, id.as_str())?;
        Ok(Self {
            header: SettlementHeader::lightning(network, id, correlation, rail, wallet, settled_at),
            requested_msats,
            gross_msats,
            net_msats,
            liquidity_fee_msats,
            htlc_parts: Vec::new(),
            journal_id,
        })
    }

    pub(in crate::lightning) const fn journal_id(&self) -> &JournalId {
        &self.journal_id
    }

    #[doc = r" Attaches complete incoming HTLC lineage and custody allocation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error for duplicate HTLCs or any gross, net, or fee difference."]
    pub fn try_with_htlc_parts(
        mut self,
        mut parts: Vec<InvoiceHtlcPart>,
    ) -> Result<Self, LightningFactsError> {
        validate_unique_lineage(parts.iter().map(InvoiceHtlcPart::lineage))?;
        let gross_msats = checked_sum(
            parts.iter().map(InvoiceHtlcPart::gross_msats),
            LightningFactsError::HtlcPartTotalOverflow,
        )?;
        let net_msats = checked_sum(
            parts.iter().map(InvoiceHtlcPart::net_msats),
            LightningFactsError::HtlcPartTotalOverflow,
        )?;
        let liquidity_fee_msats = checked_sum(
            parts.iter().map(InvoiceHtlcPart::liquidity_fee_msats),
            LightningFactsError::HtlcPartTotalOverflow,
        )?;
        if gross_msats != self.gross_msats
            || net_msats != self.net_msats
            || liquidity_fee_msats != self.liquidity_fee_msats
        {
            return Err(LightningFactsError::InvoiceHtlcTotalMismatch);
        }
        parts.sort_by(|left, right| left.lineage.cmp(&right.lineage));
        self.htlc_parts = parts;
        Ok(self)
    }

    #[doc = r" Marks gross principal as linked to another explicitly identified event."]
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

    #[doc = r" Returns requested value, absent for amountless invoices."]
    #[must_use]
    pub const fn requested_msats(&self) -> Option<u64> {
        self.requested_msats
    }

    #[doc = r" Returns gross value settled by the payer."]
    #[must_use]
    pub const fn gross_msats(&self) -> u64 {
        self.gross_msats
    }

    #[doc = r" Returns net increase in the recipient asset."]
    #[must_use]
    pub const fn net_msats(&self) -> u64 {
        self.net_msats
    }

    #[doc = r" Returns the explicit recipient-side liquidity fee."]
    #[must_use]
    pub const fn liquidity_fee_msats(&self) -> u64 {
        self.liquidity_fee_msats
    }

    #[doc = r" Returns gross value not explained by net cash and the explicit fee."]
    #[must_use]
    pub const fn unexplained_difference_msats(&self) -> u64 {
        self.gross_msats
            .saturating_sub(self.net_msats.saturating_add(self.liquidity_fee_msats))
    }

    #[doc = r" Returns complete HTLC lineage when supplied."]
    #[must_use]
    pub fn htlc_parts(&self) -> &[InvoiceHtlcPart] {
        &self.htlc_parts
    }
}
