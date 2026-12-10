#![doc = "SQLite persistence for the Clams local data root with an explicit relational schema; `api` holds its record, request, cursor and bound types. Every connection enables foreign keys, WAL and full synchronous fsync; mutations use short immediate transactions and read views own a repeatable deferred transaction. `SqliteStorage::backup_to` writes a consistent database copy with optional application credentials."]

extern crate rusqlite;

pub mod api;
pub use bitcoin;
pub use elements;
mod archive;
mod backup;
mod catalogue;
mod codec;
mod config;
pub use config::SqliteConfig;
mod connection_material;
mod custody;
mod event_metadata;
mod journal;
mod journal_counts;
mod journal_members;

mod journal_read;
mod linked_transfers;
mod private_file;
pub use private_file::restrict_database;
mod rates;
mod read;
mod reader_pool;
mod review;
mod schema;
mod scratch;
mod statement;
mod tolerant_json;
mod write;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::api::{EngineKind, ROOT_FORMAT_VERSION, RootId, RootInfo, StorageError};
use rusqlite::{Connection, OpenFlags};

pub use archive::{
    AmpInvoice, BITCOIN_HEADER_BYTES, CLN_CHAIN_MOVE_STREAM, CLN_CHANNEL_MOVE_STREAM,
    CLN_FORWARD_STREAM, CLN_INVOICE_STREAM, CLN_PAYMENT_STREAM, CLN_SYNC_STREAM, CLN_TIP_STREAM,
    ChainArchiveCounts, ChainCheckpoint, ChainHeader, ChainPrevout, ChainTip, ChainTransaction,
    ChangedMovement, CheckpointWrite, ClnCheckpoint, ClnCursor, ClnMove, ClnResume, ClnStream,
    ClnSyncMark, ClnTip, ClnWalletOutput, ConnectionSource, ConnectionTransaction, Coverage,
    FrontierMember, FrontierUpdate, FullPass, HistoryBlock, HistoryEntry, KeyedRows,
    LN_CHAIN_MOVE_ORIGIN, LN_CHANNEL_MOVE_ORIGIN, LN_CHANNEL_ORIGIN, LN_FORWARD_ORIGIN,
    LN_INVOICE_ORIGIN, LN_PAYMENT_ORIGIN, LND_FORWARD_STREAM, LND_INVOICE_STREAM,
    LND_PAYMENT_STREAM, LND_SYNC_STREAM, LND_TRANSACTION_STREAM, LightningCsvRecords,
    LinkedMovement, LinkedMovementCursor, LiquidCheckpoint, LiquidHeader, LiquidOpenedOutput,
    LiquidTransaction, LndChannel, LndChannelSnapshot, LndChannelState, LndCheckpoint,
    LndClosedChannelFlows, LndForward, LndForwardCursor, LndForwardState, LndHtlc,
    LndInputAssertion, LndInvoice, LndInvoiceCursor, LndInvoiceState, LndOutputAssertion,
    LndPayment, LndPaymentCursor, LndPaymentState, LndRecordBytes, LndRecordEncoding,
    LndRecordKind, LndResume, LndSyncMark, LndTransactionCursor, LndWalletRow,
    MAX_CHECKPOINT_ITEMS, MAX_CURSOR_BYTES, MAX_FRONTIER_MEMBERS, MAX_LIQUID_HEADER_BYTES,
    MAX_LND_PROVIDER_ID_BYTES, MAX_LND_RECORD_BYTES, MAX_NWC_CHECKPOINT_TRANSACTIONS,
    MAX_NWC_CURSOR_IDS, MAX_NWC_PAGE_ROWS, MAX_NWC_RECORD_BYTES, MAX_PAGE_ROWS,
    MAX_PHOENIXD_CHECKPOINT_PAYMENTS, MAX_PHOENIXD_PAGE_ROWS, MAX_PHOENIXD_RECORD_BYTES,
    MAX_PLUGIN_PAGE_ROWS, MAX_SCRIPT_BYTES, MovementLinkKind, MovementRef, NWC_TRANSACTION_ORIGIN,
    NwcBackfill, NwcBackfillUpdate, NwcCheckpoint, NwcCursor, NwcDirection, NwcState,
    NwcTransaction, ONCHAIN_TRANSACTION_ORIGIN, PHOENIXD_PAYMENT_ORIGIN, PLUGIN_STREAM,
    PLUGIN_SYNC_STREAM, PaymentHashKeyFormat, PaymentHashKeys, PhoenixdCheckpoint, PhoenixdCursor,
    PhoenixdDirection, PhoenixdPayment, PhoenixdProgress, PhoenixdTraversal, PreparedMovement,
    RecordKeyOverride, RecordMovementSource, RemapAction, ScanCompletion, SourceCursor, StopReason,
    StoredFrontier, StoredLndRecord, StoredPluginRecord, StoredSource, WatchedScript,
};
pub use backup::inspect_database;
pub use codec::record_blob::decode_record_blob;
pub use connection_material::{ConnectionMaterial, ConnectionMaterialBinding};
pub use custody::{CustodyResolutionError, resolve_custodial_lines, validate_custody_targets};
pub use event_metadata::EventMetadataScan;
pub use journal::{
    ISSUE_CODE_BITCOIN_FAILED, ISSUE_CODE_BITCOIN_NEEDS_REVIEW, ISSUE_CODE_LIGHTNING_FAILED,
    ISSUE_CODE_LIGHTNING_NEEDS_REVIEW, ISSUE_CODE_LIGHTNING_SKIPPED,
    ISSUE_CODE_LIQUID_ACCOUNT_REVIEW, ISSUE_CODE_LIQUID_NEEDS_EVIDENCE,
    ISSUE_CODE_LIQUID_NEEDS_REVIEW, ISSUE_CODE_MANAGED_BALANCE_REVIEW, ISSUE_CODE_METADATA_REVIEW,
    ISSUE_CODE_STATEMENT_REVIEW, IssueCounts, UNIT_KIND_BITCOIN_TX, UNIT_KIND_LIGHTNING_HASH,
    UNIT_KIND_LIGHTNING_RECORD, UNIT_KIND_LIQUID_TRANSACTION, UNIT_KIND_MANAGED_BALANCE,
    UNIT_KIND_STATEMENT_EVENT, is_unit_issue_key, lightning_partition, managed_balance_link_key,
    managed_balance_unit, movement_units, plugin_exchange_connection, plugin_exchange_unit,
};
pub use journal_read::{ActivitySpan, JournalChannelFacts, LightningChannel, SqliteJournalRead};
pub use linked_transfers::lightning_payment_hash;
#[doc = r" Current root-database schema version used by the `SQLite` adapter."]
pub const SQLITE_SCHEMA_VERSION: u32 = schema::SQLITE_SCHEMA_VERSION;
pub use read::{SqliteReadView, extract_onchain_txid};
pub use write::JournalWriteCache;
#[doc = r" Conventional concrete `SQLite` adapter name."]
pub type SqliteStore = SqliteStorage;

