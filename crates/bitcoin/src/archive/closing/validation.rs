#![doc = r" Bounded and identity-safe validation for retained close applications."]

use super::{
    ClosingApplicationError, ClosingApplicationInput, ClosingApplicationLimits,
    ClosingProtocolInput,
};
use clams_source::OriginalPayload;
use std::str::FromStr;

#[doc = r" Validates a decoded close application before index expansion or native decode."]
#[doc = r""]
#[doc = r" Raw transaction and channel bytes live in sibling archive records. This pass"]
#[doc = r" checks only the typed application's bounded payloads and immutable identities."]
#[doc = r" A successful result establishes transport safety, not close authenticity."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a typed error for invalid identities, payload metadata, selector"]
#[doc = r" bindings, repeated contradictory facts, or configured bounds."]
pub fn validate_closing_application(
    value: &ClosingApplicationInput,
    limits: ClosingApplicationLimits,
) -> Result<(), ClosingApplicationError> {
    check_limits(limits)?;
    check_evidence_identities(value)?;
    let mut nested = 0;
    let mut count = 0;
    count_items(&mut count, 1, limits)?;
    check_payload_budget(&value.original, limits, &mut nested)?;
    if let Some(selection) = &value.active_spend {
        count_items(&mut count, 1, limits)?;
        check_payload_budget(&selection.payload, limits, &mut nested)?;
        super::super::active_spend::active_spend(selection, &value.txid)?;
    }
    check_txid(&value.txid, "transaction identity")?;
    preflight_protocol(
        &value.protocol,
        &value.funding_transaction,
        limits,
        &mut nested,
    )?;
    count_items(&mut count, 2, limits)?;
    for party in &value.parties {
        check_text(&party.evidence.source, "party evidence source")?;
        check_text(&party.evidence.record, "party evidence record")?;
    }
    Ok(())
}

fn check_limits(limits: ClosingApplicationLimits) -> Result<(), ClosingApplicationError> {
    if limits.max_items == 0
        || limits.max_payload_bytes == 0
        || limits.max_nested_bytes == 0
        || limits.max_script_bytes == 0
    {
        return Err(ClosingApplicationError::Bound("zero limit"));
    }
    Ok(())
}

#[doc = r" Checks evidence identities and that closing and funding evidence differ."]
fn check_evidence_identities(
    value: &ClosingApplicationInput,
) -> Result<(), ClosingApplicationError> {
    check_text(&value.evidence.source, "evidence source")?;
    check_text(&value.evidence.record, "evidence record")?;
    check_text(&value.observed_transaction.source, "observed source")?;
    check_text(&value.observed_transaction.record, "observed record")?;
    check_text(&value.funding_transaction.source, "funding source")?;
    check_text(&value.funding_transaction.record, "funding record")?;
    if value.observed_transaction == value.funding_transaction {
        return Err(ClosingApplicationError::Conflict(
            "closing and funding evidence",
        ));
    }
    Ok(())
}

fn preflight_protocol(
    value: &ClosingProtocolInput,
    funding: &super::ArchiveEvidence,
    limits: ClosingApplicationLimits,
    nested: &mut usize,
) -> Result<(), ClosingApplicationError> {
    check_outpoint(&value.funding_outpoint)?;
    if value.funding_keys[0] == value.funding_keys[1] {
        return Err(ClosingApplicationError::Conflict("funding keys"));
    }
    for item in &value.evidence {
        check_text(&item.source, "protocol evidence source")?;
        check_text(&item.record, "protocol evidence record")?;
    }
    if value.evidence[0] == value.evidence[1]
        || value.evidence[0] == value.evidence[2]
        || value.evidence[1] == value.evidence[2]
    {
        return Err(ClosingApplicationError::Conflict("protocol evidence"));
    }
    if value.evidence[0] != *funding {
        return Err(ClosingApplicationError::Conflict("funding evidence"));
    }
    for script in &value.scripts {
        let bytes = script.as_bytes().len();
        if bytes > limits.max_script_bytes {
            return Err(ClosingApplicationError::Bound("script bytes"));
        }
        *nested = nested
            .checked_add(bytes)
            .ok_or(ClosingApplicationError::Bound("nested bytes"))?;
        if *nested > limits.max_nested_bytes {
            return Err(ClosingApplicationError::Bound("nested bytes"));
        }
    }
    Ok(())
}

pub(in crate::archive) fn check_payload_budget(
    value: &OriginalPayload,
    limits: ClosingApplicationLimits,
    nested: &mut usize,
) -> Result<(), ClosingApplicationError> {
    if value.bytes.len() > limits.max_payload_bytes {
        return Err(ClosingApplicationError::Bound("payload bytes"));
    }
    *nested = nested
        .checked_add(value.bytes.len())
        .ok_or(ClosingApplicationError::Bound("nested bytes"))?;
    if *nested > limits.max_nested_bytes {
        return Err(ClosingApplicationError::Bound("nested bytes"));
    }
    Ok(())
}

pub(in crate::archive) fn check_text(
    value: &str,
    name: &'static str,
) -> Result<(), ClosingApplicationError> {
    if value.is_empty() || value.len() > 1_024 || value.chars().any(char::is_control) {
        return Err(ClosingApplicationError::Identity(name));
    }
    Ok(())
}

pub(in crate::archive) fn check_txid(
    value: &str,
    name: &'static str,
) -> Result<(), ClosingApplicationError> {
    bitcoin::Txid::from_str(value).map_err(ClosingApplicationError::hash(name))?;
    Ok(())
}

pub(in crate::archive) fn check_outpoint(
    value: &super::ArchiveOutPoint,
) -> Result<(), ClosingApplicationError> {
    check_txid(&value.txid, "funding outpoint transaction")
}

pub(in crate::archive) fn count_items(
    count: &mut usize,
    additional: usize,
    limits: ClosingApplicationLimits,
) -> Result<(), ClosingApplicationError> {
    *count = count
        .checked_add(additional)
        .ok_or(ClosingApplicationError::Bound("items"))?;
    if *count > limits.max_items {
        return Err(ClosingApplicationError::Bound("items"));
    }
    Ok(())
}
