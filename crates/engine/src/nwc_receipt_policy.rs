#![doc = "Validation and matching of the NWC receipt entries in a connection policy."]

use std::collections::BTreeSet;

use clams_source::{NwcPaymentDirection, NwcPaymentFact, NwcPaymentState, NwcPaymentType};

pub(crate) use clams_source::nwc_receipt_policy::{NwcReceiptPolicyEntry, RoutingFeeTreatment};

const MAX_ENTRIES: usize = 4096;
const MAX_MONEY_MSAT: u64 = clams_source::MAX_MONEY_MSAT;

pub(crate) fn validate_entries(entries: &[NwcReceiptPolicyEntry]) -> Result<(), String> {
    if entries.len() > MAX_ENTRIES {
        return Err("NWC receipt policy entry limit exceeded".to_owned());
    }
    let mut identities = BTreeSet::new();
    for entry in entries {
        validate_entry(entry)?;
        if !identities.insert(entry.transaction_id.as_str()) {
            return Err("duplicate NWC receipt policy identity".to_owned());
        }
    }
    Ok(())
}

pub(crate) fn entry_for<'a>(
    entries: &'a [NwcReceiptPolicyEntry],
    fact: &NwcPaymentFact,
) -> Option<&'a NwcReceiptPolicyEntry> {
    entries.iter().find(|entry| {
        entry.transaction_id == fact.transaction_id && authority_matches_source(entry, fact)
    })
}

pub(crate) fn validate_entry(entry: &NwcReceiptPolicyEntry) -> Result<(), String> {
    if entry.transaction_id.is_empty() {
        return Err("NWC receipt policy source binding is invalid".to_owned());
    }
    if !valid_amounts(entry)
        || !valid_evidence(&entry.evidence)
        || !matches!(
            entry.routing_fee_treatment,
            RoutingFeeTreatment::NotRecipientDebit
        )
    {
        return Err("NWC receipt policy amounts or evidence are invalid".to_owned());
    }
    Ok(())
}

fn valid_amounts(entry: &NwcReceiptPolicyEntry) -> bool {
    entry.gross_msat != 0
        && entry.gross_msat <= MAX_MONEY_MSAT
        && entry.net_msat <= MAX_MONEY_MSAT
        && entry.recipient_liquidity_fee_msat <= MAX_MONEY_MSAT
        && entry
            .net_msat
            .checked_add(entry.recipient_liquidity_fee_msat)
            == Some(entry.gross_msat)
}

fn valid_evidence(evidence: &str) -> bool {
    !evidence.is_empty() && evidence.len() <= 256 && !evidence.chars().any(char::is_control)
}

pub(crate) fn source_is_receipt_candidate(fact: &NwcPaymentFact) -> bool {
    matches!(
        (
            &fact.direction,
            &fact.state,
            &fact.payment_type,
            fact.payment_hash,
            fact.settled_at
                .filter(|value| *value > 0 && i64::try_from(*value).is_ok())
        ),
        (
            NwcPaymentDirection::Incoming,
            NwcPaymentState::Settled,
            NwcPaymentType::Bolt11,
            Some(_),
            Some(_)
        )
    )
}

pub(crate) fn authority_matches_source(
    entry: &NwcReceiptPolicyEntry,
    fact: &NwcPaymentFact,
) -> bool {
    source_is_receipt_candidate(fact) && fact.amount_msat == entry.gross_msat
}

