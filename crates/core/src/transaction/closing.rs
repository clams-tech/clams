#![doc = r" Shared transaction evidence adapter for cooperative channel closes."]
#![doc = r""]
#![doc = r" The adapter joins retained transaction aliases, the exact funding parent,"]
#![doc = r" before delegating once to the established close"]
#![doc = r" preparer. It never constructs accounting plans itself."]

mod closing_bounds;
mod closing_errors;
mod closing_funding;
mod closing_types;
pub use closing_types::*;

use super::{
    PreparedTransactionEvidence, TransactionObservationAudit, TransactionPreparationLimits,
    validation::{
        EvidenceIdentityError, prepared_identities, validate_evidence_identities,
        validate_observation_group,
    },
};
use crate::closing::{ClosingProcessingLimits, ClosingRequest, prepare_channel_close};
use clams_bitcoin::EvidenceRef;
use clams_bitcoin::OwnershipIndex;
use clams_ledger::AssetId;

#[doc = r" Exact source selections common to cooperative and commitment closes."]
#[derive(Clone, Copy)]
pub(super) struct CloseSelection<'a> {
    pub observed: &'a EvidenceRef,
    pub funding_observed: &'a EvidenceRef,
    pub network: bitcoin::Network,
    pub funding_outpoint: bitcoin::OutPoint,
    pub funding_evidence: &'a EvidenceRef,
}

pub(super) struct SelectedCloseEvidence<'a> {
    pub observation: &'a TransactionObservationAudit,
    pub funding: clams_bitcoin::SpentOutputRecord,
    pub ownership: OwnershipIndex,
}

#[doc = r" Reconstructs one bounded cooperative close and delegates exactly once to"]
#[doc = r" [`prepare_channel_close`]. No ordinary transaction route or account rules"]
#[doc = r" are consulted by this adapter."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the typed adapter failure when retained evidence cannot be joined"]
#[doc = r" before close preparation."]
pub fn prepare_closing_transaction(
    input: &PreparedTransactionEvidence,
    application: PreparedClosingApplication<'_>,
    asset: AssetId,
    transaction_limits: TransactionPreparationLimits,
    closing_limits: ClosingProcessingLimits,
) -> Result<PreparedClosingAdapterOutcome, PreparedClosingAdapterFailure> {
    closing_bounds::protocol(application, closing_limits)?;
    let selected = select_evidence(input, selection(application), transaction_limits)?;
    let observation = selected.observation;
    let active_spend = super::active::select(
        input,
        observation,
        application.active_spend,
        closing_limits.spends,
    )?;
    let spends = active_spend
        .as_ref()
        .map_or(&input.spends, |value| value.selected());
    let request = ClosingRequest {
        network: input.scope.network(),
        archive: &input.archive,
        snapshot: input.scope.snapshot(),
        transaction: &observation.transaction,
        funding: &selected.funding,
        observed: &observation.observed,
        confirmation: observation.confirmation,
        protocol: application.protocol,
        parties: application.parties,
        input_purposes: &observation.input_purposes,
        output_purposes: &observation.output_purposes,
        ownership: &selected.ownership,
        spends,
    };
    let closing = prepare_channel_close(request, asset, closing_limits);
    Ok(PreparedClosingAdapterOutcome {
        active_spend,
        closing,
    })
}

const fn selection(application: PreparedClosingApplication<'_>) -> CloseSelection<'_> {
    CloseSelection {
        observed: application.observed,
        funding_observed: application.funding_observed,
        network: application.protocol.network,
        funding_outpoint: application.protocol.funding_outpoint,
        funding_evidence: &application.protocol.evidence[0],
    }
}

pub(super) fn select_evidence<'a>(
    input: &'a PreparedTransactionEvidence,
    application: CloseSelection<'_>,
    transaction_limits: TransactionPreparationLimits,
) -> Result<SelectedCloseEvidence<'a>, PreparedClosingAdapterFailure> {
    let prepared = super::preparation::prepare_indexes(input, transaction_limits)
        .map_err(|error| closing_errors::preparation_error(&error))?;
    validate_identities(input, transaction_limits)?;
    validate_observation_group(
        input,
        &input.observations,
        application.observed,
        input.txid,
        true,
        true,
    )
    .map_err(closing_errors::observation_error)?;
    let observation = selected_observation(&input.observations, application.observed)
        .ok_or(PreparedClosingAdapterFailure::MissingSelectedObservation)?;
    if application.network != input.scope.network() {
        return Err(PreparedClosingAdapterFailure::BindingMismatch(
            "protocol network",
        ));
    }
    if *application.funding_evidence != *application.funding_observed {
        return Err(PreparedClosingAdapterFailure::BindingMismatch(
            "protocol funding evidence",
        ));
    }
    let funding = closing_funding::select(input, application)?;
    Ok(SelectedCloseEvidence {
        observation,
        funding,
        ownership: prepared.ownership,
    })
}

pub(super) fn validate_identities(
    input: &PreparedTransactionEvidence,
    limits: TransactionPreparationLimits,
) -> Result<(), PreparedClosingAdapterFailure> {
    let identities = prepared_identities(input);
    validate_evidence_identities(identities, limits.processing.bitcoin.max_evidence_refs())
        .map_err(|error| identity_failure(&error))
}

#[doc = r" Both unusable-identity outcomes reject the retained closing evidence as one binding."]
fn identity_failure(error: &EvidenceIdentityError) -> PreparedClosingAdapterFailure {
    match error {
        EvidenceIdentityError::LimitExceeded | EvidenceIdentityError::Reused(_) => {
            PreparedClosingAdapterFailure::BindingMismatch("evidence identity")
        }
    }
}

fn selected_observation<'a>(
    observations: &'a [TransactionObservationAudit],
    selected: &EvidenceRef,
) -> Option<&'a TransactionObservationAudit> {
    let mut matches = observations
        .iter()
        .filter(|item| item.observed == *selected);
    let first = matches.next()?;
    if matches.next().is_some() {
        None
    } else {
        Some(first)
    }
}
