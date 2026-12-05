#![doc = r" Typed contracts for the current journals, their bounds and live event metadata."]

mod flows;
mod query;
mod report_metadata;

pub use flows::{
    FlowTransferInputs, StoredClearingGroup, StoredClearingLeg, StoredDirectTransferPosting,
    StoredTransferMechanism, TransferCounterpart,
};

pub use clams_journal::artifact::{
    ArtifactCoverage, ArtifactDescriptor, ArtifactError, ArtifactLimits, ArtifactReadError,
    ArtifactReadSummary, ArtifactVersions, DirtyUnits, SourceContext, UnitIssue,
};
pub use clams_journal::frame::{
    JournalFrameLimits, encoded_journal_frame_len, encoded_journal_frame_parts_len,
};
pub use clams_journal::{
    JournalEnvelope, JournalKind, JournalKindError, JournalOrigin, JournalOriginError,
};
pub use query::{
    JournalBatchItem, JournalConnectionCount, JournalConnectionKindCount, JournalCountSummary,
    JournalEvent, JournalEventPage, JournalExcludedFilter, JournalKindCount, JournalMovement,
    JournalPageCursor, JournalPageOrder, JournalPageQuery, JournalPostingPage,
    JournalPostingProjection, JournalReadLimits, JournalReportCursor, JournalReportPage,
    JournalReportQuery, JournalWindow, JournalWindowCounts, MAX_JOURNAL_ASSET_FILTERS,
    MAX_JOURNAL_READ_JOURNALS, MAX_JOURNAL_READ_ROWS,
};
pub use report_metadata::{
    JournalAccountMetadata, JournalAssetMetadata, JournalConnectionMetadata, JournalReportMetadata,
};
