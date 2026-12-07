#![doc = "Cloneable, thread-safe read-only handle over an open engine root."]

use std::path::Path;
use std::sync::{Arc, Mutex};

use clams_chart::ChartOfAccounts;
use clams_ledger::Timestamp;
use clams_plugin_host::ReportPlugin;
use clams_reports::account_balances::AccountBalanceMetadata;
use clams_storage_sqlite::api::{
    ConnectionCursor, ConnectionRecord, Page, PageLimit, PublishedGeneration, RootInfo,
    SettingRecord, StorageError,
    journal::{JournalPageQuery, JournalReadLimits},
};
use clams_storage_sqlite::{SqliteConfig, SqliteStore};

use crate::balance_history::{
    BalanceHistoryReadError, BalanceHistoryReceipt, BalanceHistoryRequest,
};
use crate::balance_sheet::{BalanceSheetReadError, BalanceSheetReceipt, BalanceSheetRequest};
use crate::lightning_pnl::{LightningPnlReport, LightningPnlRequest};
use crate::local::DATABASE_FILE;
use crate::plugins::{ExportedReport, ReportExportError, ReportExportRequest};
use crate::seams::Seams;
use crate::{
    CancellationToken, Engine, EngineError, EngineJournalPage, EngineRead, HoldingsReceipt,
    HoldingsRequest, JournalEntriesReadError, JournalEntriesReceipt, JournalEntriesRequest,
    JournalReadError, LocalFactoryError, LotsError, PortfolioHistoryReceipt,
    PortfolioHistoryRequest, ProjectionError, RealizedGainsError, RealizedGainsReceipt,
    RealizedGainsRequest, Root, RootManifest, Settings,
};

const MAX_POOLED_READ_STORES: usize = 4;

struct EngineReaderInner {
    root: Arc<Root>,
    sqlite: SqliteConfig,
    seams: Seams,
    stores: Mutex<Vec<SqliteStore>>,
}

impl std::fmt::Debug for EngineReaderInner {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EngineReaderInner")
            .field("root", &self.root)
            .field("sqlite", &self.sqlite)
            .finish_non_exhaustive()
    }
}

#[doc = "Cloneable, `Send + Sync` read handle sharing an engine root's process lease."]
#[doc = ""]
#[doc = "Each read operation borrows a repeatable SQLite read snapshot without serializing"]
#[doc = "concurrent readers across threads."]
#[derive(Clone, Debug)]
pub struct EngineReader {
    inner: Arc<EngineReaderInner>,
}

const _: () = {
    const fn assert_send_sync_clone<T: Send + Sync + Clone>() {}
    assert_send_sync_clone::<EngineReader>();
};

impl EngineReader {
    pub(crate) fn open(
        root: Arc<Root>,
        sqlite: SqliteConfig,
        seams: Seams,
    ) -> Result<Self, EngineError> {
        let store = open_store(&root, sqlite)?;
        Ok(Self {
            inner: Arc::new(EngineReaderInner {
                root,
                sqlite,
                seams,
                stores: Mutex::new(vec![store]),
            }),
        })
    }

    #[doc = r" Returns the canonical local-root path."]
    #[must_use]
    pub fn root_path(&self) -> &Path {
        self.inner.root.path()
    }

    #[doc = r" Returns the durable root selector."]
    #[must_use]
    pub fn root_manifest(&self) -> &RootManifest {
        self.inner.root.manifest()
    }

