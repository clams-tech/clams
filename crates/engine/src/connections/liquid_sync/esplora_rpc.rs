#![doc = "Concurrent decoding view of one Liquid Esplora client."]

use std::thread;

use bitcoin::{Txid, hashes::Hash as _};
use clams_esplora::Client;
use clams_source::liquid_esplora::{
    HistoryEntry, Limits, MAX_SCRIPT_HISTORY_PAGE_ENTRIES, Request, Response, ScriptHash,
    decode_response,
};
use clams_storage_sqlite::{LiquidHeader, MAX_CHECKPOINT_ITEMS};

use super::{error::LiquidSyncError, provider::ScriptHistory};

#[doc = "Requests in flight at once on one Esplora session."]
pub(super) const IN_FLIGHT: usize = 8;

#[doc = "Concurrent, decoding view of one Liquid Esplora client."]
#[doc = ""]
#[doc = "Nothing here re-hashes transactions, checks header chains or asks for proofs."]
pub(super) struct EsploraRpc<'a> {
    client: &'a Client,
    limits: Limits,
}

fn elements_txid(txid: Txid) -> elements::Txid {
    elements::hashes::Hash::from_byte_array(txid.to_byte_array())
}

fn archive_txid(txid: elements::Txid) -> Txid {
    Txid::from_byte_array(elements::hashes::Hash::to_byte_array(txid))
}

fn script_hash(script: &[u8]) -> ScriptHash {
    ScriptHash::from_script(&elements::Script::from(script.to_vec()))
}

#[doc = "Runs `work` on every item, at most `IN_FLIGHT` at a time, and returns results in item order."]
fn wave_map<I: Sync, O: Send>(
    items: &[I],
    work: impl Fn(&I) -> Result<O, LiquidSyncError> + Sync,
) -> Result<Vec<O>, LiquidSyncError> {
    let mut output = Vec::with_capacity(items.len());
    for wave in items.chunks(IN_FLIGHT) {
        let results: Vec<Result<O, LiquidSyncError>> = thread::scope(|scope| {
            let handles: Vec<_> = wave.iter().map(|item| scope.spawn(|| work(item))).collect();
            handles
                .into_iter()
                .map(|handle| {
                    handle
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
                })
                .collect()
        });
        for result in results {
            output.push(result?);
        }
    }
    Ok(output)
}

#[doc = "Change key of a script: its confirmed count, then the newest confirmed txid when known."]
fn status(count: u64, newest: Option<Txid>) -> Option<Vec<u8>> {
    if count == 0 {
        return None;
    }
    let mut key = count.to_be_bytes().to_vec();
    key.extend(newest.map(Txid::to_byte_array).unwrap_or_default());
    Some(key)
}

impl<'a> EsploraRpc<'a> {
    pub(super) const fn new(client: &'a Client, max_response_bytes: usize) -> Self {
        Self {
            client,
            limits: Limits {
                max_payload_bytes: max_response_bytes,
                max_transaction_bytes: max_response_bytes,
            },
        }
    }

    fn body(&self, request: &Request) -> Result<Vec<u8>, LiquidSyncError> {
        let response = self.client.fetch_liquid(request)?;
        if response.status != 200 {
            return Err(LiquidSyncError::Status {
                status: response.status,
            });
        }
        Ok(response.body)
    }

    fn decoded(&self, request: &Request) -> Result<Response, LiquidSyncError> {
        let body = self.body(request)?;
        Ok(decode_response(request, &body, self.limits)?.response)
    }

    pub(super) fn tip_hash(&self) -> Result<[u8; 32], LiquidSyncError> {
        let Response::TipHash(hash) = self.decoded(&Request::TipHash)? else {
            return Err(LiquidSyncError::Rejected);
        };
        Ok(elements::hashes::Hash::to_byte_array(hash))
    }

    pub(super) fn header_at(&self, height: u32) -> Result<LiquidHeader, LiquidSyncError> {
        let Response::BlockHash(hash) = self.decoded(&Request::BlockHash { height })? else {
            return Err(LiquidSyncError::Rejected);
        };
        Ok(coordinates(
            height,
            elements::hashes::Hash::to_byte_array(hash),
            0,
        ))
    }

    #[doc = "The tip as a consistent pair: its height, then the hash the provider has at that height."]
    pub(super) fn tip(&self) -> Result<LiquidHeader, LiquidSyncError> {
        let Response::TipHeight(height) = self.decoded(&Request::TipHeight)? else {
            return Err(LiquidSyncError::Rejected);
        };
        self.header_at(height)
    }

