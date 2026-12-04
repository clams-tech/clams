#![doc = r" Post-serde funding transport bounds and conflict checks."]

use super::{
    ArchiveEvidence, ArchiveOutPoint, FundingApplicationInput, FundingChannelBindingInput,
    FundingTermsInput,
};
use clams_source::OriginalPayload;
use std::collections::BTreeMap;
use std::str::FromStr;
mod application;
mod lifecycle;
pub use application::validate_funding_application;

#[doc = r" Post-serde bounds for one funding application."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy)]
pub struct FundingApplicationLimits {
    #[doc = r" Maximum count across typed items and native bindings."]
    pub max_items: usize,
    #[doc = r" Maximum size of each retained payload."]
    pub max_payload_bytes: usize,
    #[doc = r" Maximum checked aggregate nested payload size."]
    pub max_nested_bytes: usize,
}

impl FundingApplicationLimits {
    #[doc = r" Constructs explicit funding application validation limits."]
    #[must_use]
    pub const fn new(max_items: usize, max_payload_bytes: usize, max_nested_bytes: usize) -> Self {
        Self {
            max_items,
            max_payload_bytes,
            max_nested_bytes,
        }
    }
}

impl Default for FundingApplicationLimits {
    fn default() -> Self {
        Self::new(4_096, 4 * 1024 * 1024, 4 * 1024 * 1024)
    }
}

#[doc = r" Semantic failure found after a funding application decoded successfully."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FundingApplicationError {
    #[doc = r" A bounded collection or payload aggregate exceeded policy."]
    #[error("funding application bound exceeded: {0}")]
    Bound(&'static str),
    #[doc = r" A required identity or text field is malformed."]
    #[error("funding application identity is invalid: {0}")]
    Identity(&'static str),
    #[doc = r" A transaction hash field did not parse."]
    #[error("funding application {name} hash is invalid: {source}")]
    Hash {
        #[doc = r" The malformed field."]
        name: &'static str,
        #[doc = r" The parse failure."]
        #[source]
        source: bitcoin::hashes::hex::HexToArrayError,
    },
    #[doc = r" The active-chain selection was rejected."]
    #[error("funding application active-chain selection is invalid: {0}")]
    ActiveSpend(#[source] super::ClosingApplicationError),
    #[doc = r" A repeated identity carries contradictory facts."]
    #[error("funding application identity conflict: {0}")]
    Conflict(&'static str),
}

impl FundingApplicationError {
    #[doc = r" Builds a `map_err` constructor for a hash field which failed to parse."]
    pub(super) const fn hash(
        name: &'static str,
    ) -> impl FnOnce(bitcoin::hashes::hex::HexToArrayError) -> Self {
        move |source| Self::Hash { name, source }
    }
}

fn validate_terms(value: &FundingTermsInput) -> Result<(), FundingApplicationError> {
    match value {
        FundingTermsInput::V1 { .. } => Ok(()),
        FundingTermsInput::V2 { contributions }
            if contributions[0].funding_key != contributions[1].funding_key =>
        {
            Ok(())
        }
        FundingTermsInput::V2 { .. } => {
            Err(FundingApplicationError::Conflict("funding contributions"))
        }
    }
}

fn check_payload_budget(
    value: &OriginalPayload,
    limits: FundingApplicationLimits,
    nested: &mut usize,
) -> Result<(), FundingApplicationError> {
    if value.bytes.len() > limits.max_payload_bytes {
        return Err(FundingApplicationError::Bound("payload bytes"));
    }
    *nested = nested
        .checked_add(value.bytes.len())
        .ok_or(FundingApplicationError::Bound("nested bytes"))?;
    if *nested > limits.max_nested_bytes {
        return Err(FundingApplicationError::Bound("nested bytes"));
    }
    Ok(())
}

fn check_evidence<'a>(
    evidence: &ArchiveEvidence,
    support: &mut BTreeMap<ArchiveEvidence, &'a OriginalPayload>,
    payload: Option<&'a OriginalPayload>,
) -> Result<(), FundingApplicationError> {
    check_text(&evidence.source, "evidence source")?;
    check_text(&evidence.record, "evidence record")?;
    if let Some(payload) = payload
        && let Some(previous) = support.insert(evidence.clone(), payload)
        && previous != payload
    {
        return Err(FundingApplicationError::Conflict("support evidence"));
    }
    Ok(())
}

fn check_structural_count(
    value: &FundingApplicationInput,
    limits: FundingApplicationLimits,
) -> Result<(), FundingApplicationError> {
    let mut count = value
        .protocol
        .len()
        .checked_add(value.channels.len())
        .and_then(|count| count.checked_add(value.fees.len()))
        .and_then(|count| count.checked_add(value.claims.len()))
        .and_then(|count| count.checked_add(usize::from(value.active_spend.is_some())))
        .ok_or(FundingApplicationError::Bound("items"))?;
    for protocol in &value.protocol {
        count = count
            .checked_add(usize::from(protocol.terms.is_some()))
            .ok_or(FundingApplicationError::Bound("items"))?;
    }
    for _ in &value.channels {
        count = count
            .checked_add(2)
            .ok_or(FundingApplicationError::Bound("items"))?;
    }
    if count > limits.max_items {
        return Err(FundingApplicationError::Bound("items"));
    }
    Ok(())
}

fn channel_facts_equal(
    left: &FundingChannelBindingInput,
    right: &FundingChannelBindingInput,
) -> bool {
    left.parties
        .iter()
        .zip(right.parties.iter())
        .all(|(left, right)| left.funding_key == right.funding_key && left.party == right.party)
        && left.push_treatment == right.push_treatment
}

fn check_identity(value: &ArchiveEvidence) -> Result<(), FundingApplicationError> {
    check_text(&value.source, "evidence source")?;
    check_text(&value.record, "evidence record")
}

fn check_text(value: &str, name: &'static str) -> Result<(), FundingApplicationError> {
    if value.is_empty() || value.len() > 1024 || value.chars().any(char::is_control) {
        return Err(FundingApplicationError::Identity(name));
    }
    Ok(())
}

fn check_outpoint(value: &ArchiveOutPoint) -> Result<(), FundingApplicationError> {
    bitcoin::Txid::from_str(&value.txid)
        .map_err(FundingApplicationError::hash("outpoint transaction"))?;
    Ok(())
}

fn outpoint_key(value: &ArchiveOutPoint) -> String {
    format!("{}:{}", value.txid, value.vout)
}

