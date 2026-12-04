#![doc = "The request, preview and safe failures of a mapped Bitcoin CSV import."]

use bitcoin::{BlockHash, Network, Txid};
use clams_ledger::{ConnectionId, OnchainSourceId};
use clams_source::csv_mapping::CsvMapping;
use std::collections::BTreeMap;

use crate::StatementEventCorrection;

#[doc = "An explicitly mapped CSV belonging to a configured Bitcoin wallet."]
#[non_exhaustive]
#[derive(Debug)]
pub struct OnchainCsvRequest<'a> {
    #[doc = "Address, descriptor or xpub with ownership claims, or Custom for review-only evidence."]
    pub connection_id: ConnectionId,
    #[doc = "Bitcoin network the file describes, which must match the connection."]
    pub network: Network,
    #[doc = "The original CSV bytes."]
    pub bytes: &'a [u8],
    #[doc = "The mapping from export headers to Bitcoin facts."]
    pub mapping: &'a CsvMapping,
    #[doc = "The caller's import time in Unix milliseconds."]
    pub now_millis: i64,
    #[doc = "Explicitly selected, registered Bitcoin source for missing chain facts."]
    pub hydrate: Option<OnchainSourceId>,
    #[doc = "Current revisions of events the caller authorizes replacing."]
    pub corrections: &'a [StatementEventCorrection],
}

impl<'a> OnchainCsvRequest<'a> {
    #[doc = "Creates a mapped Bitcoin CSV request with no hydration source or corrections."]
    #[must_use]
    pub const fn new(
        connection_id: ConnectionId,
        network: Network,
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

    #[doc = "Selects a registered Bitcoin source for missing transaction hydration."]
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

#[doc = "The mapped Bitcoin CSV rows inspected offline."]
#[non_exhaustive]
#[derive(Debug, serde::Serialize)]
pub struct OnchainCsvPreview {
    #[doc = "Index of the matching layout in the supplied mapping."]
    pub layout_index: usize,
    #[doc = "Mapped rows in input order."]
    pub rows: Vec<OnchainCsvRowPreview>,
}

#[doc = "An offline view of one mapped Bitcoin CSV row."]
#[non_exhaustive]
#[derive(Debug, serde::Serialize)]
pub struct OnchainCsvRowPreview {
    #[doc = "One-based data row number."]
    pub row_number: u64,
    #[doc = "Identity of the mapped consensus transaction, or the exported txid when bytes are absent."]
    pub txid: Option<Txid>,
    #[doc = "Confirmed Bitcoin block hash, when mapped or available locally."]
    pub block_hash: Option<BlockHash>,
    #[doc = "Confirmed block height, when mapped or available locally."]
    pub block_height: Option<u32>,
    #[doc = "Confirmed block time in Unix seconds, when mapped or available locally."]
    pub block_time: Option<u32>,
    #[doc = "Exact mapped or locally retained previous output amounts in sats, keyed by `txid:vout`."]
    pub prevouts: BTreeMap<String, u64>,
    #[doc = "Exact output amounts in sats, in output index order when transaction bytes are known."]
    pub outputs: Vec<u64>,
    #[doc = "Why the row currently lacks facts needed for native accounting."]
    pub review: Option<String>,
}
