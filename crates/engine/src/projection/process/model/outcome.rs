#![doc = r" Per-source journal process outcomes and their retained wire form."]

use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::catalogue::ConnectionSyncState;
use serde::{Deserialize, Serialize};

#[doc = r" Closed source families considered by root-wide journal processing."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalSource {
    #[doc = r" All retained Custom, River, Phoenix and Phoenixd CSV statement events."]
    Statements,
    #[doc = r" Descriptor or xpub wallet sync."]
    Wallet,
    #[doc = r" Fixed-address Bitcoin sync."]
    Address,
    #[doc = r" Core Lightning sync."]
    CoreLn,
    #[doc = r" LND sync."]
    Lnd,
    #[doc = "Mapped Lightning node CSV records."]
    LightningCsv,
    #[doc = r" Nostr Wallet Connect current-view sync."]
    Nwc,
    #[doc = r" Liquid descriptor sync and resolved confidential evidence."]
    Liquid,
    #[doc = r" Native Phoenixd payments archived with whole-satoshi amounts."]
    Phoenixd,
    #[doc = r" Managed-balance activities of a plugin connection's deposit and credit accounts."]
    Plugin,
    #[doc = r" Generation journals and issues that no current source owns, such as review"]
    #[doc = r" issues carried from an earlier publication."]
    Unattributed,
}

#[doc = r" Processing disposition for one exact retained source scope."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalSourceStatus {
    #[doc = r" Source evidence produced accepted journals without unresolved outcomes."]
    Journaled,
    #[doc = r" Source evidence produced one or more explicit review outcomes."]
    NeedsReview,
    #[doc = r" Required accounting evidence has not yet been retained, including the pending"]
    #[doc = r" work of a sync run that has not finished traversal."]
    NeedsEvidence,
    #[doc = r" The configured source has no usable retained sync."]
    NotSynced,
}

#[doc = r" Historical coverage established for one source scope."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalSourceCoverage {
    #[doc = r" The source proves its complete configured history scope."]
    Complete,
    #[doc = r" The retained source is a prefix, current view or otherwise incomplete history."]
    Partial,
    #[doc = r" No journal-eligible retained evidence was available."]
    None,
}

#[doc = r" Source work that the outcome's retained evidence still awaits."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalSourcePending {
    #[doc = r" No unfinished sync run contributes to this outcome."]
    None,
    #[doc = r" The bound sync run stopped before finishing traversal, so the source"]
    #[doc = r" reports `NeedsEvidence` until a sync of that connection finishes."]
    UnfinishedSync,
}

impl JournalSourcePending {
    #[doc = r" Names the pending work of a source whose bound sync run is in `state`."]
    pub(in crate::projection) const fn from_sync_state(state: ConnectionSyncState) -> Self {
        match state {
            ConnectionSyncState::Running => Self::UnfinishedSync,
            ConnectionSyncState::TraversedPartial | _ => Self::None,
        }
    }

    #[doc = r" Returns the disposition of retained evidence that awaits this work and, when"]
    #[doc = r" `needs_review`, produced an explicit review outcome."]
    pub(in crate::projection) const fn status(self, needs_review: bool) -> JournalSourceStatus {
        match self {
            Self::UnfinishedSync => JournalSourceStatus::NeedsEvidence,
            Self::None if needs_review => JournalSourceStatus::NeedsReview,
            Self::None => JournalSourceStatus::Journaled,
        }
    }
}

#[doc = r" Bounded outcome for one selected source scope."]
#[non_exhaustive]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    try_from = "JournalSourceOutcomeWire",
    into = "JournalSourceOutcomeWire"
)]
pub struct JournalSourceOutcome {
    #[doc = r" Closed source family."]
    pub source: JournalSource,
    #[doc = r" Exact configured source, absent only for the root statement scope."]
    pub connection_id: Option<ConnectionId>,
    #[doc = r" Posting or review disposition."]
    pub status: JournalSourceStatus,
    #[doc = r" Retained source records inspected."]
    pub record_count: u64,
    #[doc = r" Accepted current journals contributed by this source."]
    pub journal_count: u64,
    #[doc = r" Explicit current outcomes requiring review or more evidence."]
    pub issue_count: u64,
    #[doc = r" Source-history coverage, distinct from omission/replacement authority."]
    pub coverage: JournalSourceCoverage,
    #[doc = r" Source work the retained evidence still awaits."]
    pub pending: JournalSourcePending,
}

#[derive(Deserialize, Serialize)]
struct JournalSourceOutcomeWire {
    source: JournalSource,
    connection_id: Option<String>,
    status: JournalSourceStatus,
    record_count: u64,
    journal_count: u64,
    issue_count: u64,
    coverage: JournalSourceCoverage,
    pending: JournalSourcePending,
}

impl From<JournalSourceOutcome> for JournalSourceOutcomeWire {
    fn from(value: JournalSourceOutcome) -> Self {
        Self {
            source: value.source,
            connection_id: value.connection_id.map(|id| id.to_string()),
            status: value.status,
            record_count: value.record_count,
            journal_count: value.journal_count,
            issue_count: value.issue_count,
            coverage: value.coverage,
            pending: value.pending,
        }
    }
}

impl TryFrom<JournalSourceOutcomeWire> for JournalSourceOutcome {
    type Error = String;

    fn try_from(value: JournalSourceOutcomeWire) -> Result<Self, Self::Error> {
        let connection_id = value
            .connection_id
            .map(|id| {
                id.parse::<ConnectionId>()
                    .map_err(|source| format!("invalid journal source connection ID: {source}"))
            })
            .transpose()?;
        Ok(Self {
            source: value.source,
            connection_id,
            status: value.status,
            record_count: value.record_count,
            journal_count: value.journal_count,
            issue_count: value.issue_count,
            coverage: value.coverage,
            pending: value.pending,
        })
    }
}
