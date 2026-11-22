#![doc = "Archives mapped Bitcoin CSVs and supplies confirmed transactions to native journal processing."]

mod checkpoint;
mod hydrate;
mod model;
mod plan;
mod row;
mod wallet;

pub use crate::statement::chain_row::ChainCsvError as OnchainCsvError;
pub use model::{OnchainCsvPreview, OnchainCsvRequest, OnchainCsvRowPreview};

use clams_source::csv_mapping::{CsvLimits, CsvMapping, decode_csv_rows};
use serde::{Deserialize, Serialize};

use crate::statement::{
    MAX_POLICY_BYTES, encode_bounded,
    import::{self, FileIdentity},
};
use crate::{Engine, StatementImportReceipt};

pub(crate) const SOURCE: &str = "onchain-csv-v1";
const CSV_LIMITS: CsvLimits = CsvLimits {
    max_bytes: clams_journal::statement::MAX_STATEMENT_ORIGINAL_BYTES,
    max_field_bytes: clams_bitcoin::MAX_TRANSACTION_BYTES.saturating_mul(2),
    max_columns: 256,
};

#[derive(Serialize, Deserialize)]
pub(crate) struct Policy {
    pub(crate) context: PolicyContext,
    mapping: CsvMapping,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct PolicyContext {
    pub(crate) network: bitcoin::Network,
}

impl Engine {
    #[doc = "Checks the wallet and previews mapped Bitcoin CSV rows offline."]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid mappings, malformed CSV and unknown or mismatched wallet settings."]
    pub fn preview_onchain_csv(
        &self,
        request: &OnchainCsvRequest<'_>,
    ) -> Result<OnchainCsvPreview, OnchainCsvError> {
        let read = self.read()?;
        let wallet = wallet::Wallet::resolve(&read, request)?;
        let csv = decode_csv_rows(request.bytes, request.mapping, CSV_LIMITS)?;
        let rows = plan::inspect(&read, request, &row::rows(&csv), wallet)?;
        Ok(OnchainCsvPreview {
            layout_index: csv.layout_index(),
            rows,
        })
    }

    #[doc = "Imports a mapped Bitcoin CSV and any authorized native chain facts in one commit."]
    #[doc = "Retry a review after syncing the wallet, or select its source to hydrate missing facts."]
    #[doc = "# Errors"]
    #[doc = "Returns mapping, wallet, provider, correction or storage failures without a partial import."]
    pub fn import_onchain_csv(
        &mut self,
        request: &OnchainCsvRequest<'_>,
    ) -> Result<StatementImportReceipt, OnchainCsvError> {
        let policy_binding = encode_bounded(
            &Policy {
                context: PolicyContext {
                    network: request.network,
                },
                mapping: request.mapping.clone(),
            },
            MAX_POLICY_BYTES,
        )?;
        let identity = FileIdentity {
            source: SOURCE,
            wallet: request.connection_id,
            policy_binding: &policy_binding,
            original: request.bytes,
        };
        let archive = import::archive(&identity, request.now_millis);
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
        let csv = decode_csv_rows(request.bytes, request.mapping, CSV_LIMITS)?;
        let (mut statement, chain) = plan::prepare(
            &read,
            request,
            archive,
            &row::rows(&csv),
            wallet,
            csv.layout_index(),
        )?;
        if replay && request.corrections.is_empty() {
            statement
                .events
                .retain(|event| event.expected_revision.is_some());
        }
        drop(read);
        Ok(import::commit_onchain(
            &mut self.store,
            statement,
            &chain,
            expected,
        )?)
    }
}

#[doc = "History coverage of a discovered chain archive or one populated by a mapped CSV."]
pub(crate) fn chain_history_coverage(
    store: &clams_storage_sqlite::SqliteStorage,
    connection: clams_ledger::ConnectionId,
) -> Result<
    Option<crate::connections::chain_archive::HistoryCoverage>,
    clams_storage_sqlite::api::StorageError,
> {
    use crate::connections::chain_archive::HistoryCoverage;
    if let Some(stored) = store.load_scan_frontier(connection)? {
        return Ok(Some(HistoryCoverage::of(stored.frontier.coverage)));
    }
    Ok(has_statement_transactions(store, connection)?.then_some(HistoryCoverage::Unasserted))
}

#[doc = "Whether a source has mapped statement history and confirmed chain rows."]
pub(crate) fn has_statement_transactions(
    store: &clams_storage_sqlite::SqliteStorage,
    connection: clams_ledger::ConnectionId,
) -> Result<bool, clams_storage_sqlite::api::StorageError> {
    Ok(store.statement_history_exists(connection)?
        && !store
            .connection_transactions_page(connection, None, 1)?
            .is_empty())
}