#[doc = r" A direct, cross-process `SQLite` handle for one Clams database file."]
pub struct SqliteStorage {
    pub(crate) path: PathBuf,
    pub(crate) config: SqliteConfig,
    pub(crate) connection: Connection,
    pub(crate) readers: Arc<reader_pool::ReaderPool>,
}

impl SqliteStorage {
    #[doc = r" Creates and initializes a new `SQLite` root database."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Fails if the file cannot be opened, durability settings cannot be applied,"]
    #[doc = r" or the destination already contains an initialized root."]
    pub fn create(
        path: impl AsRef<Path>,
        root_id: RootId,
        config: SqliteConfig,
    ) -> Result<Self, StorageError> {
        let path = path.as_ref().to_path_buf();
        let mut connection = open_connection(&path, config)?;
        schema::create(&mut connection, root_id)?;
        restrict_database(&path).map_err(|error| {
            StorageError::backend("restricting created SQLite database permissions", error)
        })?;
        Ok(Self {
            path,
            config,
            connection,
            readers: Arc::default(),
        })
    }

    #[doc = "Reclaims free pages from the SQLite database using incremental vacuum."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on SQLite pragma execution errors."]
    pub fn incremental_vacuum(&self) -> Result<(), StorageError> {
        self.connection
            .execute_batch("PRAGMA incremental_vacuum")
            .map_err(|error| codec::map_sql_error("reclaiming free SQLite pages", error))
    }

