#![doc = "Per-correlation presence of unresolved endpoints used to detect incomplete counterpart evidence."]
use super::{
    BTreeMap, BTreeSet, CorrelationKey, InvoiceSourceKey, PaymentSourceKey, SettledInvoice,
    SettledPayment, SettlementCorrelation, SettlementRail, UnresolvedEndpointIdentity,
    UnresolvedSettlementEndpoint, correlation_key,
};

#[derive(Default)]
pub(super) struct CorrelationPresence {
    pub(super) payments: bool,
    pub(super) invoices: bool,
    pub(super) unknown: bool,
    pub(super) amp_addresses: BTreeSet<super::PaymentAddress>,
}

impl CorrelationPresence {
    pub(super) const fn is_empty(&self) -> bool {
        !self.payments && !self.invoices && !self.unknown
    }
}

pub(super) fn collect_presence(
    unresolved: &[UnresolvedSettlementEndpoint],
    accepted_payments: &BTreeMap<PaymentSourceKey, SettledPayment>,
    accepted_invoices: &BTreeMap<InvoiceSourceKey, SettledInvoice>,
) -> BTreeMap<CorrelationKey, CorrelationPresence> {
    let mut by_correlation = BTreeMap::<CorrelationKey, CorrelationPresence>::new();
    let mut seen = BTreeSet::new();
    for endpoint in unresolved {
        if !seen.insert((
            endpoint.network(),
            endpoint.correlation().clone(),
            endpoint.identity().clone(),
        )) || exact_fact_exists(endpoint, accepted_payments, accepted_invoices)
        {
            continue;
        }
        record_endpoint(&mut by_correlation, endpoint);
    }
    by_correlation
}

fn exact_fact_exists(
    endpoint: &UnresolvedSettlementEndpoint,
    payments: &BTreeMap<PaymentSourceKey, SettledPayment>,
    invoices: &BTreeMap<InvoiceSourceKey, SettledInvoice>,
) -> bool {
    match endpoint.identity() {
        UnresolvedEndpointIdentity::Payment { wallet, id } => payments
            .get(&(endpoint.network(), *wallet, id.clone()))
            .is_some_and(|payment| {
                payment.rail() == SettlementRail::Lightning
                    && payment.correlation() == endpoint.correlation()
            }),
        UnresolvedEndpointIdentity::Invoice { wallet, id } => invoices
            .get(&(endpoint.network(), *wallet, id.clone()))
            .is_some_and(|invoice| {
                invoice.rail() == SettlementRail::Lightning
                    && invoice.correlation() == endpoint.correlation()
            }),
        UnresolvedEndpointIdentity::Unknown { .. } => false,
    }
}

fn record_endpoint(
    by_correlation: &mut BTreeMap<CorrelationKey, CorrelationPresence>,
    endpoint: &UnresolvedSettlementEndpoint,
) {
    let key = correlation_key(endpoint.network(), endpoint.correlation());
    let presence = by_correlation.entry(key).or_default();
    match endpoint.identity() {
        UnresolvedEndpointIdentity::Payment { .. } => presence.payments = true,
        UnresolvedEndpointIdentity::Invoice { .. } => presence.invoices = true,
        UnresolvedEndpointIdentity::Unknown { .. } => presence.unknown = true,
    }
    if let SettlementCorrelation::Amp {
        payment_address: Some(address),
        ..
    } = endpoint.correlation()
    {
        presence.amp_addresses.insert(*address);
    }
}
