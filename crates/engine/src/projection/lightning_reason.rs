#![doc = r" Review-detail text for Lightning reconciliation reasons, rendered from typed facts."]

use clams_journal::lightning::{LightningReviewReason, LightningSkipReason};

pub(in crate::projection) fn review_reason_text(reason: &LightningReviewReason) -> String {
    match reason {
        LightningReviewReason::AmbiguousCorrelationReuse {
            payment_count,
            invoice_count,
        } => format!(
            "ambiguous correlation reuse: payment_count={payment_count} invoice_count={invoice_count}"
        ),
        LightningReviewReason::IncompleteCorrelatedSettlementEvidence => {
            "incomplete correlated settlement evidence".to_owned()
        }
        LightningReviewReason::AmbiguousRecipientAllocation {
            payment_count,
            invoice_count,
        } => format!(
            "ambiguous recipient allocation: payment_count={payment_count} invoice_count={invoice_count}"
        ),
        LightningReviewReason::SettlementValueMismatch {
            payment_principal_msats,
            invoice_gross_msats,
        } => format!(
            "owned settlement value mismatch: payment_principal_msats={payment_principal_msats} invoice_gross_msats={invoice_gross_msats}"
        ),
        LightningReviewReason::InvoiceGrossBelowRequested {
            invoice_id,
            requested_msats,
            gross_msats,
        } => format!(
            "invoice gross below requested: invoice_id={invoice_id} requested_msats={requested_msats} gross_msats={gross_msats}"
        ),
        LightningReviewReason::UnexplainedRecipientDifference {
            invoice_id,
            gross_msats,
            net_msats,
            liquidity_fee_msats,
        } => format!(
            "unexplained recipient difference: invoice_id={invoice_id} gross_msats={gross_msats} net_msats={net_msats} liquidity_fee_msats={liquidity_fee_msats}"
        ),
        LightningReviewReason::SettlementTotalOverflow => "settlement total overflow".to_owned(),
        LightningReviewReason::InternalRoutingReferenceMissing {
            payment_id,
            forward_wallet,
            forward_id,
        } => format!(
            "internal routing reference missing: payment_id={payment_id} forward_wallet={forward_wallet} forward_id={forward_id}"
        ),
        LightningReviewReason::InternalRoutingClaimExceedsForward {
            forward_wallet,
            forward_id,
            claimed_msats,
            earned_msats,
        } => format!(
            "internal routing claim exceeds forward: forward_wallet={forward_wallet} forward_id={forward_id} claimed_msats={claimed_msats} earned_msats={earned_msats}"
        ),
        LightningReviewReason::InternalRoutingClaimTotalOverflow {
            forward_wallet,
            forward_id,
        } => format!(
            "internal routing claim total overflow: forward_wallet={forward_wallet} forward_id={forward_id}"
        ),
    }
}

pub(in crate::projection) fn skip_reason_text(reason: &LightningSkipReason) -> String {
    match reason {
        LightningSkipReason::OnchainSettlement { paid_outpoint } => {
            format!("onchain settlement: paid_outpoint={paid_outpoint}")
        }
        LightningSkipReason::ZeroFeeAggregateForward => "zero fee aggregate forward".to_owned(),
    }
}
