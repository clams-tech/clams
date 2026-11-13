#![doc = "Collection of source facts into settlement groups and the public reconcile entry points."]
use super::{
    BTreeMap, CorrelationKey, Entry, LightningGroupKey, LightningReconcileOutcome,
    LightningReviewReason, LightningSkipReason, RoutingClaims, SettledForward, SettledInvoice,
    SettledPayment, SettlementGroup, SettlementRail, UnresolvedSettlementEndpoint, add_invoice,
    add_routing_claims, collect_presence, correlation_key, invoice_source_group_key,
    payment_source_group_key, resolve_settlement_group, resolved_forward, routing_claims,
};

#[doc = r" Reconciles settled Lightning facts into independent per-group outcomes."]
#[doc = r""]
#[doc = r" Exact repeats of a source ID are idempotent. Different facts at the same"]
#[doc = r" source ID resolve to the greatest fact in `Ord` order, independent of input"]
#[doc = r" order, and never raise a review. Distinct source IDs remain"]
#[doc = r" distinct even when they share a payment hash. Mixed payment/invoice perspectives"]
#[doc = r" require an explicit [`crate::lightning::CorrelationGroupId`], even for one pair;"]
#[doc = r" a shared hash or AMP set alone does not establish accounting correspondence."]
#[doc = r" Separately linked sources retain their explicit-link attribution. Every resolved payment, invoice, and forward retains its own source"]
#[doc = r" timestamp and journal ID."]
#[must_use]
pub fn reconcile_lightning(
    payments: &[SettledPayment],
    invoices: &[SettledInvoice],
    forwards: &[SettledForward],
) -> Vec<LightningReconcileOutcome> {
    reconcile_lightning_with_presence(payments, invoices, forwards, &[])
}

