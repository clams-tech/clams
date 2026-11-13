#![doc = "Pipelined decoding view of one Electrum client session."]

use bitcoin::{Txid, block::Header, consensus::serialize, hashes::Hash as _, hex::FromHex as _};
use clams_electrum::{Client, MAX_BATCH_REQUESTS, Response};
use clams_source::electrum::{
    HistoryEntry, Request, Response as Decoded, ScriptHash, decode_response, history_status,
};
use clams_storage_sqlite::{ChainHeader, ChainTransaction};

use super::error::ElectrumSyncError;

#[doc = "Pipelined, decoding view of one Electrum client session."]
#[doc = ""]
#[doc = "The session never re-hashes transactions, checks header chains or asks for proofs."]
pub(super) struct Rpc<'a> {
    client: &'a Client,
    max_response_bytes: usize,
}

pub(super) fn status_bytes(entries: &[HistoryEntry]) -> Result<Option<Vec<u8>>, ElectrumSyncError> {
    history_status(entries)
        .map(|status| decode_status(&status))
        .transpose()
}

fn decode_status(status: &str) -> Result<Vec<u8>, ElectrumSyncError> {
    Ok(Vec::<u8>::from_hex(status)?)
}

fn chain_header(height: u32, header: &Header) -> ChainHeader {
    ChainHeader {
        height,
        hash: header.block_hash().to_byte_array(),
        time: header.time,
        header: Some(serialize(header)),
    }
}

#[cfg(debug_assertions)]
fn fetch_traced(
    client: &Client,
    chunk: &[Request],
) -> Result<Vec<Response>, clams_electrum::Error> {
    let span = tracing::info_span!(
        target: "clams::diagnostics",
        "clams_operation",
        operation = "provider_fetch",
        stage = "acquire",
        provider = "electrum",
        outcome_class = tracing::field::Empty,
        work_items = u64::try_from(chunk.len()).unwrap_or(u64::MAX),
    );
    let answered = span.in_scope(|| client.fetch_many(chunk));
    span.record(
        "outcome_class",
        if answered.is_ok() {
            "succeeded"
        } else {
            "failed"
        },
    );
    answered
}

#[cfg(not(debug_assertions))]
fn fetch_traced(
    client: &Client,
    chunk: &[Request],
) -> Result<Vec<Response>, clams_electrum::Error> {
    client.fetch_many(chunk)
}

impl<'a> Rpc<'a> {
    pub(super) const fn new(client: &'a Client, max_response_bytes: usize) -> Self {
        Self {
            client,
            max_response_bytes,
        }
    }

    fn pipeline(&self, requests: &[Request]) -> Result<Vec<Response>, ElectrumSyncError> {
        let mut responses = Vec::with_capacity(requests.len());
        for chunk in requests.chunks(MAX_BATCH_REQUESTS) {
            let answered = fetch_traced(self.client, chunk)?;
            if answered.len() != chunk.len() {
                return Err(ElectrumSyncError::ResponseCount {
                    expected: chunk.len(),
                    actual: answered.len(),
                });
            }
            responses.extend(answered);
        }
        Ok(responses)
    }

    fn decoded(&self, response: &Response) -> Result<Decoded, ElectrumSyncError> {
        Ok(decode_response(&response.request, &response.body, self.max_response_bytes)?.response)
    }

    pub(super) fn tip(&self) -> Result<ChainHeader, ElectrumSyncError> {
        let responses = self.pipeline(&[Request::HeadersSubscribe])?;
        match responses.first().map(|response| self.decoded(response)) {
            Some(Ok(Decoded::TipHeader { height, header })) => Ok(chain_header(height, &header)),
            Some(Err(error)) => Err(error),
            Some(Ok(_)) | None => Err(ElectrumSyncError::Rejected),
        }
    }

    pub(super) fn headers(&self, heights: &[u32]) -> Result<Vec<ChainHeader>, ElectrumSyncError> {
        let requests: Vec<Request> = heights
            .iter()
            .map(|height| Request::BlockHeader { height: *height })
            .collect();
        self.pipeline(&requests)?
            .iter()
            .zip(heights)
            .map(|(response, height)| {
                let Decoded::BlockHeader(header) = self.decoded(response)? else {
                    return Err(ElectrumSyncError::Rejected);
                };
                Ok(chain_header(*height, &header))
            })
            .collect()
    }

    pub(super) fn histories(
        &self,
        hashes: &[ScriptHash],
    ) -> Result<Vec<Vec<HistoryEntry>>, ElectrumSyncError> {
        let requests: Vec<Request> = hashes
            .iter()
            .map(|script_hash| Request::ScriptHistory {
                script_hash: *script_hash,
            })
            .collect();
        self.pipeline(&requests)?
            .iter()
            .map(|response| {
                let Decoded::ScriptHistory(entries) = self.decoded(response)? else {
                    return Err(ElectrumSyncError::Rejected);
                };
                Ok(entries)
            })
            .collect()
    }

    pub(super) fn statuses(
        &self,
        hashes: &[ScriptHash],
    ) -> Result<Vec<Option<Vec<u8>>>, ElectrumSyncError> {
        let requests: Vec<Request> = hashes
            .iter()
            .map(|script_hash| Request::ScriptSubscribe {
                script_hash: *script_hash,
            })
            .collect();
        self.pipeline(&requests)?
            .iter()
            .map(|response| {
                let Decoded::ScriptStatus(status) = self.decoded(response)? else {
                    return Err(ElectrumSyncError::Rejected);
                };
                status.map(|status| decode_status(&status)).transpose()
            })
            .collect()
    }

    pub(super) fn transactions(
        &self,
        txids: &[Txid],
    ) -> Result<Vec<ChainTransaction>, ElectrumSyncError> {
        let requests: Vec<Request> = txids
            .iter()
            .map(|txid| Request::Transaction { txid: *txid })
            .collect();
        self.pipeline(&requests)?
            .iter()
            .zip(txids)
            .map(|(response, txid)| {
                Ok(ChainTransaction {
                    txid: *txid,
                    bytes: self.raw_transaction(&response.body)?,
                })
            })
            .collect()
    }

    fn raw_transaction(&self, body: &[u8]) -> Result<Vec<u8>, ElectrumSyncError> {
        if body.len() > self.max_response_bytes {
            return Err(ElectrumSyncError::Decode(
                clams_source::electrum::DecodeError::PayloadTooLarge,
            ));
        }
        let envelope: serde_json::Value = serde_json::from_slice(body)?;
        if envelope.get("error").is_some_and(|error| !error.is_null()) {
            return Err(ElectrumSyncError::Rejected);
        }
        let hex = envelope
            .get("result")
            .and_then(serde_json::Value::as_str)
            .ok_or(ElectrumSyncError::Rejected)?;
        Ok(Vec::<u8>::from_hex(hex)?)
    }
}
