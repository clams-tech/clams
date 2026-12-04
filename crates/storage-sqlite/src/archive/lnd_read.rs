#![doc = r" Resume positions and open invoice indexes read from the stored LND cursors."]

use crate::api::StorageError;
use clams_ledger::ConnectionId;
use rusqlite::params;

use super::{
    chain_checkpoint::SourceCursor,
    lnd_cursor::{
        LND_FORWARD_STREAM, LND_INVOICE_STREAM, LND_PAYMENT_STREAM, LND_SYNC_STREAM,
        LND_TRANSACTION_STREAM, LndForwardCursor, LndInvoiceCursor, LndPaymentCursor, LndSyncMark,
        LndTransactionCursor,
    },
    lnd_records::{LndInvoiceState, LndPaymentState},
};
use crate::SqliteStorage;
use crate::codec::{connection_blob, map_sql_error};

#[doc = "Where the next LND sync starts, read from the archive alone."]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LndResume {
    #[doc = "Invoice cursor."]
    pub invoices: LndInvoiceCursor,
    #[doc = "Payment cursor."]
    pub payments: LndPaymentCursor,
    #[doc = "Forward cursor."]
    pub forwards: LndForwardCursor,
    #[doc = "Wallet transaction cursor."]
    pub transactions: LndTransactionCursor,
    #[doc = "Completion time of the last sync that reached the end of every stream."]
    pub completed_at: Option<u64>,
    #[doc = "Lowest payment index among payments still in flight; reads restart just before it."]
    pub pending_payment_index: Option<u64>,
}

impl LndResume {
    #[doc = "Where a full resync continues from the cursors it holds in memory; a stream it has not reached starts from zero."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on a malformed cursor."]
    pub fn from_cursors(cursors: &[SourceCursor]) -> Result<Self, StorageError> {
        Self::decode(|stream| {
            Ok(cursors
                .iter()
                .find(|cursor| cursor.stream == stream)
                .map(|cursor| cursor.cursor.clone()))
        })
    }

    fn decode(
        cursor: impl Fn(&str) -> Result<Option<Vec<u8>>, StorageError>,
    ) -> Result<Self, StorageError> {
        Ok(Self {
            invoices: cursor(LND_INVOICE_STREAM)?
                .map(|bytes| LndInvoiceCursor::decode(&bytes))
                .transpose()?
                .unwrap_or_default(),
            payments: cursor(LND_PAYMENT_STREAM)?
                .map(|bytes| LndPaymentCursor::decode(&bytes))
                .transpose()?
                .unwrap_or_default(),
            forwards: cursor(LND_FORWARD_STREAM)?
                .map(|bytes| LndForwardCursor::decode(&bytes))
                .transpose()?
                .unwrap_or_default(),
            transactions: cursor(LND_TRANSACTION_STREAM)?
                .map(|bytes| LndTransactionCursor::decode(&bytes))
                .transpose()?
                .unwrap_or_default(),
            completed_at: cursor(LND_SYNC_STREAM)?
                .map(|bytes| LndSyncMark::decode(&bytes))
                .transpose()?
                .map(|mark| mark.completed_at),
            pending_payment_index: None,
        })
    }
}

impl SqliteStorage {
    #[doc = "Loads the stored LND cursors and the oldest in-flight payment index."]
    #[doc = ""]
    #[doc = "A stream with no stored cursor starts from zero."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors or a malformed stored cursor."]
    pub fn read_lnd_resume(&self, connection_id: ConnectionId) -> Result<LndResume, StorageError> {
        let mut resume = LndResume::decode(|stream| self.stream_cursor(connection_id, stream))?;
        resume.pending_payment_index = self.lowest_index(
            connection_id,
            "ln_payments",
            &format!(
                "state IN ({}) AND provider_index IS NOT NULL",
                LndPaymentState::IN_FLIGHT_CODES
            ),
        )?;
        Ok(resume)
    }

    #[doc = "Add indexes of the stored invoices still open or accepted, ascending."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn read_lnd_open_invoice_indexes(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Vec<u64>, StorageError> {
        self.read_state_indexes(
            connection_id,
            "ln_invoices",
            LndInvoiceState::OPEN_CODES,
            "reading open LND invoices",
        )
    }

    #[doc = "Provider indexes of the stored payments still in flight, ascending."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails on database errors."]
    pub fn read_lnd_in_flight_payment_indexes(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Vec<u64>, StorageError> {
        self.read_state_indexes(
            connection_id,
            "ln_payments",
            LndPaymentState::IN_FLIGHT_CODES,
            "reading in-flight LND payments",
        )
    }

    fn read_state_indexes(
        &self,
        connection_id: ConnectionId,
        table: &'static str,
        state_codes: &str,
        operation: &'static str,
    ) -> Result<Vec<u64>, StorageError> {
        let mut statement = self
            .connection
            .prepare_cached(&format!(
                "SELECT provider_index FROM {table} WHERE connection_id = ?1 AND state IN ({state_codes}) AND provider_index IS NOT NULL ORDER BY provider_index"
            ))
            .map_err(|error| map_sql_error(operation, error))?;
        statement
            .query_map(params![connection_blob(connection_id)], |row| row.get(0))
            .and_then(Iterator::collect)
            .map_err(|error| map_sql_error(operation, error))
    }

    pub(super) fn stream_cursor(
        &self,
        connection_id: ConnectionId,
        stream: &str,
    ) -> Result<Option<Vec<u8>>, StorageError> {
        self.source_cursor(connection_id, stream)
    }

    fn lowest_index(
        &self,
        connection_id: ConnectionId,
        table: &'static str,
        condition: &str,
    ) -> Result<Option<u64>, StorageError> {
        self.connection
            .query_row(
                &format!(
                    "SELECT min(provider_index) FROM {table} WHERE connection_id = ?1 AND {condition}"
                ),
                params![connection_blob(connection_id)],
                |row| row.get(0),
            )
            .map_err(|error| map_sql_error("reading pending LND index", error))
    }
}