#[doc = r" Reconciles complete Lightning facts together with amountless retained endpoints."]
#[doc = ""]
#[doc = r" Incomplete endpoints can conservatively prevent unsupported external"]
#[doc = r" attribution, but cannot supply amounts, establish correspondence, or create"]
#[doc = r" activities. Existing explicit settlement links retain their authority."]
#[must_use]
pub fn reconcile_lightning_with_presence(
    payments: &[SettledPayment],
    invoices: &[SettledInvoice],
    forwards: &[SettledForward],
    unresolved: &[UnresolvedSettlementEndpoint],
) -> Vec<LightningReconcileOutcome> {
    let payments_by_source = collect_sources(payments, |payment| {
        (payment.network(), payment.wallet(), payment.id().clone())
    });
    let invoices_by_source = collect_sources(invoices, |invoice| {
        (invoice.network(), invoice.wallet(), invoice.id().clone())
    });
    let forwards_by_source = collect_sources(forwards, |forward| {
        (forward.network(), forward.wallet(), forward.id().clone())
    });
    let presence_by_correlation =
        collect_presence(unresolved, &payments_by_source, &invoices_by_source);
    let mut outcomes = Vec::new();

    let (groups, skipped) = group_settlements(
        payments_by_source.into_values(),
        invoices_by_source.into_values(),
    );
    let mut groups = groups;
    for (key, presence) in &presence_by_correlation {
        let group = groups.entry(key.clone()).or_default();
        group
            .amp_addresses
            .extend(presence.amp_addresses.iter().copied());
    }
    outcomes.extend(skipped);

    let eligible_routing_claims = routing_claims(&groups, &presence_by_correlation);
    let mut accepted_routing_claims = RoutingClaims::new();
    for (key, group) in &groups {
        let outcome = resolve_settlement_group(
            key,
            group,
            &forwards_by_source,
            &eligible_routing_claims,
            presence_by_correlation.get(key),
        );
        if matches!(outcome, LightningReconcileOutcome::Resolved { .. }) {
            add_routing_claims(group, &mut accepted_routing_claims);
        }
        outcomes.push(outcome);
    }

    for ((network, wallet, id), forward) in forwards_by_source {
        let source_key = (network, wallet, id.clone());
        let total_claim = eligible_routing_claims.get(&source_key).copied().flatten();
        if eligible_routing_claims.contains_key(&source_key) && total_claim.is_none() {
            outcomes.push(LightningReconcileOutcome::NeedsReview {
                key: LightningGroupKey::Forward {
                    network,
                    wallet,
                    id: id.clone(),
                },
                reason: LightningReviewReason::InternalRoutingClaimTotalOverflow {
                    forward_wallet: wallet,
                    forward_id: id,
                },
            });
        } else if total_claim.unwrap_or(0) > forward.earned_fee_msats() {
            outcomes.push(LightningReconcileOutcome::NeedsReview {
                key: LightningGroupKey::Forward {
                    network,
                    wallet,
                    id: id.clone(),
                },
                reason: LightningReviewReason::InternalRoutingClaimExceedsForward {
                    forward_wallet: wallet,
                    forward_id: id,
                    claimed_msats: total_claim.unwrap_or(0),
                    earned_msats: forward.earned_fee_msats(),
                },
            });
        } else if forward.earned_fee_msats() == 0 && !forward.has_explicit_leg_evidence() {
            outcomes.push(LightningReconcileOutcome::Skipped {
                key: LightningGroupKey::Forward {
                    network,
                    wallet,
                    id,
                },
                reason: LightningSkipReason::ZeroFeeAggregateForward,
            });
        } else {
            let accepted_msats = accepted_routing_claims
                .get(&source_key)
                .copied()
                .flatten()
                .unwrap_or(0);
            outcomes.push(resolved_forward(forward, accepted_msats));
        }
    }

    outcomes.sort_by(|left, right| left.key().cmp(right.key()));
    outcomes
}
pub(super) fn collect_sources<T, K>(values: &[T], key: impl Fn(&T) -> K) -> BTreeMap<K, T>
where
    T: Clone + Ord,
    K: Clone + Ord,
{
    let mut collected = BTreeMap::new();
    for value in values {
        match collected.entry(key(value)) {
            Entry::Vacant(entry) => {
                entry.insert(value.clone());
            }
            Entry::Occupied(mut entry) => {
                if value > entry.get() {
                    entry.insert(value.clone());
                }
            }
        }
    }
    collected
}
pub(super) fn group_settlements(
    payments: impl Iterator<Item = SettledPayment>,
    invoices: impl Iterator<Item = SettledInvoice>,
) -> (
    BTreeMap<CorrelationKey, SettlementGroup>,
    Vec<LightningReconcileOutcome>,
) {
    let mut groups = BTreeMap::<CorrelationKey, SettlementGroup>::new();
    let mut skipped = Vec::new();
    for payment in payments {
        match payment.rail() {
            SettlementRail::Lightning => add_payment(&mut groups, payment),
            SettlementRail::Onchain(paid_outpoint) => {
                skipped.push(LightningReconcileOutcome::Skipped {
                    key: payment_source_group_key(&payment),
                    reason: LightningSkipReason::OnchainSettlement { paid_outpoint },
                });
            }
        }
    }
    for invoice in invoices {
        match invoice.rail() {
            SettlementRail::Lightning => add_invoice(&mut groups, invoice),
            SettlementRail::Onchain(paid_outpoint) => {
                skipped.push(LightningReconcileOutcome::Skipped {
                    key: invoice_source_group_key(&invoice),
                    reason: LightningSkipReason::OnchainSettlement { paid_outpoint },
                });
            }
        }
    }
    (groups, skipped)
}
pub(super) fn add_payment(
    groups: &mut BTreeMap<CorrelationKey, SettlementGroup>,
    payment: SettledPayment,
) {
    let key = correlation_key(payment.network(), payment.correlation());
    let group = groups.entry(key).or_default();
    if let Some(address) = payment.correlation().payment_address() {
        group.amp_addresses.insert(address);
    }
    group.payments.push(payment);
}