    #[doc = r" Creates a root incarnation and its initial asset and account catalogues in one transaction."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a non-SQLite engine, unsupported root format, or initialized"]
    #[doc = r" destination or invalid initial asset and account definitions. Any failure leaves"]
    #[doc = r" the destination uninitialized. File access, durability configuration, and SQL failures propagate."]
    pub fn create_with_info(
        path: impl AsRef<Path>,
        root: &RootInfo,
        config: SqliteConfig,
        assets: &[crate::api::catalogue::AssetDefinition],
        accounts: &[crate::api::catalogue::AccountDefinition],
    ) -> Result<Self, StorageError> {
        if root.engine != EngineKind::Sqlite {
            return Err(StorageError::InvalidInput(
                "SQLite root creation requires EngineKind::Sqlite".to_owned(),
            ));
        }
        let path = path.as_ref().to_path_buf();
        let mut connection = open_connection(&path, config)?;
        schema::create_with_info(&mut connection, root, assets, accounts)?;
        restrict_database(&path).map_err(|error| {
            StorageError::backend("restricting created SQLite database permissions", error)
        })?;
        Ok(Self {
            path,
            config,
            connection,
            readers: Arc::default(),
        })
    }

    #[doc = r" Opens and validates an existing `SQLite` root database."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Fails for a missing or unreadable file, unsupported schema/root format,"]
    #[doc = r" disabled foreign keys, a missing sync advancement index, or malformed root state."]
    #[doc = r" No migration is attempted."]
    pub fn open(path: impl AsRef<Path>, config: SqliteConfig) -> Result<Self, StorageError> {
        let path = path.as_ref().to_path_buf();
        let preflight = open_read_only_connection(&path, config)?;
        schema::validate(&preflight)?;
        drop(preflight);
        let connection = open_existing_connection(&path, config)?;
        schema::validate(&connection)?;
        configure_durability(&connection, config)?;
        restrict_database(&path).map_err(|error| {
            StorageError::backend("restricting opened SQLite database permissions", error)
        })?;
        Ok(Self {
            path,
            config,
            connection,
            readers: Arc::default(),
        })
    }

    #[doc = r" Runs a blocking full WAL checkpoint and returns `(busy, log, checkpointed)` pages."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns database errors while checkpointing; concurrent readers may instead"]
    #[doc = r" be reported by the successful result's busy-page count."]
    pub fn checkpoint(&self) -> Result<(u32, u32, u32), StorageError> {
        self.connection
            .query_row("PRAGMA wal_checkpoint(FULL)", [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .map_err(|error| codec::map_sql_error("checkpointing WAL", error))
    }
}

pub(crate) fn open_connection(
    path: &Path,
    config: SqliteConfig,
) -> Result<Connection, StorageError> {
    match private_file::create(path) {
        Ok(file) => drop(file),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => {
            return Err(StorageError::backend(
                "reserving private SQLite database",
                error,
            ));
        }
    }
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| codec::map_sql_error("opening SQLite database", error))?;
    configure_connection(&connection, config)?;
    Ok(connection)
}

pub(crate) fn open_existing_connection(
    path: &Path,
    config: SqliteConfig,
) -> Result<Connection, StorageError> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| codec::map_sql_error("opening existing SQLite database", error))?;
    configure_connection_local(&connection, config)?;
    Ok(connection)
}

pub(crate) fn open_read_only_connection(
    path: &Path,
    config: SqliteConfig,
) -> Result<Connection, StorageError> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| codec::map_sql_error("preflighting existing SQLite database", error))?;
    configure_connection_local(&connection, config)?;
    Ok(connection)
}

fn configure_connection(connection: &Connection, config: SqliteConfig) -> Result<(), StorageError> {
    configure_connection_local(connection, config)?;
    configure_durability(connection, config)
}

