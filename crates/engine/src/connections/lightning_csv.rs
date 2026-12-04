#![doc = "Offline import and archive selection for mapped Lightning node records."]

pub(crate) mod archive;
mod rows;

use crate::{Engine, ProjectionError};
use bitcoin::Network;
use clams_ledger::ConnectionId;
use clams_source::csv_mapping::{CsvLimits, CsvMapping, CsvMappingDecodeError, decode_csv_rows};
use clams_storage_sqlite::SqliteStore;
use clams_storage_sqlite::api::{ConnectionKind, ConnectionState, StorageError};
use serde::Serialize;
use thiserror::Error;

#[doc = "Recovery guidance for a mapped channel's incomplete lifecycle evidence."]
pub(crate) const LIFECYCLE_REVIEW: &str = "The channel CSV identifies the funding outpoint and any reported closing transaction. Import the confirmed transaction and its input prevouts under the owned Bitcoin wallet. For funding, set that wallet's bitcoin.funding policy with the funding keys, contributions or funder and push, party ownership, complete spend evidence, and fee allocation. For a cooperative close, use bitcoin.closing with both final balances, payout scripts, fee terms, and party ownership. Configure the connection policy fields and process journals. Force-close commitment outputs and sweeps require native node claim evidence.";

#[doc = "One CSV file and its explicit original node and chain ownership."]
#[non_exhaustive]
#[derive(Debug)]
pub struct LightningCsvImportRequest<'a> {
    #[doc = "Active Custom connection that owns the exported Lightning node."]
    pub connection_id: ConnectionId,
    #[doc = "Bitcoin network the node uses; fixed on first import."]
    pub network: Network,
    #[doc = "The original CSV bytes to map, within the statement byte bound."]
    pub original: &'a [u8],
    #[doc = "How to read this file's headers, fields and values."]
    pub mapping: &'a CsvMapping,
}

impl<'a> LightningCsvImportRequest<'a> {
    #[doc = "Builds an offline Lightning CSV import request."]
    #[must_use]
    pub const fn new(
        connection_id: ConnectionId,
        network: Network,
        original: &'a [u8],
        mapping: &'a CsvMapping,
    ) -> Self {
        Self {
            connection_id,
            network,
            original,
            mapping,
        }
    }
}

#[doc = "The outcome of mapping or storing offline Lightning records."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct LightningCsvReceipt {
    #[doc = "Rows mapped successfully, including inactive payments and invoices."]
    pub records: usize,
    #[doc = "Whether the import changed the archive; preview returns false."]
    pub changed: bool,
    #[doc = "Rows that need further evidence before they can post."]
    pub reviews: usize,
}

#[doc = "Read-only inspection of the typed records interpreted from an export."]
#[non_exhaustive]
#[derive(Debug, Serialize)]
pub struct LightningCsvPreview {
    #[serde(flatten)]
    receipt: LightningCsvReceipt,
    #[doc = "Zero-based index of the mapping layout selected by the CSV header."]
    pub layout_index: usize,
    #[doc = "Mapped records in source-file order."]
    pub rows: Vec<LightningCsvPreviewRow>,
}

#[doc = "One interpreted source record with its CSV position and known missing evidence."]
#[non_exhaustive]
#[derive(Debug, Serialize)]
pub struct LightningCsvPreviewRow {
    #[doc = "One-based CSV data row."]
    pub row_number: u64,
    #[doc = "The interpreted record."]
    pub record: clams_source::lightning_csv::Record,
    #[doc = "Why additional evidence is required before the row can post."]
    pub review: Option<&'static str>,
}

#[doc = "An offline Lightning CSV import was rejected before publication."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum LightningCsvImportError {
    #[doc = "The connection is incompatible, or the same source identity appears twice in this file."]
    #[error("{0}")]
    Invalid(&'static str),
    #[doc = "The row repeats an earlier source identity in the same file."]
    #[error("Lightning CSV data row {0} repeats a source record identity")]
    Duplicate(u64),
    #[doc = "The CSV or the layout does not decode."]
    #[error(transparent)]
    Csv(#[from] CsvMappingDecodeError),
    #[doc = "A source row omits required facts or fields are invalid."]
    #[error(transparent)]
    Row(#[from] clams_source::lightning_csv::RowError),
    #[doc = "Encoding a typed Lightning record failed."]
    #[error(transparent)]
    Encode(#[from] serde_json::Error),
    #[doc = "The archive rejected the checkpoint or could not be read."]
    #[error(transparent)]
    Storage(#[from] StorageError),
}

impl Engine {
    #[doc = "Validates and maps a Lightning CSV file without writing its records."]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid source data, connection or network."]
    pub fn preview_lightning_csv(
        &self,
        request: &LightningCsvImportRequest<'_>,
    ) -> Result<LightningCsvPreview, LightningCsvImportError> {
        let mut rows = Vec::new();
        let document = decode(self, request)?;
        let (receipt, _) = rows::prepare(&document, Some(&mut rows))?;
        Ok(LightningCsvPreview {
            receipt,
            layout_index: document.layout_index(),
            rows,
        })
    }

    #[doc = "Atomically imports the latest answers for the source identities in a Lightning CSV file."]
    #[doc = "Replaces the connection's previous Lightning CSV records, withdrawing rows omitted from this export."]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid source data, connection, network or failed archive writes."]
    pub fn import_lightning_csv(
        &mut self,
        request: &LightningCsvImportRequest<'_>,
    ) -> Result<LightningCsvReceipt, LightningCsvImportError> {
        let (mut receipt, records) = rows::prepare(&decode(self, request)?, None)?;
        let written =
            self.store
                .write_lightning_csv(request.connection_id, request.network, &records)?;
        receipt.changed = written.records != 0 || written.cursors != 0;
        Ok(receipt)
    }
}

fn decode<'mapping>(
    engine: &Engine,
    request: &LightningCsvImportRequest<'mapping>,
) -> Result<clams_source::csv_mapping::CsvRows<'mapping>, LightningCsvImportError> {
    let read = engine.read()?;
    let active = read
        .connection(request.connection_id)?
        .is_some_and(|record| {
            record.kind == ConnectionKind::Custom && record.state == ConnectionState::Active
        });
    if !active {
        return Err(LightningCsvImportError::Invalid(
            "Lightning CSV requires an active Custom connection",
        ));
    }
    if engine
        .store
        .custom_import_network(request.connection_id)?
        .is_some_and(|network| network != request.network)
    {
        return Err(LightningCsvImportError::Invalid(
            "Lightning CSV network differs from the connection's existing imports",
        ));
    }
    Ok(decode_csv_rows(
        request.original,
        request.mapping,
        CsvLimits {
            max_bytes: clams_journal::statement::MAX_STATEMENT_ORIGINAL_BYTES,
            max_columns: 128,
            max_field_bytes: 16_384,
        },
    )?)
}

#[doc = "Reads the bound network while preparing accounting sources."]
pub(crate) fn projection_network(
    store: &SqliteStore,
    id: ConnectionId,
) -> Result<Option<Network>, ProjectionError> {
    if store
        .has_lightning_csv_records(id)
        .map_err(ProjectionError::SourceStorage)?
    {
        store
            .custom_import_network(id)
            .map_err(ProjectionError::SourceStorage)
    } else {
        Ok(None)
    }
}
