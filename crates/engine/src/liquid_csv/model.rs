#![doc = "Inputs, previews and sanitized failures of a mapped Liquid CSV."]

use clams_ledger::{ConnectionId, OnchainSourceId};
use clams_source::csv_mapping::CsvMapping;
use elements::{BlockHash, Txid};

use crate::StatementEventCorrection;

#[doc = "An explicitly mapped CSV belonging to an active Liquid descriptor connection."]
#[non_exhaustive]
#[derive(Debug)]
pub struct LiquidCsvRequest<'a> {
    #[doc = "Configured wallet whose derived scripts establish ownership."]
    pub connection_id: ConnectionId,
    #[doc = "Explicit genesis block hash, which must agree with any retained network."]
    pub network: BlockHash,
    #[doc = "The original CSV bytes."]
    pub bytes: &'a [u8],
    #[doc = "The mapping from export headers to Liquid facts."]
    pub mapping: &'a CsvMapping,
    #[doc = "The import time in Unix milliseconds."]
    pub now_millis: i64,
    #[doc = "Explicitly selected Liquid source already assigned to the wallet."]
    pub hydrate: Option<OnchainSourceId>,
    #[doc = "Current revisions of events the caller authorizes correcting."]
    pub corrections: &'a [StatementEventCorrection],
}

impl<'a> LiquidCsvRequest<'a> {
    #[doc = "Creates a mapped Liquid CSV request with no hydration source or corrections."]
    #[must_use]
    pub const fn new(
        connection_id: ConnectionId,
        network: BlockHash,
        bytes: &'a [u8],
        mapping: &'a CsvMapping,
        now_millis: i64,
    ) -> Self {
        Self {
            connection_id,
            network,
            bytes,
            mapping,
            now_millis,
            hydrate: None,
            corrections: &[],
        }
    }

    #[doc = "Selects a registered Liquid source for missing transaction hydration."]
    #[must_use]
    pub const fn with_hydrate(mut self, hydrate: Option<OnchainSourceId>) -> Self {
        self.hydrate = hydrate;
        self
    }

    #[doc = "Authorizes replacing previously imported events matching `corrections`."]
    #[must_use]
    pub const fn with_corrections(mut self, corrections: &'a [StatementEventCorrection]) -> Self {
        self.corrections = corrections;
        self
    }
}

#[doc = "The results of mapping the Liquid CSV without writes or provider requests."]
#[non_exhaustive]
#[derive(Debug, serde::Serialize)]
pub struct LiquidCsvPreview {
    #[doc = "Index of the mapping layout selected by the file header."]
    pub layout_index: usize,
    #[doc = "Mapped rows in original order."]
    pub rows: Vec<LiquidCsvRowPreview>,
}

#[doc = "An offline view of the retained and missing native Liquid evidence."]
#[non_exhaustive]
#[derive(Debug, serde::Serialize)]
pub struct LiquidCsvRowPreview {
    #[doc = "One-based CSV data row."]
    pub row_number: u64,
    #[doc = "Identity of the mapped consensus transaction, or the exported txid when bytes are absent."]
    pub txid: Option<Txid>,
    #[doc = "Whether consensus bytes were supplied or found in the local Liquid archive."]
    pub transaction_available: bool,
    #[doc = "Confirmed Liquid block height when available."]
    pub block_height: Option<u32>,
    #[doc = "Why the row needs review or the native planner will leave owned values unknown."]
    pub review: Option<String>,
}