fn configure_connection_local(
    connection: &Connection,
    config: SqliteConfig,
) -> Result<(), StorageError> {
    connection
        .busy_timeout(config.busy_timeout)
        .map_err(|error| codec::map_sql_error("configuring busy timeout", error))?;
    connection
        .pragma_update(None, "foreign_keys", true)
        .and_then(|()| connection.pragma_update(None, "trusted_schema", false))
        .and_then(|()| {
            connection.pragma_update(
                None,
                "cache_size",
                i64::from(config.cache_kib).saturating_neg(),
            )
        })
        .map_err(|error| codec::map_sql_error("configuring SQLite connection", error))
}

fn configure_durability(connection: &Connection, config: SqliteConfig) -> Result<(), StorageError> {
    connection
        .pragma_update(None, "journal_mode", "WAL")
        .and_then(|()| connection.pragma_update(None, "synchronous", "FULL"))
        .and_then(|()| connection.pragma_update(None, "fullfsync", true))
        .and_then(|()| connection.pragma_update(None, "checkpoint_fullfsync", true))
        .and_then(|()| {
            connection.pragma_update(None, "wal_autocheckpoint", config.wal_autocheckpoint_pages)
        })
        .map_err(|error| codec::map_sql_error("configuring SQLite durability", error))
}

pub(crate) fn read_root(connection: &Connection) -> Result<RootInfo, StorageError> {
    let mut statement = connection
        .prepare_cached(
            "SELECT root_id, format_version, instance_epoch, data_revision, journal_metadata_revision, chart_revision, reporting_currency FROM root_state WHERE singleton = 1",
        )
        .map_err(|error| codec::map_sql_error("reading root state", error))?;
    let root = statement
        .query_row([], |row| {
            let root_bytes: Vec<u8> = row.get(0)?;
            let reporting_bytes: Option<Vec<u8>> = row.get(6)?;
            Ok((
                root_bytes,
                reporting_bytes,
                row.get::<_, u32>(1)?,
                row.get::<_, u64>(2)?,
                row.get::<_, u64>(3)?,
                row.get::<_, u64>(4)?,
                row.get::<_, u64>(5)?,
            ))
        })
        .map_err(|error| codec::map_sql_error("reading root state", error))?;
    let (root_bytes, reporting_bytes, format_version, epoch, data_rev, meta_rev, chart_rev) = root;
    let root = RootInfo {
        reporting_currency: reporting_bytes
            .as_deref()
            .map(codec::decode_asset)
            .transpose()?,
        root_id: codec::decode_root_id(&root_bytes)?,
        engine: EngineKind::Sqlite,
        format_version,
        instance_epoch: clams_ledger::Generation(epoch),
        data_revision: clams_ledger::Revision(data_rev),
        journal_metadata_revision: clams_ledger::Revision(meta_rev),
        chart_revision: clams_ledger::Revision(chart_rev),
    };
    if root.format_version == ROOT_FORMAT_VERSION {
        Ok(root)
    } else {
        Err(StorageError::UnsupportedFormat {
            component: "root",
            version: root.format_version,
        })
    }
}

#[doc = r" Checks whether an existing SQLite file is uninitialized (empty schema, zero version/application id) and passes quick integrity verification."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`StorageError::Corruption`] if the file is corrupt or [`StorageError::Backend`] on I/O or SQLite failure."]
pub fn is_pristine_sqlite_file(path: &Path) -> Result<bool, StorageError> {
    let file = scratch::backend_file::BackendFile::open_read_only(path)
        .map_err(|error| StorageError::backend("inspect SQLite initialization", error))?;
    let empty = file
        .is_pristine()
        .map_err(|error| StorageError::backend("classify SQLite initialization", error))?;
    if !empty {
        return Ok(false);
    }
    let intact = file
        .passes_quick_check()
        .map_err(|error| StorageError::backend("verify empty SQLite backend", error))?;
    if !intact {
        return Err(StorageError::Corruption(
            "uninitialized SQLite backend failed integrity verification".to_owned(),
        ));
    }
    Ok(true)
}


