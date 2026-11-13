#![doc = "Binds policy choices to the exact transaction and targets retained by an accounting issue."]

use crate::issue_detail::{BitcoinOutcome, ConclusionReason, GroupReview, SpendIssue};
use clams_bitcoin::{
    archive::{ArchiveOutPoint, ArchiveOwnershipTarget, ArchivePurposeTarget},
    policy::{OwnershipAssertion, PolicyResolution, PurposeAssertion},
};
use clams_journal::bitcoin::ReviewReason;
use clams_storage_sqlite::api::StorageError;

pub(super) fn bind(
    txid: &str,
    outcome: &BitcoinOutcome,
    resolution: &super::IssueResolution,
) -> Result<PolicyResolution, StorageError> {
    Ok(match resolution {
        super::IssueResolution::Purpose(purpose) => PolicyResolution::Purpose(PurposeAssertion {
            txid: txid.to_owned(),
            target: target(outcome)?,
            purpose: *purpose,
        }),
        super::IssueResolution::Ownership(owned) => {
            let point = match target(outcome)? {
                ArchivePurposeTarget::Input(point) => point,
                ArchivePurposeTarget::Output(vout) => ArchiveOutPoint {
                    txid: txid.to_owned(),
                    vout,
                },
            };
            PolicyResolution::Ownership(OwnershipAssertion {
                target: ArchiveOwnershipTarget::OutPoint(point),
                owned: *owned,
            })
        }
        super::IssueResolution::SpendSet(value) => {
            let mut value = value.clone();
            value.outpoint = spend_target(outcome, &value.outpoint)?;
            PolicyResolution::SpendSet(value)
        }
        super::IssueResolution::ChannelCoverage(value) => PolicyResolution::ChannelCoverage(*value),
        super::IssueResolution::Allocation(value) => PolicyResolution::Allocation(value.clone()),
    })
}

fn target(outcome: &BitcoinOutcome) -> Result<ArchivePurposeTarget, StorageError> {
    let Some(ConclusionReason::Group(GroupReview::Accounting(reason))) = &outcome.typed else {
        return Err(target_error());
    };
    match reason {
        ReviewReason::UnknownInputOwnership { previous_output }
        | ReviewReason::UnknownInputPurpose { previous_output } => {
            Ok(ArchivePurposeTarget::Input(point(*previous_output)))
        }
        ReviewReason::UnknownOutputOwnership { vout }
        | ReviewReason::UnknownOutputPurpose { vout } => Ok(ArchivePurposeTarget::Output(*vout)),
        ReviewReason::ExternalCoInput { .. }
        | ReviewReason::CollaborativeFlowUnsupported
        | ReviewReason::MultipleInputOwners { .. }
        | ReviewReason::OutputsExceedInputs { .. }
        | ReviewReason::OrdinaryFlowLimitExceeded
        | ReviewReason::CoinbaseFlowUnsupported
        | ReviewReason::SpecializedTransaction { .. }
        | ReviewReason::Unconfirmed
        | ReviewReason::MissingOwnedInputAmount { .. } => Err(target_error()),
    }
}

fn spend_target(
    outcome: &BitcoinOutcome,
    requested: &ArchiveOutPoint,
) -> Result<ArchiveOutPoint, StorageError> {
    let requested = format!("{}:{}", requested.txid, requested.vout);
    let retained = outcome
        .spend_issues
        .iter()
        .map(|issue| match issue {
            SpendIssue::MissingInputSet { previous_output }
            | SpendIssue::UnknownCompleteness { previous_output }
            | SpendIssue::MissingCurrentTransaction {
                previous_output, ..
            }
            | SpendIssue::ConflictingSpends {
                previous_output, ..
            } => previous_output,
        })
        .find(|previous| **previous == requested)
        .ok_or_else(target_error)?;
    let retained = retained.parse().map_err(StorageError::corrupt_because(
        "retained spend issue outpoint is invalid",
    ))?;
    Ok(point(retained))
}

fn point(point: bitcoin::OutPoint) -> ArchiveOutPoint {
    ArchiveOutPoint {
        txid: point.txid.to_string(),
        vout: point.vout,
    }
}

fn target_error() -> StorageError {
    StorageError::InvalidInput(
        "issue does not retain a target for this policy choice; use journals issues get".to_owned(),
    )
}
