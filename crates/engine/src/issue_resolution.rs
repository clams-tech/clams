#![doc = "Identifies and applies policy remedies for retained Bitcoin accounting unknowns."]

use crate::{
    Engine, EngineRead,
    issue_detail::{ConclusionReason, GroupReview, IssueDetail, RoutingReview},
};
pub use clams_bitcoin::archive::ArchivePurpose;
use clams_bitcoin::policy::{Allocation, SpendSetAssertion};
use clams_journal::bitcoin::ReviewReason;
use clams_storage_sqlite::api::{JournalIssue, StorageError};
use std::collections::BTreeSet;

mod binding;

#[doc = "One value-only choice for a retained issue; the issue supplies transaction and ownership or purpose targets."]
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueResolution {
    #[doc = "Whether the issue's exact output is owned."]
    Ownership(bool),
    #[doc = "The purpose of the issue's exact input or output."]
    Purpose(ArchivePurpose),
    #[doc = "The candidate spend set for one input named by the issue."]
    SpendSet(SpendSetAssertion),
    #[doc = "Whether the historical channel index is complete."]
    ChannelCoverage(bool),
    #[doc = "Collaborative value shares and unavailable external input amounts."]
    Allocation(Allocation),
}

impl IssueResolution {
    #[doc = "The `journals issues resolve` flag, without its leading `--`, that supplies this choice."]
    #[must_use]
    pub const fn flag(&self) -> &'static str {
        match self {
            Self::Ownership(_) => "owned",
            Self::Purpose(_) => "purpose",
            Self::SpendSet(_) => "spend-set",
            Self::ChannelCoverage(_) => "complete",
            Self::Allocation(_) => "allocation",
        }
    }
}

impl EngineRead<'_> {
    #[doc = "Remedy flags (as [`IssueResolution::flag`] names them) that can address the retained accounting issue on its connection."]
    #[doc = "# Errors"]
    #[doc = "Returns connection catalogue read failures."]
    pub fn issue_resolutions(
        &self,
        issue: &JournalIssue,
        detail: &IssueDetail,
    ) -> Result<Vec<&'static str>, StorageError> {
        let Some(connection) = issue.connection_id else {
            return Ok(Vec::new());
        };
        let Some(descriptor) = self.connection_descriptor(connection)? else {
            return Ok(Vec::new());
        };
        if !crate::connection_policy::bitcoin_policy_supported(descriptor.connection.kind) {
            return Ok(Vec::new());
        }
        Ok(remedies(detail))
    }
}

fn remedies(detail: &IssueDetail) -> Vec<&'static str> {
    let IssueDetail::Bitcoin(outcome) = detail else {
        return Vec::new();
    };
    if outcome.txid.is_none() {
        return Vec::new();
    }
    let mut commands = BTreeSet::new();
    if !outcome.spend_issues.is_empty() {
        commands.insert("spend-set");
    }
    if let Some(typed) = &outcome.typed {
        match typed {
            ConclusionReason::Group(GroupReview::Accounting(reason)) => {
                commands.extend(accounting_remedy(reason));
            }
            ConclusionReason::Group(GroupReview::Spends) => {
                commands.insert("spend-set");
            }
            ConclusionReason::Routing(reviews) => {
                if reviews
                    .iter()
                    .any(|review| matches!(review, RoutingReview::IncompleteChannelIndex))
                {
                    commands.insert("complete");
                }
            }
            ConclusionReason::Group(
                GroupReview::IncompleteEvidence
                | GroupReview::AmbiguousPreviousOutputs(_)
                | GroupReview::Reconciliation(_)
                | GroupReview::ConflictingConfirmationRetraction { .. },
            )
            | ConclusionReason::Skipped(_)
            | ConclusionReason::ChannelSkipped(_)
            | ConclusionReason::Funding(_)
            | ConclusionReason::Closing(_)
            | ConclusionReason::Lifecycle(_)
            | ConclusionReason::NodeWallet(_)
            | ConclusionReason::Failed(_) => {}
        }
    }
    commands.into_iter().collect()
}

fn accounting_remedy(reason: &ReviewReason) -> Option<&'static str> {
    match reason {
        ReviewReason::UnknownInputOwnership { .. }
        | ReviewReason::UnknownOutputOwnership { .. } => Some("owned"),
        ReviewReason::UnknownInputPurpose { .. } | ReviewReason::UnknownOutputPurpose { .. } => {
            Some("purpose")
        }
        ReviewReason::ExternalCoInput { .. }
        | ReviewReason::CollaborativeFlowUnsupported
        | ReviewReason::MultipleInputOwners { .. }
        | ReviewReason::OutputsExceedInputs { .. } => Some("allocation"),
        ReviewReason::OrdinaryFlowLimitExceeded
        | ReviewReason::CoinbaseFlowUnsupported
        | ReviewReason::SpecializedTransaction { .. }
        | ReviewReason::Unconfirmed
        | ReviewReason::MissingOwnedInputAmount { .. } => None,
    }
}

impl Engine {
    #[doc = "Patches one available issue remedy into the latest connection policy atomically."]
    #[doc = "Returns the current or written revision and whether the policy differs."]
    #[doc = "Run journal processing afterwards to apply the choice to accounting results."]
    #[doc = "# Errors"]
    #[doc = "Rejects a missing issue, unavailable remedy or malformed choice without durable changes."]
    pub fn resolve_issue(
        &mut self,
        issue_id: &str,
        resolution: &IssueResolution,
        dry_run: bool,
    ) -> Result<(clams_ledger::Revision, bool), StorageError> {
        let read = self.read()?;
        let issue = read.journal_issue(issue_id)?.ok_or_else(|| {
            StorageError::InvalidInput("journal issue is not in the active generation".to_owned())
        })?;
        let detail = crate::issue_detail::decode(&issue)
            .map_err(|error| StorageError::backend("decoding journal issue", error))?;
        let offered = read.issue_resolutions(&issue, &detail)?;
        if !offered.contains(&resolution.flag()) {
            let offered = if offered.is_empty() {
                "none; update its source facts or configuration".to_owned()
            } else {
                offered
                    .iter()
                    .map(|flag| format!("--{flag}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            return Err(StorageError::InvalidInput(format!(
                "--{} is not a remedy this issue offers; it offers {offered}",
                resolution.flag()
            )));
        }
        let connection = issue.connection_id.ok_or_else(|| {
            StorageError::InvalidInput("issue has no connection for a policy remedy".to_owned())
        })?;
        let IssueDetail::Bitcoin(outcome) = &detail else {
            return Err(StorageError::InvalidInput(
                "issue has no Bitcoin transaction".to_owned(),
            ));
        };
        let txid = outcome.txid.as_deref().ok_or_else(|| {
            StorageError::InvalidInput("issue has no Bitcoin transaction".to_owned())
        })?;
        let resolution = binding::bind(txid, outcome, resolution)?;
        drop(read);
        self.store.resolve_bitcoin_policy(
            connection,
            txid,
            &resolution,
            dry_run,
            crate::connections::bitcoin_policy::validate,
        )
    }
}
