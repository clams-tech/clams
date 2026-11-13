#![doc = "Concurrent decoding view of one Esplora client."]

use bitcoin::{Txid, hashes::Hash as _};
use clams_esplora::Client;
use clams_source::esplora::{
    HistoryEntry, Limits, MAX_SCRIPT_HISTORY_PAGE_ENTRIES, Request, Response, ScriptHash,
    TransactionDetail, decode_response,
};
use clams_storage_sqlite::{ChainHeader, ChainTransaction, MAX_CHECKPOINT_ITEMS};

use super::{
    error::EsploraSyncError,
    fold::{History, observe},
    pool::{parallel_map, traced},
};

#[doc = "Concurrent, decoding view of one Esplora client."]
#[doc = ""]
#[doc = "Nothing here re-hashes transactions, checks header chains or asks for proofs."]
pub(super) struct Rpc<'a> {
    client: &'a Client,
    limits: Limits,
    in_flight: usize,
}

impl<'a> Rpc<'a> {
    pub(super) const fn new(
        client: &'a Client,
        max_response_bytes: usize,
        in_flight: usize,
    ) -> Self {
        Self {
            client,
            limits: Limits {
                max_payload_bytes: max_response_bytes,
                max_transaction_bytes: max_response_bytes,
            },
            in_flight,
        }
    }

    fn body(&self, request: &Request) -> Result<Vec<u8>, EsploraSyncError> {
        let response = self.client.fetch(request)?;
        if response.status != 200 {
            return Err(EsploraSyncError::Status {
                status: response.status,
            });
        }
        Ok(response.body)
    }

    fn decoded(&self, request: &Request) -> Result<Response, EsploraSyncError> {
        let body = self.body(request)?;
        Ok(decode_response(request, &body, self.limits)?.response)
    }

    pub(super) fn tip_hash(&self) -> Result<[u8; 32], EsploraSyncError> {
        let Response::TipHash(hash) = traced(1, || self.decoded(&Request::TipHash))? else {
            return Err(EsploraSyncError::Unexpected);
        };
        Ok(hash.to_byte_array())
    }

    pub(super) fn hash_at(&self, height: u32) -> Result<[u8; 32], EsploraSyncError> {
        let Response::BlockHash(hash) = traced(1, || self.decoded(&Request::BlockHash { height }))?
        else {
            return Err(EsploraSyncError::Unexpected);
        };
        Ok(hash.to_byte_array())
    }

    #[doc = "The provider's block hash at each of `heights`, requested concurrently."]
    pub(super) fn hashes_at(&self, heights: &[u32]) -> Result<Vec<[u8; 32]>, EsploraSyncError> {
        parallel_map(heights, self.in_flight, |height| self.hash_at(*height))
    }

    #[doc = "The tip as a consistent pair: its height, then the hash the provider has at that height."]
    pub(super) fn tip(&self) -> Result<ChainHeader, EsploraSyncError> {
        let Response::TipHeight(height) = traced(1, || self.decoded(&Request::TipHeight))? else {
            return Err(EsploraSyncError::Unexpected);
        };
        Ok(coordinates(height, self.hash_at(height)?))
    }

    #[doc = "Confirmed transaction counts of `scripts`, requested concurrently."]
    pub(super) fn counts(&self, scripts: &[&[u8]]) -> Result<Vec<u64>, EsploraSyncError> {
        parallel_map(scripts, self.in_flight, |script| {
            let request = Request::ScriptStats {
                script_hash: ScriptHash::from_script(bitcoin::Script::from_bytes(script)),
            };
            let Response::ScriptStats { tx_count } = self.decoded(&request)? else {
                return Err(EsploraSyncError::Unexpected);
            };
            Ok(tx_count)
        })
    }

    fn page(
        &self,
        script_hash: ScriptHash,
        last_seen: Option<Txid>,
    ) -> Result<Vec<HistoryEntry>, EsploraSyncError> {
        let Response::ScriptHistory(entries) = self.decoded(&Request::ScriptHistory {
            script_hash,
            last_seen,
        })?
        else {
            return Err(EsploraSyncError::Unexpected);
        };
        Ok(entries)
    }

    #[doc = "Pages one script's confirmed history newest first with the provider's `last_seen` cursor."]
    #[doc = ""]
    #[doc = "With `until`, paging stops at that transaction and `anchored` reports that it was found."]
    pub(super) fn history(
        &self,
        script: &[u8],
        until: Option<Txid>,
    ) -> Result<History, EsploraSyncError> {
        let script_hash = ScriptHash::from_script(bitcoin::Script::from_bytes(script));
        let mut entries = Vec::new();
        let mut last_seen = None;
        loop {
            let page = self.page(script_hash, last_seen)?;
            for row in &page {
                if Some(row.txid) == until {
                    return Ok(History {
                        entries,
                        anchored: true,
                    });
                }
                entries.extend(observe(row, script)?);
            }
            if entries.len() > MAX_CHECKPOINT_ITEMS {
                return Err(EsploraSyncError::LimitExceeded {
                    resource: "script history transactions",
                    limit: MAX_CHECKPOINT_ITEMS,
                    actual: entries.len(),
                });
            }
            match page.last() {
                Some(tail) if page.len() >= MAX_SCRIPT_HISTORY_PAGE_ENTRIES => {
                    last_seen = Some(tail.txid);
                }
                _ => {
                    return Ok(History {
                        entries,
                        anchored: false,
                    });
                }
            }
        }
    }

    #[doc = "Pages the histories of `scripts` concurrently, one script per request chain."]
    pub(super) fn histories(
        &self,
        scripts: &[(&[u8], Option<Txid>)],
    ) -> Result<Vec<History>, EsploraSyncError> {
        parallel_map(scripts, self.in_flight, |(script, until)| {
            self.history(script, *until)
        })
    }

    #[doc = "Fetches the consensus bytes of each txid once, concurrently."]
    pub(super) fn transactions(
        &self,
        txids: &[Txid],
    ) -> Result<Vec<ChainTransaction>, EsploraSyncError> {
        parallel_map(txids, self.in_flight, |txid| {
            Ok(ChainTransaction {
                txid: *txid,
                bytes: self.body(&Request::Transaction { txid: *txid })?,
            })
        })
    }

    #[doc = "Fetches the provider's transaction object of each txid once, concurrently."]
    pub(super) fn details(
        &self,
        txids: &[Txid],
    ) -> Result<Vec<TransactionDetail>, EsploraSyncError> {
        parallel_map(txids, self.in_flight, |txid| {
            let Response::TransactionDetail(detail) =
                self.decoded(&Request::TransactionDetail { txid: *txid })?
            else {
                return Err(EsploraSyncError::Unexpected);
            };
            Ok(detail)
        })
    }
}

pub(super) fn coordinates(height: u32, hash: [u8; 32]) -> ChainHeader {
    ChainHeader {
        height,
        hash,
        time: 0,
        header: None,
    }
}
