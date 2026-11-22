#![doc = "Archives mapped Liquid wallet statements and supplies native Liquid accounting facts."]

mod candidate;
mod evidence;
mod hydrate;
mod model;
mod plan;
mod row;
mod wallet;

pub use crate::statement::chain_row::ChainCsvError as LiquidCsvError;
pub use model::{LiquidCsvPreview, LiquidCsvRequest, LiquidCsvRowPreview};

use clams_ledger::ConnectionId;
use clams_source::csv_mapping::{CsvLimits, CsvMappingDecodeError, decode_csv_rows};
use elements::BlockHash;
use serde::Serialize;

use crate::statement::{
    MAX_POLICY_BYTES, encode_bounded,
    import::{self, FileIdentity},
};
use crate::{Engine, EngineRead, StatementImportReceipt};

const SOURCE: &str = "liquid-csv-v1";
const LIMITS: CsvLimits = CsvLimits {
    max_bytes: clams_journal::statement::MAX_STATEMENT_ORIGINAL_BYTES,
    max_field_bytes: row::MAX_TRANSACTION_BYTES.saturating_mul(2),
    max_columns: 256,
};

#[derive(Serialize)]
struct Policy<'mapping> {
    context: Context,
    mapping: &'mapping clams_source::csv_mapping::CsvMapping,
}

#[derive(Serialize)]
struct Context {
    network: BlockHash,
}

impl EngineRead<'_> {
    #[doc = "Reads the already bound genesis of a Liquid connection, if known."]
    #[doc = "# Errors"]
    #[doc = "Returns storage or invalid saved-network failures."]
    pub fn liquid_csv_genesis(
        &self,
        connection: ConnectionId,
    ) -> Result<Option<BlockHash>, clams_storage_sqlite::api::StorageError> {
        self.view().liquid_genesis(connection)
    }
}

impl Engine {
    #[doc = "Previews Liquid CSV evidence offline and without changing the book."]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid file layouts, invalid wallet or mismatched network settings."]
    pub fn preview_liquid_csv(
        &self,
        request: &LiquidCsvRequest<'_>,
    ) -> Result<LiquidCsvPreview, LiquidCsvError> {
        let read = self.read()?;
        let wallet = wallet::Wallet::resolve(&read, request)?;
        let csv = decode(request)?;
        let rows = row::rows(&csv);
        let evidence = evidence::collect(&read, request, &rows, &wallet, false)?;
        Ok(LiquidCsvPreview {
            layout_index: csv.layout_index(),
            rows: plan::preview(&read, request, &rows, &wallet, &evidence)?,
        })
    }

    #[doc = "Imports one mapped Liquid CSV and its supported native blockchain facts atomically."]
    #[doc = "# Errors"]
    #[doc = "Returns layout, wallet, provider, storage or stale correction failures without partial writes."]
    pub fn import_liquid_csv(
        &mut self,
        request: &LiquidCsvRequest<'_>,
    ) -> Result<StatementImportReceipt, LiquidCsvError> {
        let policy = encode_bounded(
            &Policy {
                context: Context {
                    network: request.network,
                },
                mapping: request.mapping,
            },
            MAX_POLICY_BYTES,
        )?;
        let archive = import::archive(
            &FileIdentity {
                source: SOURCE,
                wallet: request.connection_id,
                policy_binding: &policy,
                original: request.bytes,
            },
            request.now_millis,
        );
        let read = self.read()?;
        let expected = read.root_info()?.data_revision;
        let previous = import::already_imported(&self.store, &archive.id)?;
        let replay = previous.is_some();
        if request.corrections.is_empty()
            && request.hydrate.is_none()
            && let Some(receipt) = previous
            && receipt.revision == expected
        {
            return Ok(receipt);
        }
        let wallet = wallet::Wallet::resolve(&read, request)?;
        let csv = decode(request)?;
        let rows = row::rows(&csv);
        let evidence =
            evidence::collect(&read, request, &rows, &wallet, request.hydrate.is_some())?;
        let (mut statement, checkpoint) = plan::prepare(
            &read,
            request,
            archive,
            (&rows, csv.layout_index()),
            &wallet,
            &evidence,
        )?;
        if replay && request.corrections.is_empty() {
            statement
                .events
                .retain(|event| event.expected_revision.is_some());
        }
        drop(read);
        Ok(import::commit_liquid(
            &mut self.store,
            statement,
            &checkpoint,
            expected,
        )?)
    }
}

fn decode<'a>(
    request: &LiquidCsvRequest<'a>,
) -> Result<clams_source::csv_mapping::CsvRows<'a>, LiquidCsvError> {
    request
        .mapping
        .require_fields(&["txid"])
        .map_err(CsvMappingDecodeError::Mapping)?;
    Ok(decode_csv_rows(request.bytes, request.mapping, LIMITS)?)
}

pub(crate) fn event_id(wallet: ConnectionId, txid: bitcoin::Txid) -> String {
    format!("{wallet}:liquid:{txid}")
}
