#![doc = "Validation of the Bitcoin policy's closing section: support records and payload size bounds."]

use clams_bitcoin::archive::{
    ArchiveEvidence, ClosingApplicationInput, ClosingApplicationLimits,
    validate_closing_application,
};
use clams_bitcoin::policy::ClosingPolicy;
use clams_source::OriginalPayload;
use std::collections::BTreeSet;

const SUPPORT_PREFIX: &str = "closing-support:";
const MAX_RECORDS: usize = 4;
const MAX_PAYLOAD_BYTES: usize = 512 * 1024;

pub(super) fn validate(provider: &str, closing: Option<&ClosingPolicy>) -> Result<(), String> {
    let Some(closing) = closing else {
        return Ok(());
    };
    let application = &closing.application;
    validate_closing_application(application, ClosingApplicationLimits::default())
        .map_err(|error| format!("Bitcoin policy closing is invalid: {error}"))?;
    validate_application_sources(provider, application)?;
    validate_support(provider, closing)
}

fn validate_application_sources(
    source: &str,
    application: &ClosingApplicationInput,
) -> Result<(), String> {
    if [
        &application.observed_transaction,
        &application.funding_transaction,
    ]
    .into_iter()
    .any(|identity| identity.source == source)
    {
        return Err(
            "Bitcoin policy closing transactions must be named by their archive evidence, not by the policy source"
                .to_owned(),
        );
    }
    Ok(())
}

fn required_support(
    source: &str,
    application: &ClosingApplicationInput,
) -> Result<BTreeSet<ArchiveEvidence>, String> {
    let mut references = BTreeSet::new();
    for identity in application
        .protocol
        .evidence
        .iter()
        .skip(1)
        .chain(application.parties.iter().map(|party| &party.evidence))
    {
        if identity.source == source && !valid_name(&identity.record, SUPPORT_PREFIX) {
            return Err(format!(
                "Bitcoin policy closing evidence `{}` must be named `{SUPPORT_PREFIX}<name>`",
                identity.record
            ));
        }
        references.insert(identity.clone());
    }
    Ok(references)
}

fn validate_support(source: &str, closing: &ClosingPolicy) -> Result<(), String> {
    if closing.support.len() > MAX_RECORDS {
        return Err(format!(
            "Bitcoin policy closing has more than {MAX_RECORDS} support records"
        ));
    }
    let references = required_support(source, &closing.application)?;
    let mut seen = BTreeSet::new();
    let mut total_bytes = 0_usize;
    for item in &closing.support {
        if item.evidence.source != source
            || !valid_name(&item.evidence.record, SUPPORT_PREFIX)
            || !seen.insert(item.evidence.clone())
            || !references.contains(&item.evidence)
        {
            return Err(format!(
                "Bitcoin policy closing support `{}` is not a unique record the application references",
                item.evidence.record
            ));
        }
        add_payload(&item.payload, &mut total_bytes)?;
    }
    if references
        .iter()
        .any(|reference| reference.source == source && !seen.contains(reference))
    {
        return Err(
            "Bitcoin policy closing references a support record that the policy does not supply"
                .to_owned(),
        );
    }
    Ok(())
}

fn add_payload(payload: &OriginalPayload, total_bytes: &mut usize) -> Result<(), String> {
    *total_bytes = total_bytes
        .checked_add(payload.bytes.len())
        .filter(|total| *total <= MAX_PAYLOAD_BYTES)
        .ok_or_else(|| {
            format!("Bitcoin policy closing payloads exceed {MAX_PAYLOAD_BYTES} bytes")
        })?;
    Ok(())
}

fn valid_name(record: &str, prefix: &str) -> bool {
    record.strip_prefix(prefix).is_some_and(|name| {
        !name.is_empty()
            && name.len() <= 96
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    })
}
