#![doc = r" Typed failures for early close-adapter rejection."]

use super::super::{TransactionPreparationError, validation::FundingObservationAgreement};
use super::PreparedClosingAdapterFailure;

pub(super) const fn observation_error(
    error: FundingObservationAgreement,
) -> PreparedClosingAdapterFailure {
    match error {
        FundingObservationAgreement::Empty => {
            PreparedClosingAdapterFailure::ObservationMismatch("empty observation group")
        }
        FundingObservationAgreement::UnmappedSource => {
            PreparedClosingAdapterFailure::ObservationMismatch("unmapped observation source")
        }
        FundingObservationAgreement::DifferentTransaction => {
            PreparedClosingAdapterFailure::ObservationMismatch("transaction identity")
        }
        FundingObservationAgreement::DifferentTransactionBytes => {
            PreparedClosingAdapterFailure::ObservationMismatch("transaction bytes")
        }
        FundingObservationAgreement::ConflictingConfirmation => {
            PreparedClosingAdapterFailure::ObservationMismatch("confirmation")
        }
        FundingObservationAgreement::ConflictingInputPurpose => {
            PreparedClosingAdapterFailure::ObservationMismatch("input purpose")
        }
        FundingObservationAgreement::ConflictingOutputPurpose => {
            PreparedClosingAdapterFailure::ObservationMismatch("output purpose")
        }
        FundingObservationAgreement::ReusedEvidence => {
            PreparedClosingAdapterFailure::ObservationMismatch("reused evidence")
        }
        FundingObservationAgreement::AmbiguousSelected => {
            PreparedClosingAdapterFailure::AmbiguousSelectedObservation
        }
    }
}

pub(super) const fn preparation_error(
    error: &TransactionPreparationError,
) -> PreparedClosingAdapterFailure {
    match error {
        TransactionPreparationError::LimitExceeded(name) => {
            PreparedClosingAdapterFailure::TransactionPreparation(name)
        }
        TransactionPreparationError::Ownership(_) => {
            PreparedClosingAdapterFailure::TransactionPreparation("ownership")
        }
        TransactionPreparationError::Inventory(_) => {
            PreparedClosingAdapterFailure::TransactionPreparation("previous inventory")
        }
    }
}
