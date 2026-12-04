#![doc = "Projects settled NWC payments and invoices into journals."]

use super::{
    ArchivedLightningOptions, ConnectionId, InvoiceId, PaymentHash, PaymentId, SettledInvoice,
    SettledPayment, SettlementCorrelation, SettlementRail,
};

use bitcoin::hashes::Hash as _;
use clams_journal::lightning::{InvoiceAmountsMsats, PaymentAmountsMsats};

pub(crate) fn settled_nwc_payment(
    connection_id: ConnectionId,
    fact: &clams_source::NwcPaymentFact,
    options: &ArchivedLightningOptions,
) -> Result<SettledPayment, String> {
    settled_nwc_payment_network(connection_id, fact, options.network)
}

pub(crate) fn settled_nwc_payment_network(
    connection_id: ConnectionId,
    fact: &clams_source::NwcPaymentFact,
    network: clams_journal::lightning::Network,
) -> Result<SettledPayment, String> {
    if fact.direction != clams_source::NwcPaymentDirection::Outgoing
        || !matches!(
            fact.eligibility(),
            clams_source::NwcPaymentEligibility::Eligible
        )
    {
        return Err("NWC payment is not eligible for exact settlement accounting".to_owned());
    }
    let settled_at = nwc_settled_at(
        fact,
        "eligible NWC payment has no supported settlement time",
    )?;
    let fee = fact
        .fees_paid_msat
        .ok_or_else(|| "eligible NWC payment has no paid fee".to_owned())?;
    let payment_hash = fact
        .payment_hash
        .ok_or_else(|| "eligible NWC payment has no payment hash".to_owned())?;
    SettledPayment::try_new(
        network,
        PaymentId::new(&fact.transaction_id).map_err(|error| error.to_string())?,
        SettlementCorrelation::payment_hash(PaymentHash::from_byte_array(payment_hash)),
        SettlementRail::Lightning,
        connection_id,
        settled_at,
        PaymentAmountsMsats {
            principal: fact.amount_msat,
            fee,
        },
    )
    .map_err(|error| error.to_string())
}

pub(crate) fn settled_nwc_invoice(
    connection_id: ConnectionId,
    source_id: &str,
    fact: &clams_source::NwcPaymentFact,
    policy: Option<&crate::nwc_receipt_policy::NwcReceiptPolicyEntry>,
    options: &ArchivedLightningOptions,
) -> Result<SettledInvoice, String> {
    settled_nwc_invoice_network(connection_id, source_id, fact, policy, options.network)
}

pub(crate) fn settled_nwc_invoice_network(
    connection_id: ConnectionId,
    source_id: &str,
    fact: &clams_source::NwcPaymentFact,
    policy: Option<&crate::nwc_receipt_policy::NwcReceiptPolicyEntry>,
    network: clams_journal::lightning::Network,
) -> Result<SettledInvoice, String> {
    let amounts = match policy {
        Some(policy) if crate::nwc_receipt_policy::authority_matches_source(policy, fact) => {
            InvoiceAmountsMsats {
                requested: None,
                gross: policy.gross_msat,
                net: policy.net_msat,
                liquidity_fee: policy.recipient_liquidity_fee_msat,
            }
        }
        None if fact.direction == clams_source::NwcPaymentDirection::Incoming
            && matches!(
                fact.eligibility(),
                clams_source::NwcPaymentEligibility::Eligible
            ) =>
        {
            InvoiceAmountsMsats {
                requested: None,
                gross: fact.amount_msat,
                net: fact.amount_msat,
                liquidity_fee: 0,
            }
        }
        Some(_) | None => {
            return Err(
                "NWC incoming receipt lacks exact source amounts or matching policy".to_owned(),
            );
        }
    };
    let settled_at = nwc_settled_at(
        fact,
        "eligible NWC receipt has no supported settlement time",
    )?;
    let payment_hash = fact
        .payment_hash
        .ok_or_else(|| "eligible NWC receipt has no payment hash".to_owned())?;
    SettledInvoice::try_new(
        network,
        InvoiceId::new(source_id).map_err(|error| error.to_string())?,
        SettlementCorrelation::payment_hash(PaymentHash::from_byte_array(payment_hash)),
        SettlementRail::Lightning,
        connection_id,
        settled_at,
        amounts,
    )
    .map_err(|error| error.to_string())
}

#[doc = r" The whole-second settlement time of an NWC payment, or `unsupported` when it is absent or"]
#[doc = r" outside the representable range."]
fn nwc_settled_at(
    fact: &clams_source::NwcPaymentFact,
    unsupported: &str,
) -> Result<clams_ledger::Timestamp, String> {
    let seconds = fact.settled_at.ok_or_else(|| unsupported.to_owned())?;
    let seconds = i64::try_from(seconds).map_err(|error| format!("{unsupported}: {error}"))?;
    clams_ledger::Timestamp::from_timestamp(seconds, 0).ok_or_else(|| unsupported.to_owned())
}

pub(crate) fn nwc_correlation_key(fact: &clams_source::NwcPaymentFact) -> Option<String> {
    fact.payment_hash.map(|hash| {
        SettlementCorrelation::payment_hash(PaymentHash::from_byte_array(hash)).to_string()
    })
}
