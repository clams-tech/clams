#![doc = r" Shared active-chain selection for retained lifecycle transactions."]
use super::{PreparedTransactionEvidence, TransactionObservationAudit};
use crate::bitcoin::processing::{
    ActiveChainSpendAssertion, ActiveChainSpendError, ActiveChainSpendOutcome,
    ActiveChainSpendRequest, BitcoinSpendIssue, BitcoinSpendLimits, SelectedActiveChainSpends,
    prepare_active_chain_spends,
};

#[doc = r" An explicit selection cannot repair absent confirmation or incomplete evidence."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum ActiveChainSelectionError {
    #[doc = r" Confirmation must be acquired independently of the selection assertion."]
    #[error("active-chain selection requires independent confirmation")]
    Unconfirmed,
    #[doc = r" Every actual input needs a complete candidate set."]
    #[error("active-chain selection requires complete spend evidence ({} inputs incomplete)", .0.len())]
    Incomplete(Vec<BitcoinSpendIssue>),
    #[doc = r" Candidate membership, chain binding or bounds were inconsistent."]
    #[error(transparent)]
    Invalid(#[from] ActiveChainSpendError),
}

pub(super) fn select(
    input: &PreparedTransactionEvidence,
    observation: &TransactionObservationAudit,
    assertion: Option<&ActiveChainSpendAssertion>,
    limits: BitcoinSpendLimits,
) -> Result<Option<Box<SelectedActiveChainSpends>>, ActiveChainSelectionError> {
    let Some(assertion) = assertion else {
        return Ok(None);
    };
    let outcome = prepare_active_chain_spends(
        ActiveChainSpendRequest {
            transaction: &observation.transaction,
            confirmation: observation
                .confirmation
                .ok_or(ActiveChainSelectionError::Unconfirmed)?,
            network: input.scope.network(),
            snapshot: input.scope.snapshot(),
            spends: &input.spends,
            assertion,
        },
        limits,
    )?;
    match outcome {
        ActiveChainSpendOutcome::Selected(value) => Ok(Some(value)),
        ActiveChainSpendOutcome::NeedsReview(issues) => {
            Err(ActiveChainSelectionError::Incomplete(issues))
        }
    }
}
