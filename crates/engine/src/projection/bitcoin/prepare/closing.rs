#![doc = r" Conversion of retained closing applications into the shared close adapter."]
#![doc = r""]
#![doc = r" This module joins the durable application with the ordinary transaction"]
#![doc = r" evidence prepared by the index. Accounting remains in `clams-core`."]

use super::super::{BitcoinArchiveOptions, records};
use super::{evidence, outpoint, party_scope, prepare_evidence};
use crate::projection::process_bitcoin::EvidenceGroup;
use clams_bitcoin::EvidenceRef;
use clams_bitcoin::archive::{
    ArchiveEvidence, ClosingApplicationInput, ClosingProtocolTermsInput, ClosingSideInput,
};
use clams_bitcoin::closing::{CloseProtocol, CloseSide, CooperativeCloseEvidence};
use clams_core::transaction::{
    PreparedClosingAdapterOutcome, PreparedClosingApplication, prepare_closing_transaction,
};

#[doc = r" Prepares exactly one retained close application and delegates once to core."]
pub(crate) fn prepare_with_application(
    group: &EvidenceGroup,
    txid: &str,
    options: &BitcoinArchiveOptions,
) -> Result<PreparedClosingAdapterOutcome, String> {
    let applications = group
        .records
        .iter()
        .filter_map(records::closing_application)
        .filter(|value| records::targets_txid(&value.txid, txid))
        .collect::<Vec<_>>();
    let [application] = applications.as_slice() else {
        return Err("closing application count is not exactly one".into());
    };
    if !records::targets_txid(&application.txid, txid) {
        return Err("closing application transaction identity differs from group".into());
    }
    let input = prepare_evidence(group, txid, options, true)
        .map_err(|error| format!("closing evidence preparation failed: {error}"))?;
    let protocol = protocol(application)
        .map_err(|error| format!("closing protocol conversion failed: {error}"))?;
    let parties = [
        party_binding(&application.parties[0])
            .map_err(|error| format!("closing party conversion failed: {error}"))?,
        party_binding(&application.parties[1])
            .map_err(|error| format!("closing party conversion failed: {error}"))?,
    ];
    let observed = evidence(&application.observed_transaction)
        .map_err(|error| format!("selected closing observation is malformed: {error}"))?;
    let funding_observed = evidence(&application.funding_transaction)
        .map_err(|error| format!("selected funding observation is malformed: {error}"))?;
    let active_spend = super::active::selection(application.active_spend.as_deref())?;
    prepare_closing_transaction(
        &input,
        PreparedClosingApplication {
            active_spend: active_spend.as_ref(),
            observed: &observed,
            funding_observed: &funding_observed,
            protocol: &protocol,
            parties: &parties,
        },
        options.asset,
        options.preparation,
        clams_core::closing::ClosingProcessingLimits::default(),
    )
    .map_err(|error| format!("retained closing adapter failed: {error}"))
}

fn protocol(application: &ClosingApplicationInput) -> Result<CooperativeCloseEvidence, String> {
    Ok(CooperativeCloseEvidence {
        network: application.protocol.network,
        funding_outpoint: outpoint(&application.protocol.funding_outpoint)
            .map_err(|error| format!("funding outpoint binding mismatch: {error}"))?,
        funding_keys: application.protocol.funding_keys,
        final_balances_msat: application.protocol.final_balances_msat,
        scripts: application.protocol.scripts.clone(),
        fee_sat: application.protocol.fee_sat,
        protocol: protocol_terms(&application.protocol.protocol),
        shutdown_anysegwit: application.protocol.shutdown_anysegwit,
        settled: application.protocol.settled,
        evidence: [
            protocol_evidence(&application.protocol.evidence[0])?,
            protocol_evidence(&application.protocol.evidence[1])?,
            protocol_evidence(&application.protocol.evidence[2])?,
        ],
    })
}

fn protocol_evidence(value: &ArchiveEvidence) -> Result<EvidenceRef, String> {
    evidence(value).map_err(|error| format!("protocol evidence binding mismatch: {error}"))
}

fn protocol_terms(value: &ClosingProtocolTermsInput) -> CloseProtocol {
    match value {
        ClosingProtocolTermsInput::Legacy {
            funder,
            dust_limits_sat,
        } => CloseProtocol::Legacy {
            funder: side(*funder),
            dust_limits_sat: *dust_limits_sat,
        },
        ClosingProtocolTermsInput::Simple { closer } => CloseProtocol::Simple {
            closer: side(*closer),
        },
    }
}

const fn side(value: ClosingSideInput) -> CloseSide {
    match value {
        ClosingSideInput::First => CloseSide::First,
        ClosingSideInput::Second => CloseSide::Second,
    }
}

pub(super) fn party_binding(
    input: &clams_bitcoin::archive::FundingPartyBindingInput,
) -> Result<clams_core::funding::FundingPartyBinding, String> {
    Ok(clams_core::funding::FundingPartyBinding {
        funding_key: input.funding_key,
        party: party_scope(&input.party),
        evidence: evidence(&input.evidence)
            .map_err(|error| format!("party evidence binding mismatch: {error}"))?,
    })
}
