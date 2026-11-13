#![doc = r" Post-serde funding application checks organized by admission and binding authority."]

use super::super::FundingProtocolInput;
use super::{
    ArchiveEvidence, FundingApplicationError, FundingApplicationInput, FundingApplicationLimits,
    FundingChannelBindingInput, FundingTermsInput, channel_facts_equal, check_evidence,
    check_identity, check_outpoint, check_payload_budget, check_structural_count, check_text,
    lifecycle, outpoint_key, validate_terms,
};
use clams_source::OriginalPayload;
use std::collections::BTreeMap;
use std::str::FromStr;

#[doc = r" Validates bounded transport facts before index expansion or native decoding."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a semantic transport error when an identity, payload, selector, or"]
#[doc = r" checked collection bound is invalid."]
pub fn validate_funding_application<'a>(
    value: &'a FundingApplicationInput,
    limits: FundingApplicationLimits,
) -> Result<(), FundingApplicationError> {
    validate_funding_preflight(value, limits)?;
    let mut support = BTreeMap::<ArchiveEvidence, &'a OriginalPayload>::new();
    check_evidence(&value.evidence, &mut support, Some(&value.original))?;
    check_identity(&value.observed_transaction)?;
    check_text(&value.txid, "transaction identity")?;
    bitcoin::Txid::from_str(&value.txid)
        .map_err(FundingApplicationError::hash("transaction identity"))?;
    validate_protocol_observations(&value.protocol, &mut support)?;
    validate_channel_bindings(&value.channels, &mut support)?;
    for fee in &value.fees {
        check_evidence(&fee.evidence, &mut support, None)?;
    }
    Ok(())
}

fn validate_funding_preflight(
    value: &FundingApplicationInput,
    limits: FundingApplicationLimits,
) -> Result<(), FundingApplicationError> {
    if limits.max_items == 0 || limits.max_payload_bytes == 0 || limits.max_nested_bytes == 0 {
        return Err(FundingApplicationError::Bound("zero limit"));
    }
    check_structural_count(value, limits)?;
    let mut nested = 0;
    check_payload_budget(&value.original, limits, &mut nested)?;
    lifecycle::validate(value, limits, &mut nested)?;
    Ok(())
}

fn validate_protocol_observations<'a>(
    protocol: &'a [FundingProtocolInput],
    support: &mut BTreeMap<ArchiveEvidence, &'a OriginalPayload>,
) -> Result<(), FundingApplicationError> {
    let mut protocol_facts: Vec<ProtocolFact<'a>> = Vec::new();
    for observation in protocol {
        check_evidence(&observation.evidence, support, None)?;
        check_outpoint(&observation.outpoint)?;
        let fact = (
            outpoint_key(&observation.outpoint),
            observation.funding_keys,
            observation.terms.as_ref(),
        );
        if let Some(previous) = protocol_facts.iter().find(|previous| previous.0 == fact.0) {
            if previous.1 != fact.1 || previous.2 != fact.2 {
                return Err(FundingApplicationError::Conflict("protocol outpoint"));
            }
        } else {
            protocol_facts.push(fact);
        }
        if let Some(terms) = &observation.terms {
            validate_terms(terms)?;
        }
    }
    Ok(())
}

fn validate_channel_bindings<'a>(
    channels: &'a [FundingChannelBindingInput],
    support: &mut BTreeMap<ArchiveEvidence, &'a OriginalPayload>,
) -> Result<(), FundingApplicationError> {
    let mut seen_channels: Vec<(String, &'a FundingChannelBindingInput)> = Vec::new();
    for channel in channels {
        check_outpoint(&channel.outpoint)?;
        let channel_key = outpoint_key(&channel.outpoint);
        if let Some(previous) = seen_channels
            .iter()
            .find(|previous| previous.0 == channel_key)
        {
            if !channel_facts_equal(previous.1, channel) {
                return Err(FundingApplicationError::Conflict("channel outpoint"));
            }
        } else {
            seen_channels.push((channel_key.clone(), channel));
        }
        check_evidence(&channel.policy_evidence, support, None)?;
        for party in &channel.parties {
            check_evidence(&party.evidence, support, None)?;
        }
    }
    Ok(())
}

type ProtocolFact<'a> = (
    String,
    Option<[bitcoin::secp256k1::PublicKey; 2]>,
    Option<&'a FundingTermsInput>,
);
