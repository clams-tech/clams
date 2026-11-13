#![doc = "Wallet attribution and resolved activity for a reconciled Lightning settlement group."]
use super::{
    BTreeSet, ConnectionId, LightningActivity, LightningGroupKey, LightningReconcileOutcome,
    LightningReviewReason, ResolvedLightningActivity, SettledForward, SettledInvoice,
    SettledPayment, SettlementAttribution, SettlementLinkId,
};

pub(super) fn source_attribution(
    link: Option<&SettlementLinkId>,
    counterpart_wallets: &[ConnectionId],
) -> SettlementAttribution {
    if let Some(link) = link {
        SettlementAttribution::LinkedInternal(link.clone())
    } else if counterpart_wallets.is_empty() {
        SettlementAttribution::External
    } else {
        SettlementAttribution::OwnedWallets(counterpart_wallets.to_vec())
    }
}
pub(super) fn unique_wallets(values: impl Iterator<Item = ConnectionId>) -> Vec<ConnectionId> {
    values.collect::<BTreeSet<_>>().into_iter().collect()
}
pub(super) fn checked_sum(mut values: impl Iterator<Item = u64>) -> Option<u64> {
    values.try_fold(0_u64, u64::checked_add)
}
pub(super) fn resolve(kind: LightningActivity) -> ResolvedLightningActivity {
    let journal_id = match &kind {
        LightningActivity::Payment { payment, .. } => payment.journal_id().clone(),
        LightningActivity::Invoice { invoice, .. } => invoice.journal_id().clone(),
        LightningActivity::Forward { forward, .. } => forward.journal_id().clone(),
    };
    ResolvedLightningActivity { journal_id, kind }
}
pub(super) fn resolved_forward(
    forward: SettledForward,
    internal_routing_fee_msats: u64,
) -> LightningReconcileOutcome {
    let key = LightningGroupKey::Forward {
        network: forward.network(),
        wallet: forward.wallet(),
        id: forward.id().clone(),
    };
    LightningReconcileOutcome::Resolved {
        key,
        activities: vec![resolve(LightningActivity::Forward {
            forward,
            internal_routing_fee_msats,
        })],
    }
}
pub(super) const fn needs_review(
    key: LightningGroupKey,
    reason: LightningReviewReason,
) -> LightningReconcileOutcome {
    LightningReconcileOutcome::NeedsReview { key, reason }
}
pub(super) fn payment_source_group_key(payment: &SettledPayment) -> LightningGroupKey {
    LightningGroupKey::PaymentSource {
        network: payment.network(),
        wallet: payment.wallet(),
        id: payment.id().clone(),
    }
}
pub(super) fn invoice_source_group_key(invoice: &SettledInvoice) -> LightningGroupKey {
    LightningGroupKey::InvoiceSource {
        network: invoice.network(),
        wallet: invoice.wallet(),
        id: invoice.id().clone(),
    }
}
