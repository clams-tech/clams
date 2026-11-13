#![doc = "Matching of payments, invoices and routing claims into resolved settlement groups."]
use super::{
    BTreeMap, CorrelationKey, CorrelationPresence, ForwardSourceKey, InternalRoutingFee,
    LightningActivity, LightningGroupKey, LightningReconcileOutcome, LightningReviewReason,
    Network, RoutingClaims, SettledForward, SettledInvoice, SettledPayment, SettlementCorrelation,
    SettlementGroup, checked_sum, needs_review, resolve, source_attribution, unique_wallets,
};

pub(super) fn add_invoice(
    groups: &mut BTreeMap<CorrelationKey, SettlementGroup>,
    invoice: SettledInvoice,
) {
    let key = correlation_key(invoice.network(), invoice.correlation());
    let group = groups.entry(key).or_default();
    if let Some(address) = invoice.correlation().payment_address() {
        group.amp_addresses.insert(address);
    }
    group.invoices.push(invoice);
}
pub(super) fn correlation_key(
    network: Network,
    correlation: &SettlementCorrelation,
) -> CorrelationKey {
    match correlation {
        SettlementCorrelation::PaymentHash {
            payment_hash,
            group_id,
        } => CorrelationKey::PaymentHash {
            network,
            payment_hash: *payment_hash,
            group_id: group_id.clone(),
        },
        SettlementCorrelation::Amp {
            set_id, group_id, ..
        } => CorrelationKey::Amp {
            network,
            set_id: *set_id,
            group_id: group_id.clone(),
        },
    }
}
pub(super) fn public_group_key(key: &CorrelationKey, group: &SettlementGroup) -> LightningGroupKey {
    match key {
        CorrelationKey::PaymentHash {
            network,
            payment_hash,
            group_id,
        } => LightningGroupKey::Settlement {
            network: *network,
            correlation: SettlementCorrelation::PaymentHash {
                payment_hash: *payment_hash,
                group_id: group_id.clone(),
            },
        },
        CorrelationKey::Amp {
            network,
            set_id,
            group_id,
        } => LightningGroupKey::Settlement {
            network: *network,
            correlation: SettlementCorrelation::Amp {
                set_id: *set_id,
                payment_address: group.amp_addresses.first().copied(),
                group_id: group_id.clone(),
            },
        },
    }
}
pub(super) fn routing_claims(
    groups: &BTreeMap<CorrelationKey, SettlementGroup>,
    presence_by_correlation: &BTreeMap<CorrelationKey, CorrelationPresence>,
) -> RoutingClaims {
    let mut claims = BTreeMap::new();
    for (key, group) in groups {
        if base_review_reason(key, group, presence_by_correlation.get(key)).is_none() {
            add_routing_claims(group, &mut claims);
        }
    }
    claims
}
pub(super) fn add_routing_claims(group: &SettlementGroup, claims: &mut RoutingClaims) {
    for payment in &group.payments {
        for fee in payment.internal_routing_fees() {
            let key = (
                payment.network(),
                fee.forward_wallet(),
                fee.forward_id().clone(),
            );
            let entry = claims.entry(key).or_insert(Some(0_u64));
            *entry = entry.and_then(|total| total.checked_add(fee.amount_msats()));
        }
    }
}
pub(super) fn resolve_settlement_group(
    key: &CorrelationKey,
    group: &SettlementGroup,
    forwards: &BTreeMap<ForwardSourceKey, SettledForward>,
    routing_claims: &RoutingClaims,
    presence: Option<&CorrelationPresence>,
) -> LightningReconcileOutcome {
    let public_key = public_group_key(key, group);
    let review_reason = base_review_reason(key, group, presence)
        .or_else(|| routing_review_reason(group, forwards, routing_claims));
    if let Some(reason) = review_reason {
        return needs_review(public_key, reason);
    }

    let matching_payments = unlinked_payments(group);
    let matching_invoices = unlinked_invoices(group);
    let payment_wallets = unique_wallets(matching_payments.iter().map(|payment| payment.wallet()));
    let invoice_wallets = unique_wallets(matching_invoices.iter().map(|invoice| invoice.wallet()));
    let mut activities =
        Vec::with_capacity(group.payments.len().saturating_add(group.invoices.len()));
    for payment in &group.payments {
        let attribution = source_attribution(payment.settlement_link(), &invoice_wallets);
        let internal_routing_fee_msats = payment
            .internal_routing_fees()
            .iter()
            .map(InternalRoutingFee::amount_msats)
            .sum();
        activities.push(resolve(LightningActivity::Payment {
            payment: payment.clone(),
            attribution,
            internal_routing_fee_msats,
        }));
    }
    for invoice in &group.invoices {
        let attribution = source_attribution(invoice.settlement_link(), &payment_wallets);
        activities.push(resolve(LightningActivity::Invoice {
            invoice: invoice.clone(),
            attribution,
        }));
    }
    activities.sort_by(|left, right| left.journal_id.cmp(&right.journal_id));
    LightningReconcileOutcome::Resolved {
        key: public_key,
        activities,
    }
}
pub(super) fn base_review_reason(
    key: &CorrelationKey,
    group: &SettlementGroup,
    presence: Option<&CorrelationPresence>,
) -> Option<LightningReviewReason> {
    invoice_review_reason(group)
        .or_else(|| matching_review_reason(key, group))
        .or_else(|| incomplete_presence_reason(group, presence))
}

