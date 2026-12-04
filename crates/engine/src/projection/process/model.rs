#![doc = r" Root process request, source outcomes, and retained receipt semantics."]

use crate::projection;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::PublishedGeneration;
use serde::{Deserialize, Serialize};

mod outcome;
pub use outcome::{
    JournalSource, JournalSourceCoverage, JournalSourceOutcome, JournalSourcePending,
    JournalSourceStatus,
};

#[doc = r" Caller choices for a root-wide build."]
#[non_exhaustive]
#[derive(Clone, Debug, Default)]
pub struct ProcessJournalsRequest {
    #[doc = r" Rebuild every journal even when the root has not changed since the active generation."]
    pub full: bool,
}

impl ProcessJournalsRequest {
    #[doc = r" Creates a journal processing request."]
    #[must_use]
    pub const fn new(full: bool) -> Self {
        Self { full }
    }
}

#[doc = r" One atomically published root-wide journal generation."]
#[non_exhaustive]
#[derive(Debug)]
pub struct ProcessJournalsReceipt {
    #[doc = r" Whether this call performed the final switch or validated an exact active retry."]
    pub publication: ProcessPublicationStatus,
    #[doc = r" Active generation assigned by the publication compare-and-set."]
    pub published: PublishedGeneration,
    #[doc = r" Deterministic source outcomes in catalogue order, preceded by statements and"]
    #[doc = r" followed by one unattributed row when the generation holds journals or issues"]
    #[doc = r" that no current source owns, so the rows sum to the generation totals."]
    pub sources: Vec<JournalSourceOutcome>,
}

impl ProcessJournalsReceipt {
    #[doc = r" Counts the sources that report `NeedsEvidence` because their bound sync"]
    #[doc = r" run stopped before finishing traversal."]
    #[must_use]
    pub fn unfinished_sync_count(&self) -> usize {
        self.sources
            .iter()
            .filter(|source| source.pending == JournalSourcePending::UnfinishedSync)
            .count()
    }

    #[doc = r" Number of current sources this generation processed, excluding the unattributed"]
    #[doc = r" remainder row, which is not a source."]
    #[must_use]
    pub fn processed_source_count(&self) -> usize {
        self.sources
            .iter()
            .filter(|outcome| outcome.source != JournalSource::Unattributed)
            .count()
    }
}

#[doc = r" Visibility effect of a successful root-wide processing call."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessPublicationStatus {
    #[doc = r" A newly prepared generation became active."]
    Published,
    #[doc = r" The root, policy, chart and code are those the active generation was built from, so"]
    #[doc = r" nothing was written and the active generation was returned."]
    Unchanged,
}

#[doc = r" Fully captured configuration needed to prepare one archived Lightning source."]
pub(crate) struct ProcessArchivedPlan {
    pub(crate) source: JournalSource,
    pub(crate) connection_id: ConnectionId,
    pub(crate) binding: projection::ArchivedSourceBinding,
    pub(crate) options: projection::ArchivedLightningOptions,
    #[doc = r" The completed archived sync that supplies the records."]
    pub(crate) archive: ArchivedRecords,
}

#[doc = r" The compact-archive sync that supplies a source's records."]
#[derive(Clone)]
pub(crate) enum ArchivedRecords {
    #[doc = r" A completed LND sync."]
    Lnd(crate::connections::lnd::archive::ArchiveInput),
    #[doc = r" A completed Core Lightning sync."]
    CoreLn(crate::connections::core_ln::archive::ArchiveInput),
    #[doc = "An offline Lightning CSV archive."]
    LightningCsv,
}
