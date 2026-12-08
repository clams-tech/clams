#![doc = r" Bounded reads of plugin connections' stored provider records, managed activities and managed accounts."]

use std::collections::{BTreeMap, BTreeSet};

use clams_journal::transfer::managed_balance::ManagedBalanceActivity;
use clams_ledger::{ConnectionId, Instrument, InstrumentKind};
use rusqlite::Row;

use super::keyed_page::{KeyedRows, read_keyed_page};
use super::managed_activity_rows::{read_activities, read_activity};
use crate::SqliteStorage;
use crate::api::StorageError;
use crate::codec::{decode_connection, map_sql_error};

#[doc = "Maximum records or activities one plugin page read returns."]
pub const MAX_PLUGIN_PAGE_ROWS: usize = 10_000;

#[doc = "One provider record as stored, without its activity."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredPluginRecord {
    #[doc = "The provider's identifier for the record."]
    pub provider_id: String,
    #[doc = "The provider's bytes as last returned."]
    pub record: Vec<u8>,
    #[doc = "The plugin mapping version that produced the stored activity."]
    pub mapping_version: u32,
}

pub(super) fn record(row: &Row<'_>) -> Result<StoredPluginRecord, StorageError> {
    let read_error = |error| map_sql_error("reading plugin records", error);
    let provider_id: Vec<u8> = row.get(0).map_err(read_error)?;
    let raw_record: Vec<u8> = row.get(1).map_err(read_error)?;
    let (_, record_bytes) = crate::codec::decode_record_blob(&raw_record).ok_or_else(|| {
        StorageError::Corruption("stored plugin record encoding is unknown".to_owned())
    })?;
    Ok(StoredPluginRecord {
        provider_id: String::from_utf8(provider_id).map_err(StorageError::corrupt_because(
            "stored plugin record provider id is not UTF-8",
        ))?,
        record: record_bytes.into_owned(),
        mapping_version: row.get(2).map_err(read_error)?,
    })
}

impl SqliteStorage {
    #[doc = "Reads up to `limit` of the connection's plugin records, ordered by provider id, after `after` when given."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a `limit` of zero or above [`MAX_PLUGIN_PAGE_ROWS`]; fails on database errors or a malformed row."]
    pub fn plugin_records_page(
        &self,
        connection_id: ConnectionId,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<StoredPluginRecord>, StorageError> {
        read_keyed_page(
            &self.connection,
            (
                "SELECT provider_id, record, mapping_version FROM plugin_records",
                KeyedRows::All,
            ),
            (connection_id, after.map(str::as_bytes), limit),
            MAX_PLUGIN_PAGE_ROWS,
            record,
        )
    }

    #[doc = "Reads up to `limit` of the connection's managed activities, ordered by provider id, after `after` when"]
    #[doc = "given, each parsed into a validated activity."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a `limit` of zero or above [`MAX_PLUGIN_PAGE_ROWS`]; fails on database errors, and with"]
    #[doc = "[`StorageError::Corruption`] naming the activity when a stored row is not a valid activity."]
    pub fn managed_activities_page(
        &self,
        connection_id: ConnectionId,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ManagedBalanceActivity>, StorageError> {
        read_activities(
            &self.connection,
            (connection_id, after, limit),
            MAX_PLUGIN_PAGE_ROWS,
        )
    }

    #[doc = "Counts the connection's stored plugin records."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn plugin_record_count(&self, connection_id: ConnectionId) -> Result<u64, StorageError> {
        self.connection
            .query_row(
                "SELECT count(*) FROM plugin_records WHERE connection_id = ?1",
                [crate::codec::connection_blob(connection_id)],
                |row| row.get(0),
            )
            .map_err(|error| map_sql_error("counting plugin records", error))
    }

    #[doc = "Returns the Unix-second timestamp of the connection's last completed plugin sync, if any."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or a malformed completion marker."]
    pub fn plugin_last_sync(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<u64>, StorageError> {
        let Some(bytes) =
            self.source_cursor(connection_id, super::plugin_checkpoint::PLUGIN_SYNC_STREAM)?
        else {
            return Ok(None);
        };
        let array: [u8; 8] = bytes
            .as_slice()
            .try_into()
            .map_err(StorageError::corrupt_because(
                "stored plugin sync completion time is malformed",
            ))?;
        Ok(Some(u64::from_be_bytes(array)))
    }

    #[doc = "Every deposit and credit account instrument the book's plugin connections reported."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or a stored row that is not a valid instrument."]
    pub fn managed_account_instruments(&self) -> Result<BTreeSet<Instrument>, StorageError> {
        let read_error = |error| map_sql_error("reading managed account instruments", error);
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT connection_id, kind, provider_key FROM instruments WHERE kind IN (?1, ?2)",
            )
            .map_err(read_error)?;
        let mut rows = statement
            .query([
                InstrumentKind::DepositAccount.code(),
                InstrumentKind::CreditAccount.code(),
            ])
            .map_err(read_error)?;
        let mut instruments = BTreeSet::new();
        while let Some(row) = rows.next().map_err(read_error)? {
            let connection = decode_connection(&row.get::<_, Vec<u8>>(0).map_err(read_error)?)?;
            let code = u8::try_from(row.get::<_, i64>(1).map_err(read_error)?).map_err(
                StorageError::corrupt_because("stored instrument kind is unknown"),
            )?;
            let kind = InstrumentKind::from_code(code).ok_or_else(|| {
                StorageError::Corruption("stored instrument kind is unknown".to_owned())
            })?;
            let key: Vec<u8> = row.get(2).map_err(read_error)?;
            instruments.insert(Instrument::try_new(connection, kind, &key).map_err(
                StorageError::corrupt_because("stored instrument is invalid"),
            )?);
        }
        Ok(instruments)
    }

    #[doc = "Every stored managed activity, of any plugin connection, with a transfer-clearing leg whose"]
    #[doc = "link key is in `link_keys`, keyed by connection and provider id."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors and with [`StorageError::Corruption`] for a stored row that is not a"]
    #[doc = "valid activity."]
    pub fn managed_activities_linked(
        &self,
        link_keys: &BTreeSet<String>,
    ) -> Result<BTreeMap<(ConnectionId, String), ManagedBalanceActivity>, StorageError> {
        let read_error = |error| map_sql_error("reading linked managed activities", error);
        let mut statement = self
            .connection
            .prepare_cached(
                "SELECT DISTINCT connection_id, provider_id FROM managed_activity_legs WHERE link_key = ?1",
            )
            .map_err(read_error)?;
        let mut linked = BTreeMap::new();
        for link_key in link_keys {
            let mut rows = statement.query([link_key]).map_err(read_error)?;
            while let Some(row) = rows.next().map_err(read_error)? {
                let connection = decode_connection(&row.get::<_, Vec<u8>>(0).map_err(read_error)?)?;
                let provider_id = String::from_utf8(row.get(1).map_err(read_error)?).map_err(
                    StorageError::corrupt_because(
                        "stored managed activity provider id is not UTF-8",
                    ),
                )?;
                let activity = read_activity(&self.connection, connection, &provider_id)?
                    .ok_or_else(|| {
                        StorageError::Corruption(format!(
                            "managed activity {provider_id} has legs but no activity"
                        ))
                    })?;
                linked.insert((connection, provider_id), activity);
            }
        }
        Ok(linked)
    }
}
