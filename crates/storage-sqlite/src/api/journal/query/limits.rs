#![doc = r" Journal read limits and whole-journal page results."]

use super::{
    ArtifactError, EventMetadata, JournalGroup, JournalOrigin, JournalPageCursor,
    MAX_JOURNAL_READ_JOURNALS, MAX_JOURNAL_READ_ROWS,
};

#[doc = r" Resource bounds for one journal read operation."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JournalReadLimits {
    #[doc = r" Maximum whole journals returned."]
    pub max_journals: u64,
    #[doc = r" Maximum posting rows returned."]
    pub max_rows: u64,
}

impl Default for JournalReadLimits {
    fn default() -> Self {
        Self {
            max_journals: 1_000,
            max_rows: 10_000,
        }
    }
}

impl JournalReadLimits {
    #[doc = r" Validates non-zero bounds against conservative per-operation allocation caps."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-limit errors when any bound is zero or exceeds the corresponding reader ceiling."]
    pub const fn validate(self) -> Result<Self, ArtifactError> {
        if self.max_journals == 0
            || self.max_rows == 0
            || self.max_journals > MAX_JOURNAL_READ_JOURNALS
            || self.max_rows > MAX_JOURNAL_READ_ROWS
        {
            return Err(ArtifactError::InvalidLimits);
        }
        Ok(self)
    }
}

#[doc = r" Whole immutable journal facts plus metadata from the same live read view."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEvent {
    #[doc = "Active user-link account overlays; original event metadata remains independently editable."]
    pub linked_accounts: Vec<(clams_ledger::LineId, clams_ledger::AccountId)>,
    #[doc = "Active event-level third-party custody overlays evaluated over the journal's current lines."]
    pub custody_accounts: Vec<(clams_ledger::LineId, clams_ledger::AccountId)>,
    #[doc = r" Validated whole journal."]
    pub journal: JournalGroup,
    #[doc = r" Immutable source kind used for ordering and filtering."]
    pub kind: String,
    #[doc = r" Explicit canonical event identity and type persisted by the generation."]
    pub origin: JournalOrigin,
    #[doc = r" Searchable source-derived details (memo, label, payment hash, counterparty address)."]
    pub details: clams_journal::JournalSourceDetails,
    #[doc = r" Live presentation and report metadata."]
    pub metadata: EventMetadata,
}

#[doc = "One page of matching whole journals and its continuation."]
pub type JournalEventPage = crate::api::Page<JournalEvent, JournalPageCursor>;