    #[doc = r" Runs `operation` against one repeatable committed read view."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a storage error if opening a read view fails, or any error returned by `operation`."]
    pub fn with_read<T, E>(
        &self,
        operation: impl FnOnce(&EngineRead<'_>) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<StorageError>,
    {
        let store = self.acquire_store()?;
        let engine = Engine {
            root: Arc::clone(&self.inner.root),
            store,
            sqlite: self.inner.sqlite,
            seams: self.inner.seams.clone(),
            stale_policy: crate::StalePolicy::Reject,
        };
        let result = {
            let read = engine.read()?;
            operation(&read)
        };
        self.release_store(engine.store);
        result
    }

    #[doc = r" Inspects current root revisions."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a storage error if the snapshot cannot be read."]
    pub fn root_info(&self) -> Result<RootInfo, StorageError> {
        self.with_read(|read| Ok::<_, StorageError>(read.root_info()))?
    }

    #[doc = r" Lists connections in stable identity order."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid cursor, limit, decoding, or backend errors."]
    pub fn connections(
        &self,
        cursor: Option<&ConnectionCursor>,
        limit: PageLimit,
    ) -> Result<Page<ConnectionRecord, ConnectionCursor>, StorageError> {
        self.with_read(|read| read.connections(cursor, limit))
    }

    #[doc = r" Returns the active immutable journal generation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns malformed stored publication evidence or backend errors."]
    pub fn active_generation(&self) -> Result<Option<PublishedGeneration>, StorageError> {
        self.with_read(|read| Ok::<_, StorageError>(read.active_generation()))?
    }

    #[doc = r" Returns the active journal generation when one is published and fresh."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a missing or stale journal generation error, or a storage failure."]
    pub fn fresh_generation(&self) -> Result<PublishedGeneration, ProjectionError> {
        self.with_read(|read| Ok::<_, StorageError>(read.fresh_generation()))
            .map_err(ProjectionError::SourceStorage)?
    }

    #[doc = r" Reads one filled journal page in a bounded request snapshot."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns active-generation selection, query, cursor, limit, or storage errors."]
    pub fn journal_page(
        &self,
        read_limits: JournalReadLimits,
        query: &JournalPageQuery,
    ) -> Result<EngineJournalPage, JournalReadError> {
        self.with_read(|read| read.journals(read_limits)?.page(query))
    }

    #[doc = r" Reads saved book settings."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns unsupported or invalid stored settings and database failures."]
    pub fn settings(&self) -> Result<Settings, StorageError> {
        self.with_read(|read| Ok::<_, StorageError>(read.settings()))?
    }

    #[doc = r" Reads one stored setting record by exact key."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an empty key or returns decoding and database failures."]
    pub fn setting(&self, key: &str) -> Result<Option<SettingRecord>, StorageError> {
        self.with_read(|read| read.setting(key))
    }

    #[doc = r" Computes realized gains for the requested period and policy."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns generation, storage, cancellation, valuation, or calculation errors."]
    pub fn realized_gains(
        &self,
        request: &RealizedGainsRequest,
        cancellation: &CancellationToken,
    ) -> Result<Vec<RealizedGainsReceipt>, RealizedGainsError> {
        self.with_read(|read| Ok::<_, StorageError>(read.realized_gains(request, cancellation)))
            .map_err(|error| RealizedGainsError::from(LotsError::Storage(error)))?
    }

    #[doc = r" Computes Bitcoin holdings through the requested cutoff."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns generation, storage, cancellation, valuation, or calculation errors."]
    pub fn holdings(
        &self,
        request: &HoldingsRequest,
        cancellation: &CancellationToken,
    ) -> Result<HoldingsReceipt, LotsError> {
        self.with_read(|read| read.holdings(request, cancellation))
    }

    #[doc = r" Computes sampled portfolio history across the requested calendar cutoffs."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns calendar, source, cancellation, pricing, or arithmetic errors."]
    pub fn portfolio_history(
        &self,
        request: &PortfolioHistoryRequest,
        cancellation: &CancellationToken,
    ) -> Result<PortfolioHistoryReceipt, LotsError> {
        self.with_read(|read| read.portfolio_history(request, cancellation))
    }

    #[doc = r" Builds a bounded whole-journal report from one accepted generation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns selection, metadata, limit, cancellation, or projection errors."]
    pub fn journal_entries(
        &self,
        request: &JournalEntriesRequest,
        cancellation: &CancellationToken,
    ) -> Result<JournalEntriesReceipt, JournalEntriesReadError> {
        self.with_read(|read| read.journal_entries(request, cancellation))
    }

    #[doc = r" Calculates Lightning node operating profit and time-weighted capital."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid selections, unavailable journals, cancellation, or storage errors."]
    pub fn lightning_pnl(
        &self,
        request: LightningPnlRequest,
        cancellation: &CancellationToken,
    ) -> Result<LightningPnlReport, JournalReadError> {
        self.with_read(|read| read.lightning_pnl(request, cancellation))
    }

    #[doc = r" Builds a native-asset balance sheet from the active generation and effective journals."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns absence/staleness, integrity, override, bounds, cancellation, ordering, exact"]
    #[doc = r" arithmetic, chart, or metadata errors."]
    pub fn balance_sheet(
        &self,
        request: &BalanceSheetRequest<'_>,
        chart: &ChartOfAccounts,
        metadata: &AccountBalanceMetadata,
        cancellation: &CancellationToken,
    ) -> Result<BalanceSheetReceipt, BalanceSheetReadError> {
        self.with_read(|read| read.balance_sheet(request, chart, metadata, cancellation))
    }

    #[doc = r" Calculates finalized native-asset balance histories across calendar cutoffs."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns calendar, cancellation, publication selection, source, arithmetic, or metadata errors."]
    pub fn balance_history(
        &self,
        request: &BalanceHistoryRequest,
        chart: &ChartOfAccounts,
        metadata: &AccountBalanceMetadata,
        cancellation: &CancellationToken,
    ) -> Result<BalanceHistoryReceipt, BalanceHistoryReadError> {
        self.with_read(|read| {
            read.prepare_balance_history(request, cancellation)?
                .calculate(chart, metadata, cancellation)
        })
    }

    #[doc = r" Renders the manifest-declared datasets for `request.tax_year` through `plugin`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns policy, currency, dataset, cancellation, or plugin rendering errors."]
    pub fn export_report(
        &self,
        plugin: &ReportPlugin,
        request: &ReportExportRequest,
        now: Timestamp,
        cancellation: &CancellationToken,
    ) -> Result<ExportedReport, ReportExportError> {
        self.with_read(|read| read.export_report(plugin, request, now, cancellation))
    }

    fn acquire_store(&self) -> Result<SqliteStore, StorageError> {
        let mut pool = self.inner.stores.lock().map_err(|poisoned| {
            drop(poisoned);
            StorageError::Backend {
                operation: "acquiring engine reader connection",
                source: Box::new(std::io::Error::other("engine reader pool lock poisoned")),
            }
        })?;
        if let Some(store) = pool.pop() {
            return Ok(store);
        }
        drop(pool);
        open_store(&self.inner.root, self.inner.sqlite).map_err(|error| match error {
            EngineError::Storage(storage)
            | EngineError::Adapter(crate::LocalFactoryError::Storage(storage)) => storage,
            other @ (EngineError::Root(_)
            | EngineError::Projection(_)
            | EngineError::Adapter(_)
            | EngineError::Cancelled
            | EngineError::RootIdentityMismatch
            | EngineError::Io { .. }) => StorageError::Backend {
                operation: "opening engine reader store",
                source: Box::new(other),
            },
        })
    }

    fn release_store(&self, store: SqliteStore) {
        match self.inner.stores.lock() {
            Ok(mut pool) => {
                if pool.len() < MAX_POOLED_READ_STORES {
                    pool.push(store);
                }
            }
            Err(poisoned) => {
                drop(poisoned);
            }
        }
    }
}

fn open_store(root: &Root, sqlite: SqliteConfig) -> Result<SqliteStore, EngineError> {
    let database = root.backend_path().join(DATABASE_FILE);
    if !database.is_file() {
        return Err(LocalFactoryError::MissingBackendFile(database).into());
    }
    SqliteStore::open(database, sqlite).map_err(EngineError::Storage)
}
