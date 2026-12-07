#![doc = r" Paged reads of stored LND records."]

use crate::api::StorageError;
use clams_ledger::ConnectionId;
use rusqlite::{OptionalExtension as _, params};

use super::{
    chain_read::MAX_PAGE_ROWS,
    limits::check_bound,
    lnd_records::{LndChannelState, LndRecordBytes, LndRecordEncoding},
};
use crate::codec::{connection_blob, map_sql_error};
use crate::{SqliteReadView, SqliteStorage};

#[doc = "Which stored LND record family a page read covers."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LndRecordKind {
    #[doc = "Invoices."]
    Invoices,
    #[doc = "Outgoing payments."]
    Payments,
    #[doc = "Settled forwards."]
    Forwards,
    #[doc = "Channels in one snapshot state."]
    Channels(LndChannelState),
    #[doc = "Every open or closed channel, ordered by provider identity."]
    AllChannels,
    #[doc = "Core Lightning channel movements."]
    ChannelMoves,
    #[doc = "Core Lightning chain movements."]
    ChainMoves,
    #[doc = "Core Lightning wallet outputs."]
    WalletOutputs,
}

#[doc = "One stored record: its provider id and the provider's own bytes."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredLndRecord {
    #[doc = "Provider identity."]
    pub provider_id: Vec<u8>,
    #[doc = "Provider bytes and their wire format."]
    pub record: LndRecordBytes,
}

pub(crate) fn decode_record(column: &[u8]) -> Result<LndRecordBytes, StorageError> {
    let (encoding, bytes) = crate::codec::decode_record_blob(column).ok_or_else(|| {
        StorageError::Corruption("stored LND record is empty or has unknown encoding".to_owned())
    })?;
    Ok(LndRecordBytes {
        encoding,
        bytes: bytes.into_owned(),
    })
}

pub(super) fn record_table(kind: LndRecordKind) -> (&'static str, &'static str, Option<i64>) {
    match kind {
        LndRecordKind::Invoices => ("ln_invoices", "state", None),
        LndRecordKind::Payments => ("ln_payments", "state", None),
        LndRecordKind::Forwards => ("ln_forwards", "state", None),
        LndRecordKind::Channels(state) => ("ln_channels", "state", Some(state.code())),
        LndRecordKind::AllChannels => ("ln_channels", "state", None),
        LndRecordKind::ChannelMoves => ("ln_channel_moves", "kind", None),
        LndRecordKind::ChainMoves => ("ln_chain_moves", "kind", Some(0)),
        LndRecordKind::WalletOutputs => ("ln_chain_moves", "kind", Some(1)),
    }
}

