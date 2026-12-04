#![doc = "Shared engine application model, request, record, cursor and bound types decoupled from physical storage."]

pub use clams_storage_sqlite::api::{
    ConflictKind, ConnectionCursor, ConnectionKind, ConnectionRecord, ConnectionState, EngineKind,
    IngestSourceScope, IntegrityReport, JournalIssue, JournalIssueFilter, JournalIssueKind,
    MAX_DURABLE_IDENTITY_BYTES, MAX_INGEST_DERIVED_BYTES, MAX_PAGE_BYTES, MAX_PAGE_ROWS,
    MAX_SETTING_KEY_BYTES, MAX_SETTING_VALUE_BYTES, Page, PageLimit, PreparedConnection,
    ProjectionConflict, PublishedGeneration, QuotedText, ROOT_FORMAT_VERSION, RecordLifecycle,
    RootId, RootIdTag, RootInfo, SETTING_VERSION, SettingRecord, StorageError, TransferLinkId,
    TransferLinkIdTag, WriteMode, archive, bounded, catalogue, connection_policy,
    cutover_allocations, event_metadata, journal, lot_designations, next_revision, rates, review,
    settings, statement, transfer_links,
};
pub use clams_storage_sqlite::{ActivitySpan, LndChannelState};
