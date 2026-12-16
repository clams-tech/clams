#![doc = "Effectful local-root boundary used by the Clams CLI and future native application. It opens the storage backend recorded by the durable manifest, coordinates cross-process maintenance and orchestrates bounded sync, journal processing, report, backup and restore workflows. `Engine::process_journals` builds one journal generation from every eligible retained source without provider I/O. Sync runs keep an explicit standalone or connection execution scope."]

pub use bitcoin;
pub use elements;
pub use uuid;

mod account_lookup;
pub mod api;
pub use api::{RecordLifecycle, WriteMode};
mod asset_deletion;
mod asset_registration;
pub use account_lookup::AccountLookupError;
pub use asset_registration::{AssetIdentityConflict, AssetRegistrationError};
mod backup;
pub mod balance_history;
pub mod balance_sheet;
mod catalogue;
pub mod flows;
pub use catalogue::CatalogueCommit;
mod cause;
mod chart_edit;
pub use cause::{CauseSource, Caused};
pub use chart_edit::{ChartEdit, ChartEditError, ChartEditOutcome, NewAccount};
mod connection_policy;
pub mod connections;
pub use connections::lightning_csv::{
    LightningCsvImportError, LightningCsvImportRequest, LightningCsvPreview,
    LightningCsvPreviewRow, LightningCsvReceipt,
};
mod custom;
mod effective_journal;
mod engine_read;
mod engine_reader;
mod issue_resolution;
pub use issue_resolution::{ArchivePurpose, IssueResolution};
mod transfer_links;
pub use effective_journal::{adjusted_journal, effective_journal};
pub use transfer_links::{TransferSuggestRequest, TransferSuggestionView, TransferSuggestionsView};
mod catalogue_write;
mod event_annotations;
pub mod journal_entries;
mod journal_read;
pub mod lightning_pnl;
mod liquid_csv;
mod local;
mod logging;
pub mod lots;
mod nwc_receipt_policy;
mod onchain_admission;
mod onchain_csv;
pub use liquid_csv::{LiquidCsvError, LiquidCsvPreview, LiquidCsvRequest, LiquidCsvRowPreview};
pub use onchain_csv::{
    OnchainCsvError, OnchainCsvPreview, OnchainCsvRequest, OnchainCsvRowPreview,
};
mod paths;
mod phoenix;
pub mod plugins;
mod projection;
pub mod rates;
pub mod report_file;
pub use catalogue_write::{CatalogueRecord, CatalogueWriteError};
pub use clams_ledger::CancellationToken;
mod progress;
mod review;
mod river;
mod root;
mod runtime;
mod seams;
mod statement;

pub use backup::{BackupReceipt, BackupRequest, RestoreReceipt, RestoreRequest};
pub use custom::{
    CustomImportError, CustomImportRequest, CustomStatementPolicy, StandardCustomImportRequest,
};
pub use engine_read::{EngineRead, StalePolicy};
pub use engine_reader::EngineReader;
pub use event_annotations::{
    Bip329FormatError, Bip329ImportOptions, Bip329ImportSummary, Bip329OverwritePolicy,
    Bip329ParseError, EventAnnotationBatchRequest, EventAnnotationEdit, EventAnnotationError,
    EventAnnotationOutcome, EventAnnotationPlan, EventAnnotationRequest, OrphanedEventMetadataPage,
    ParsedBip329Labels, PruneMode, extract_onchain_txid, format_bip329_tx_line, parse_bip329_jsonl,
};
pub use journal_entries::{
    JournalEntriesCsvReceipt, JournalEntriesCsvRequest, JournalEntriesPageReceipt,
    JournalEntriesReadError, JournalEntriesReceipt, JournalEntriesRequest,
};
pub use journal_read::{ActivitySpan, EngineJournalPage, EngineJournalRead, JournalReadError};
pub use local::{LocalEngineFactory, LocalFactoryError};
pub use lots::{
    ConnectionCustody, DesignationUnused, DisposalRate, HistoryGapWallet, HoldingsBreakdown,
    HoldingsReceipt, HoldingsRequest, LotDesignationHealth, LotDesignationStatus, LotsError,
    PeriodInventorySummary, PortfolioHistoryReceipt, PortfolioHistoryRequest,
    RealizedGainsAcquisition, RealizedGainsCsvNetwork, RealizedGainsCsvReceipt,
    RealizedGainsCsvRequest, RealizedGainsError, RealizedGainsReceipt, RealizedGainsRequest,
    RealizedGainsRow, RealizedGainsSource, RowStatus, UnusedDesignation,
};
pub use phoenix::{
    PHOENIX_PAYMENT_HISTORY_SOURCE, PHOENIXD_PAYMENT_HISTORY_SOURCE, PhoenixImportError,
    PhoenixImportRequest, PhoenixStatementPolicy, PhoenixStatementProducer,
    StandardPhoenixImportRequest,
};
pub use progress::{OperationProgress, ProgressObserver, ProgressStage};
pub use projection::issue_detail;
pub use projection::{
    BitcoinArchiveOptions, JournalCsvReceipt, JournalGenerationError, JournalSource,
    JournalSourceCoverage, JournalSourceOutcome, JournalSourcePending, JournalSourceStatus,
    ProcessJournalsReceipt, ProcessJournalsRequest, ProcessPublicationStatus, ProjectionError,
};
pub use river::{
    RiverImportError, RiverImportRequest, RiverStatementPolicy, StandardRiverImportRequest,
};
pub use root::{EngineKind, Root, RootError, RootManifest, RootMode};
pub use runtime::{ConnectionDeletion, DeletionRevocation, Engine, EngineError};
pub use statement::{
    BoundedEncodeError, PreviewEvent, StatementEventCorrection, StatementEventDisposition,
    StatementImportOutcome, StatementImportReceipt, StatementPreview, StatementPreviewRow,
};

mod settings;
pub use settings::Settings;
pub mod update;