    #[doc = "Confirmed-count change keys of `scripts`, requested concurrently."]
    pub(super) fn counts(
        &self,
        scripts: &[&[u8]],
    ) -> Result<Vec<Option<Vec<u8>>>, LiquidSyncError> {
        wave_map(scripts, |script| {
            let Response::ScriptStats { tx_count } = self.decoded(&Request::ScriptStats {
                script_hash: script_hash(script),
            })?
            else {
                return Err(LiquidSyncError::Rejected);
            };
            Ok(status(tx_count, None))
        })
    }

    fn page(
        &self,
        script_hash: ScriptHash,
        last_seen: Option<elements::Txid>,
    ) -> Result<Vec<HistoryEntry>, LiquidSyncError> {
        let Response::ScriptHistory(entries) = self.decoded(&Request::ScriptHistory {
            script_hash,
            last_seen,
        })?
        else {
            return Err(LiquidSyncError::Rejected);
        };
        Ok(entries)
    }

    #[doc = "Pages one script's confirmed history newest first with the provider's `last_seen` cursor."]
    fn history(&self, script: &[u8]) -> Result<ScriptHistory, LiquidSyncError> {
        let hash = script_hash(script);
        let mut rows = Vec::new();
        let mut last_seen = None;
        loop {
            let page = self.page(hash, last_seen)?;
            let tail = page.last().map(|row| row.txid);
            let full = page.len() >= MAX_SCRIPT_HISTORY_PAGE_ENTRIES;
            rows.extend(page);
            if rows.len() > MAX_CHECKPOINT_ITEMS {
                return Err(LiquidSyncError::LimitExceeded {
                    resource: "script history transactions",
                    limit: MAX_CHECKPOINT_ITEMS,
                    actual: rows.len(),
                });
            }
            match tail {
                Some(tail) if full => last_seen = Some(tail),
                _ => break,
            }
        }
        let mut confirmed = Vec::with_capacity(rows.len());
        let mut coords = Vec::with_capacity(rows.len());
        for row in &rows {
            let (Some(height), Some(hash), Some(time)) = (
                row.status.block_height,
                row.status.block_hash,
                row.status.block_time,
            ) else {
                return Err(LiquidSyncError::Rejected);
            };
            if !row.status.confirmed {
                return Err(LiquidSyncError::Rejected);
            }
            confirmed.push((archive_txid(row.txid), height));
            coords.push(coordinates(
                height,
                elements::hashes::Hash::to_byte_array(hash),
                u32::try_from(time)?,
            ));
        }
        let newest = confirmed.first().map(|(txid, _)| *txid);
        Ok(ScriptHistory {
            status: status(u64::try_from(confirmed.len())?, newest),
            confirmed,
            coords,
        })
    }

    #[doc = "Pages the histories of `scripts` concurrently, one script per request chain."]
    pub(super) fn histories(
        &self,
        scripts: &[&[u8]],
    ) -> Result<Vec<ScriptHistory>, LiquidSyncError> {
        wave_map(scripts, |script| self.history(script))
    }

    pub(super) fn confirmations(
        &self,
        txids: &[Txid],
    ) -> Result<std::collections::BTreeMap<Txid, LiquidHeader>, LiquidSyncError> {
        let rows = wave_map(txids, |txid| {
            let request = Request::TransactionStatus {
                txid: elements_txid(*txid),
            };
            let response = self.client.fetch_liquid(&request)?;
            match response.status {
                404 => return Ok(None),
                200 => {}
                status => return Err(LiquidSyncError::Status { status }),
            }
            let Response::TransactionStatus(status) =
                decode_response(&request, &response.body, self.limits)?.response
            else {
                return Err(LiquidSyncError::Rejected);
            };
            if !status.confirmed {
                return Ok(None);
            }
            let (Some(height), Some(hash), Some(time)) =
                (status.block_height, status.block_hash, status.block_time)
            else {
                return Err(LiquidSyncError::Rejected);
            };
            Ok(Some((
                *txid,
                coordinates(height, hash.to_byte_array(), u32::try_from(time)?),
            )))
        })?;
        Ok(rows.into_iter().flatten().collect())
    }

    #[doc = "Fetches the consensus bytes of each txid once, concurrently."]
    pub(super) fn transactions(
        &self,
        txids: &[Txid],
    ) -> Result<Vec<(Txid, Vec<u8>)>, LiquidSyncError> {
        wave_map(txids, |txid| {
            Ok((
                *txid,
                self.body(&Request::Transaction {
                    txid: elements_txid(*txid),
                })?,
            ))
        })
    }
}

fn coordinates(height: u32, hash: [u8; 32], time: u32) -> LiquidHeader {
    LiquidHeader {
        height,
        hash,
        time,
        header: None,
    }
}