fn incomplete_presence_reason(
    group: &SettlementGroup,
    presence: Option<&CorrelationPresence>,
) -> Option<LightningReviewReason> {
    let presence = presence?;
    if presence.is_empty() {
        return None;
    }
    if group.payments.is_empty() && group.invoices.is_empty() {
        return Some(LightningReviewReason::IncompleteCorrelatedSettlementEvidence);
    }

    let has_unlinked_invoice = group
        .invoices
        .iter()
        .any(|invoice| invoice.settlement_link().is_none());
    let has_unlinked_payment = group
        .payments
        .iter()
        .any(|payment| payment.settlement_link().is_none());
    let blocks_external_payment =
        (presence.invoices || presence.unknown) && !has_unlinked_invoice && has_unlinked_payment;
    let blocks_external_invoice =
        (presence.payments || presence.unknown) && !has_unlinked_payment && has_unlinked_invoice;

    (blocks_external_payment || blocks_external_invoice)
        .then_some(LightningReviewReason::IncompleteCorrelatedSettlementEvidence)
}
pub(super) fn invoice_review_reason(group: &SettlementGroup) -> Option<LightningReviewReason> {
    for invoice in &group.invoices {
        if let Some(requested_msats) = invoice
            .requested_msats()
            .filter(|requested| invoice.gross_msats() < *requested)
        {
            return Some(LightningReviewReason::InvoiceGrossBelowRequested {
                invoice_id: invoice.id().clone(),
                requested_msats,
                gross_msats: invoice.gross_msats(),
            });
        }
        if invoice.unexplained_difference_msats() > 0 {
            return Some(LightningReviewReason::UnexplainedRecipientDifference {
                invoice_id: invoice.id().clone(),
                gross_msats: invoice.gross_msats(),
                net_msats: invoice.net_msats(),
                liquidity_fee_msats: invoice.liquidity_fee_msats(),
            });
        }
    }
    None
}
pub(super) fn routing_review_reason(
    group: &SettlementGroup,
    forwards: &BTreeMap<ForwardSourceKey, SettledForward>,
    routing_claims: &RoutingClaims,
) -> Option<LightningReviewReason> {
    for payment in &group.payments {
        for fee in payment.internal_routing_fees() {
            let forward_key = (
                payment.network(),
                fee.forward_wallet(),
                fee.forward_id().clone(),
            );
            let Some(forward) = forwards.get(&forward_key) else {
                return Some(LightningReviewReason::InternalRoutingReferenceMissing {
                    payment_id: payment.id().clone(),
                    forward_wallet: fee.forward_wallet(),
                    forward_id: fee.forward_id().clone(),
                });
            };
            let claimed_msats = routing_claims.get(&forward_key).copied().flatten();
            let Some(claimed_msats) = claimed_msats else {
                return Some(LightningReviewReason::InternalRoutingClaimTotalOverflow {
                    forward_wallet: fee.forward_wallet(),
                    forward_id: fee.forward_id().clone(),
                });
            };
            if claimed_msats > forward.earned_fee_msats() {
                return Some(LightningReviewReason::InternalRoutingClaimExceedsForward {
                    forward_wallet: fee.forward_wallet(),
                    forward_id: fee.forward_id().clone(),
                    claimed_msats,
                    earned_msats: forward.earned_fee_msats(),
                });
            }
        }
    }
    None
}
pub(super) fn matching_review_reason(
    key: &CorrelationKey,
    group: &SettlementGroup,
) -> Option<LightningReviewReason> {
    let payments = unlinked_payments(group);
    let invoices = unlinked_invoices(group);
    if payments.is_empty() || invoices.is_empty() {
        return None;
    }
    if !has_explicit_group(key) {
        return (!is_internal_pair(key, &payments, &invoices)).then_some(
            LightningReviewReason::AmbiguousCorrelationReuse {
                payment_count: payments.len(),
                invoice_count: invoices.len(),
            },
        );
    }
    if invoices.len() != 1 {
        return Some(LightningReviewReason::AmbiguousRecipientAllocation {
            payment_count: payments.len(),
            invoice_count: invoices.len(),
        });
    }
    let Some(payment_total) = checked_sum(payments.iter().map(|payment| payment.principal_msats()))
    else {
        return Some(LightningReviewReason::SettlementTotalOverflow);
    };
    let Some(invoice_total) = checked_sum(invoices.iter().map(|invoice| invoice.gross_msats()))
    else {
        return Some(LightningReviewReason::SettlementTotalOverflow);
    };
    (payment_total != invoice_total).then_some(LightningReviewReason::SettlementValueMismatch {
        payment_principal_msats: payment_total,
        invoice_gross_msats: invoice_total,
    })
}
#[doc = "Whether one payment and one invoice under a bare payment hash settle the same amount, so they are our own transfer."]
fn is_internal_pair(
    key: &CorrelationKey,
    payments: &[&SettledPayment],
    invoices: &[&SettledInvoice],
) -> bool {
    matches!(key, CorrelationKey::PaymentHash { .. })
        && matches!(
            (payments, invoices),
            ([payment], [invoice]) if payment.principal_msats() == invoice.gross_msats()
        )
}
pub(super) fn unlinked_payments(group: &SettlementGroup) -> Vec<&SettledPayment> {
    group
        .payments
        .iter()
        .filter(|payment| payment.settlement_link().is_none())
        .collect()
}
pub(super) fn unlinked_invoices(group: &SettlementGroup) -> Vec<&SettledInvoice> {
    group
        .invoices
        .iter()
        .filter(|invoice| invoice.settlement_link().is_none())
        .collect()
}
pub(super) const fn has_explicit_group(key: &CorrelationKey) -> bool {
    match key {
        CorrelationKey::PaymentHash { group_id, .. } | CorrelationKey::Amp { group_id, .. } => {
            group_id.is_some()
        }
    }
}
