#![doc = r" Shared bounded preparation for a retained channel-funding application."]
#![doc = r""]
#![doc = r" The application supplies economic and protocol facts; the transaction"]
#![doc = r" archive supplies the transaction, ownership, previous transactions, purpose"]
#![doc = r" observations, confirmation and spend evidence. This adapter joins those"]
#![doc = r" authorities once and delegates economic validation to the existing funding"]
#![doc = r" preparation function."]

use super::{
    PreparedTransactionEvidence, TransactionPreparationError, TransactionPreparationLimits,
    validation::{
        EvidenceIdentityError, FundingObservationAgreement, prepared_identities,
        validate_evidence_identities, validate_funding_observations,
    },
};
use crate::funding::{
    FundingChannelBinding, FundingFeeBinding, FundingPreparationDisposition,
    FundingProcessingLimits, FundingRequest,
};
use clams_bitcoin::{EvidenceRef, funding::FundingObservation};
use clams_ledger::AssetId;

#[doc = r" Borrowed funding facts selected by a durable application record."]
#[derive(Debug, Clone, Copy)]
pub struct PreparedFundingApplication<'a> {
    #[doc = r" Exact retained transaction observation that supplies the raw bytes."]
    pub observed: &'a EvidenceRef,
    #[doc = r" Explicit protocol establishment observations."]
    pub protocol: &'a [FundingObservation],
    #[doc = r" One complete binding for every funding output."]
    pub channels: &'a [FundingChannelBinding],
    #[doc = r" Explicit active-chain candidate selection."]
    pub active_spend: Option<&'a crate::bitcoin::processing::ActiveChainSpendAssertion>,
    #[doc = r" Explicit fee allocations for the whole transaction."]
    pub fees: &'a [FundingFeeBinding],
}

#[doc = r" Failure before funding preparation runs."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum PreparedFundingApplicationError {
    #[doc = r" The application selected no retained transaction observation."]
    #[error("selected funding transaction observation is missing")]
    MissingSelectedObservation,
    #[doc = r" More than one retained observation has the selected immutable identity."]
    #[error("selected funding transaction observation is ambiguous")]
    AmbiguousSelectedObservation,
    #[doc = r" Every submitted observation was not in agreement, so no selected alias"]
    #[doc = r" can safely authorize the funding request."]
    #[error("funding transaction observations disagree: {0}")]
    ObservationMismatch(&'static str),
    #[doc = r" Shared transaction index construction exceeded its configured bounds or"]
    #[doc = r" rejected contradictory ownership/previous-transaction evidence."]
    #[error(transparent)]
    TransactionPreparation(#[from] TransactionPreparationError),
}

#[doc = r" Reconstructs one bounded funding preparation from the shared transaction"]
#[doc = r" archive and one exact borrowed application."]
#[doc = r""]
#[doc = r" All current transaction observations are checked before the selected alias"]
#[doc = r" is used. Ownership and previous-transaction indexes come from the same"]
#[doc = r" helper as ordinary preparation. On success, the existing funding preparer"]
#[doc = r" is called exactly once; funding reviews and failures remain in its returned"]
#[doc = r" [`FundingPreparationDisposition`]."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns a typed adapter error when retained transaction preparation or"]
#[doc = r" cross-role evidence identity validation fails before funding preparation."]
pub fn prepare_funding_transaction(
    input: &PreparedTransactionEvidence,
    application: PreparedFundingApplication<'_>,
    asset: AssetId,
    transaction_limits: TransactionPreparationLimits,
    funding_limits: FundingProcessingLimits,
) -> Result<FundingPreparationDisposition, PreparedFundingApplicationError> {
    let prepared = super::preparation::prepare_indexes(input, transaction_limits)?;
    let identities = prepared_identities(input);
    validate_evidence_identities(
        identities,
        transaction_limits.processing.bitcoin.max_evidence_refs(),
    )
    .map_err(|error| identity_error(&error))?;
    validate_funding_observations(input, application.observed).map_err(observation_error)?;
    let observation = input
        .observations
        .iter()
        .find(|observation| observation.observed == *application.observed)
        .ok_or(PreparedFundingApplicationError::MissingSelectedObservation)?;

    Ok(crate::funding::prepare_channel_funding(
        FundingRequest {
            network: input.scope.network(),
            snapshot: input.scope.snapshot(),
            transaction: &observation.transaction,
            observed: &observation.observed,
            confirmation: observation.confirmation,
            input_purposes: &observation.input_purposes,
            output_purposes: &observation.output_purposes,
            protocol: application.protocol,
            active_spend: application.active_spend,
            channels: application.channels,
            fees: application.fees,
            ownership: &prepared.ownership,
            prevouts: &prepared.previous,
            spends: &input.spends,
        },
        asset,
        funding_limits,
    ))
}

const fn identity_error(error: &EvidenceIdentityError) -> PreparedFundingApplicationError {
    match error {
        EvidenceIdentityError::LimitExceeded => {
            PreparedFundingApplicationError::TransactionPreparation(
                TransactionPreparationError::LimitExceeded("evidence refs"),
            )
        }
        EvidenceIdentityError::Reused(_) => PreparedFundingApplicationError::ObservationMismatch(
            "an immutable evidence identity was reused",
        ),
    }
}

const fn observation_error(error: FundingObservationAgreement) -> PreparedFundingApplicationError {
    match error {
        FundingObservationAgreement::Empty => {
            PreparedFundingApplicationError::MissingSelectedObservation
        }
        FundingObservationAgreement::AmbiguousSelected => {
            PreparedFundingApplicationError::AmbiguousSelectedObservation
        }
        FundingObservationAgreement::UnmappedSource => {
            PreparedFundingApplicationError::ObservationMismatch(
                "an observation source is outside the transaction scope",
            )
        }
        FundingObservationAgreement::DifferentTransaction => {
            PreparedFundingApplicationError::ObservationMismatch(
                "an observation names a different transaction",
            )
        }
        FundingObservationAgreement::DifferentTransactionBytes => {
            PreparedFundingApplicationError::ObservationMismatch(
                "observations have different transaction bytes",
            )
        }
        FundingObservationAgreement::ConflictingConfirmation => {
            PreparedFundingApplicationError::ObservationMismatch(
                "observations disagree on confirmation",
            )
        }
        FundingObservationAgreement::ConflictingInputPurpose => {
            PreparedFundingApplicationError::ObservationMismatch(
                "observations disagree on input purposes",
            )
        }
        FundingObservationAgreement::ConflictingOutputPurpose => {
            PreparedFundingApplicationError::ObservationMismatch(
                "observations disagree on output purposes",
            )
        }
        FundingObservationAgreement::ReusedEvidence => {
            PreparedFundingApplicationError::ObservationMismatch(
                "an observation evidence identity was reused",
            )
        }
    }
}
