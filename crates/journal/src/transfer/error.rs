#![doc = "Errors from validating source transfer endpoints and movements."]

use thiserror::Error;

#[doc = r" Unsupported, contradictory, or incomplete managed transfer facts."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum ManagedTransferError {
    #[doc = r" A source identity, revision, timestamp, amount, or bound is invalid."]
    #[error("invalid or excessive managed transfer endpoint facts")]
    InvalidEndpoint,
    #[doc = r" A retained endpoint field could not be parsed or decoded."]
    #[error("could not parse managed transfer {field}: {reason}")]
    Unparsable {
        #[doc = r" Field that failed to parse."]
        field: &'static str,
        #[doc = r" Rendered parser failure."]
        reason: String,
    },
    #[doc = r" Exact principal arithmetic failed."]
    #[error(transparent)]
    Amount(#[from] clams_ledger::AmountError),
    #[doc = r" Lightning source facts are invalid or incomplete."]
    #[error(transparent)]
    LightningFacts(#[from] crate::lightning::LightningFactsError),
    #[doc = r" Lightning source planning failed."]
    #[error(transparent)]
    LightningPlan(#[from] crate::lightning::LightningPlanError),
    #[doc = r" A typed ledger identifier is invalid."]
    #[error(transparent)]
    Id(#[from] clams_ledger::IdError),
    #[doc = r" Managed event planning rejected the source facts."]
    #[error(transparent)]
    Managed(#[from] crate::managed::ManagedError),
}
impl ManagedTransferError {
    pub(super) fn unparsable(field: &'static str, error: &impl std::fmt::Display) -> Self {
        Self::Unparsable {
            field,
            reason: error.to_string(),
        }
    }
}