impl SqliteStorage {
    #[doc = "Reads up to `limit` records of `kind` ordered by provider id, after `after` when given."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a `limit` of zero or above the archive page maximum, and malformed stored records."]
    pub fn lnd_records_page(
        &self,
        connection_id: ConnectionId,
        kind: LndRecordKind,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<Vec<StoredLndRecord>, StorageError> {
        self.records_page(connection_id, kind, after, limit, None, false)
    }

    #[doc = "Reads up to `limit` records of `kind` ordered by `(LENGTH(provider_id), provider_id)` for natural index sorting."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a `limit` of zero or above the archive page maximum, and malformed stored records."]
    pub fn lnd_records_browse_page(
        &self,
        connection_id: ConnectionId,
        kind: LndRecordKind,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<Vec<StoredLndRecord>, StorageError> {
        self.records_page(connection_id, kind, after, limit, None, true)
    }

    #[doc = "Like [`Self::lnd_records_page`], but leaves out the invoices and payments whose movement exposes a"]
    #[doc = "payment-hash link key: the records that settle under a hash group rather than alone."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a `limit` of zero or above the archive page maximum, and malformed stored records."]
    pub fn lnd_unlinked_records_page(
        &self,
        connection_id: ConnectionId,
        kind: LndRecordKind,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Result<Vec<StoredLndRecord>, StorageError> {
        let origin = match kind {
            LndRecordKind::Invoices => Some(super::LN_INVOICE_ORIGIN),
            LndRecordKind::Payments => Some(super::LN_PAYMENT_ORIGIN),
            LndRecordKind::Forwards
            | LndRecordKind::Channels(_)
            | LndRecordKind::AllChannels
            | LndRecordKind::ChannelMoves
            | LndRecordKind::ChainMoves
            | LndRecordKind::WalletOutputs => None,
        };
        self.records_page(connection_id, kind, after, limit, origin, false)
    }

    #[doc = "Counts the connection's stored records of `kind`."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn lnd_record_count(
        &self,
        connection_id: ConnectionId,
        kind: LndRecordKind,
    ) -> Result<u64, StorageError> {
        let (table, column, state) = record_table(kind);
        let count: i64 = self
            .connection
            .query_row(
                &format!(
                    "SELECT count(*) FROM {table} WHERE connection_id = ?1 AND (?2 IS NULL OR {column} = ?2)"
                ),
                params![connection_blob(connection_id), state],
                |row| row.get(0),
            )
            .map_err(|error| map_sql_error("counting LND records", error))?;
        u64::try_from(count).map_err(StorageError::corrupt_because(
            "stored LND record count is out of range",
        ))
    }

    fn records_page(
        &self,
        connection_id: ConnectionId,
        kind: LndRecordKind,
        after: Option<&[u8]>,
        limit: usize,
        unlinked_origin: Option<u32>,
        natural_order: bool,
    ) -> Result<Vec<StoredLndRecord>, StorageError> {
        if limit == 0 {
            return Err(StorageError::InvalidInput(
                "archive page limit must be positive".to_owned(),
            ));
        }
        check_bound("archive page rows", MAX_PAGE_ROWS, limit)?;
        let (table, column, state) = record_table(kind);
        let unlinked_prefix =
            unlinked_origin
                .map(|origin| {
                    u8::try_from(origin).map(|byte| vec![byte]).map_err(
                        StorageError::invalid_because("movement origin code is out of byte range"),
                    )
                })
                .transpose()?;
        let (after_clause, order_clause) = if natural_order {
            (
                "(LENGTH(provider_id) > LENGTH(?2) OR (LENGTH(provider_id) = LENGTH(?2) AND provider_id > ?2))",
                "LENGTH(provider_id), provider_id",
            )
        } else {
            ("provider_id > ?2", "provider_id")
        };
        let mut statement = self
            .connection
            .prepare_cached(&format!(
                "SELECT provider_id, record FROM {table} WHERE connection_id = ?1 AND {after_clause} \
                 AND (?3 IS NULL OR {column} = ?3) AND (?5 IS NULL OR NOT EXISTS (SELECT 1 FROM movements m JOIN movement_link_keys k ON k.movement_key = m.movement_key \
                 WHERE m.connection_id = ?1 AND k.key_kind = {} AND m.movement_id = CAST(?5 || provider_id AS BLOB))) \
                 ORDER BY {order_clause} LIMIT ?4",
                super::movements::MovementLinkKind::PaymentHash.code()
            ))
            .map_err(|error| map_sql_error("reading LND records", error))?;
        let limit = i64::try_from(limit).map_err(StorageError::invalid_because(
            "archive page limit is out of range",
        ))?;
        let mut rows = statement
            .query(params![
                connection_blob(connection_id),
                after.unwrap_or_default(),
                state,
                limit,
                unlinked_prefix
            ])
            .map_err(|error| map_sql_error("reading LND records", error))?;
        let mut records = Vec::new();
        while let Some(row) = rows
            .next()
            .map_err(|error| map_sql_error("reading LND records", error))?
        {
            let column: Vec<u8> = row
                .get(1)
                .map_err(|error| map_sql_error("reading LND records", error))?;
            records.push(StoredLndRecord {
                provider_id: row
                    .get(0)
                    .map_err(|error| map_sql_error("reading LND records", error))?,
                record: decode_record(&column)?,
            });
        }
        Ok(records)
    }

    #[doc = "Reads the one record of `kind` with exactly this provider id, when stored."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or a malformed stored record."]
    pub fn lnd_record(
        &self,
        connection_id: ConnectionId,
        kind: LndRecordKind,
        provider_id: &[u8],
    ) -> Result<Option<StoredLndRecord>, StorageError> {
        let (table, column, state) = record_table(kind);
        let state = if matches!(
            kind,
            LndRecordKind::ChainMoves | LndRecordKind::WalletOutputs
        ) {
            state
        } else {
            None
        };
        let mut statement = self
            .connection
            .prepare_cached(&format!(
                "SELECT record FROM {table} WHERE connection_id = ?1 AND provider_id = ?2 AND (?3 IS NULL OR {column} = ?3)"
            ))
            .map_err(|error| map_sql_error("reading LND record", error))?;
        let column: Option<Vec<u8>> = statement
            .query_row(
                params![connection_blob(connection_id), provider_id, state],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| map_sql_error("reading LND record", error))?;
        column
            .map(|column| {
                Ok(StoredLndRecord {
                    provider_id: provider_id.to_vec(),
                    record: decode_record(&column)?,
                })
            })
            .transpose()
    }

    #[doc = "Reads stored records of `kind` whose provider id is in `provider_ids` in batched `IN` queries."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or a malformed stored record."]
    pub fn lnd_records_by_ids(
        &self,
        connection_id: ConnectionId,
        kind: LndRecordKind,
        provider_ids: &[&[u8]],
    ) -> Result<Vec<StoredLndRecord>, StorageError> {
        const CHUNK: usize = 500;
        if provider_ids.is_empty() {
            return Ok(Vec::new());
        }
        let (table, column, state) = record_table(kind);
        let state = if matches!(
            kind,
            LndRecordKind::ChainMoves | LndRecordKind::WalletOutputs
        ) {
            state
        } else {
            None
        };
        let connection = connection_blob(connection_id);
        let mut records = Vec::with_capacity(provider_ids.len());
        for chunk in provider_ids.chunks(CHUNK) {
            let placeholders = (0..chunk.len())
                .map(|index| format!("?{}", index.saturating_add(3)))
                .collect::<Vec<_>>()
                .join(",");
            let sql = format!(
                "SELECT provider_id, record FROM {table} WHERE connection_id = ?1 \
                 AND (?2 IS NULL OR {column} = ?2) AND provider_id IN ({placeholders})"
            );
            let mut statement = self
                .connection
                .prepare_cached(&sql)
                .map_err(|error| map_sql_error("reading LND records by id", error))?;
            let mut values = Vec::with_capacity(chunk.len().saturating_add(2));
            values.push(rusqlite::types::Value::Blob(connection.to_vec()));
            values.push(state.map_or(
                rusqlite::types::Value::Null,
                rusqlite::types::Value::Integer,
            ));
            for id in chunk {
                values.push(rusqlite::types::Value::Blob((*id).to_vec()));
            }
            let mut rows = statement
                .query(rusqlite::params_from_iter(values.iter()))
                .map_err(|error| map_sql_error("reading LND records by id", error))?;
            while let Some(row) = rows
                .next()
                .map_err(|error| map_sql_error("reading LND records by id", error))?
            {
                let provider_id: Vec<u8> = row
                    .get(0)
                    .map_err(|error| map_sql_error("reading LND records by id", error))?;
                let column: Vec<u8> = row
                    .get(1)
                    .map_err(|error| map_sql_error("reading LND records by id", error))?;
                records.push(StoredLndRecord {
                    provider_id,
                    record: decode_record(&column)?,
                });
            }
        }
        Ok(records)
    }

    #[doc = "Returns whether `connection_id` stores any archived Lightning or node chain records."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn has_node_archive_records(
        &self,
        connection_id: ConnectionId,
    ) -> Result<bool, StorageError> {
        has_node_archive_records_on(&self.connection, connection_id)
    }

    #[doc = "Returns the record wire encoding of stored LND records on `connection_id`, if any exist."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or a malformed stored record tag."]
    pub fn lnd_archive_encoding(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<LndRecordEncoding>, StorageError> {
        let column: Option<Vec<u8>> = self
            .connection
            .query_row(
                "SELECT record FROM ln_invoices WHERE connection_id=?1 \
                 UNION ALL SELECT record FROM ln_payments WHERE connection_id=?1 \
                 UNION ALL SELECT record FROM ln_forwards WHERE connection_id=?1 \
                 UNION ALL SELECT record FROM ln_channels WHERE connection_id=?1 \
                 LIMIT 1",
                params![connection_blob(connection_id)],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| map_sql_error("inspecting stored LND record encoding", error))?;
        column
            .map(|bytes| decode_record(&bytes).map(|record| record.encoding))
            .transpose()
    }
}

impl SqliteReadView {
    #[doc = "Returns whether `connection_id` stores any archived Lightning or node chain records."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn has_node_archive_records(
        &self,
        connection_id: ConnectionId,
    ) -> Result<bool, StorageError> {
        has_node_archive_records_on(&self.connection, connection_id)
    }
}

fn has_node_archive_records_on(
    connection: &rusqlite::Connection,
    connection_id: ConnectionId,
) -> Result<bool, StorageError> {
    connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM ln_invoices WHERE connection_id=?1 \
             UNION ALL SELECT 1 FROM ln_payments WHERE connection_id=?1 \
             UNION ALL SELECT 1 FROM ln_forwards WHERE connection_id=?1 \
             UNION ALL SELECT 1 FROM ln_channels WHERE connection_id=?1 \
             UNION ALL SELECT 1 FROM ln_channel_moves WHERE connection_id=?1 \
             UNION ALL SELECT 1 FROM ln_chain_moves WHERE connection_id=?1 \
             UNION ALL SELECT 1 FROM connection_transactions WHERE connection_id=?1)",
            params![connection_blob(connection_id)],
            |row| row.get(0),
        )
        .map_err(|error| map_sql_error("checking archived Lightning node records", error))
}
