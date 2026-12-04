#![doc = "Liquid sync response limits and the Electrum request pipeline that fetches the tip, headers, histories and script statuses and decodes them."]

use bitcoin::{Txid, hashes::Hash as _, hex::FromHex as _};
use clams_electrum::{Client, MAX_BATCH_REQUESTS, Response};
use clams_source::{
    electrum::{
        HistoryEntry, Request, Response as Decoded, ScriptHash, decode_response, history_status,
    },
    liquid_electrum::{
        self, Limits as HeaderLimits, Request as HeaderRequest, Response as HeaderResponse,
    },
};
use clams_storage_sqlite::LiquidHeader;
use elements::encode::serialize;

use super::error::LiquidSyncError;

#[doc = "Largest accepted history, transaction and header bodies for one session."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiquidSyncLimits {
    #[doc = "Largest accepted response body in bytes."]
    pub max_response_bytes: usize,
    #[doc = "Largest accepted decoded header in bytes."]
    pub max_header_bytes: usize,
}

impl LiquidSyncLimits {
    #[doc = "Builds body and header bounds for a Liquid archive sync session."]
    #[must_use]
    pub const fn new(max_response_bytes: usize, max_header_bytes: usize) -> Self {
        Self {
            max_response_bytes,
            max_header_bytes,
        }
    }
}

#[doc = "Pipelined, decoding view of one Liquid Electrum session."]
#[doc = ""]
#[doc = "The session never re-hashes transactions, checks header chains or asks for proofs."]
pub(super) struct Rpc<'a> {
    client: &'a Client,
    limits: LiquidSyncLimits,
}

pub(super) fn status_bytes(entries: &[HistoryEntry]) -> Result<Option<Vec<u8>>, LiquidSyncError> {
    Ok(history_status(entries)
        .map(|status| Vec::<u8>::from_hex(&status))
        .transpose()?)
}

fn liquid_header(height: u32, header: &elements::BlockHeader) -> LiquidHeader {
    LiquidHeader {
        height,
        hash: header.block_hash().to_byte_array(),
        time: header.time,
        header: Some(serialize(header)),
    }
}

impl<'a> Rpc<'a> {
    pub(super) const fn new(client: &'a Client, limits: LiquidSyncLimits) -> Self {
        Self { client, limits }
    }

    fn pipeline(&self, requests: &[Request]) -> Result<Vec<Response>, LiquidSyncError> {
        let mut responses = Vec::with_capacity(requests.len());
        for chunk in requests.chunks(MAX_BATCH_REQUESTS) {
            let answered = self.client.fetch_many(chunk)?;
            if answered.len() != chunk.len() {
                return Err(LiquidSyncError::ResponseCount {
                    expected: chunk.len(),
                    actual: answered.len(),
                });
            }
            responses.extend(answered);
        }
        Ok(responses)
    }

    fn decoded(&self, response: &Response) -> Result<Decoded, LiquidSyncError> {
        Ok(decode_response(
            &response.request,
            &response.body,
            self.limits.max_response_bytes,
        )?
        .response)
    }

    fn header_limits(&self) -> HeaderLimits {
        HeaderLimits {
            max_payload_bytes: self.limits.max_response_bytes,
            max_transaction_bytes: self.limits.max_response_bytes,
            max_header_bytes: self.limits.max_header_bytes,
            max_history_entries: 0,
        }
    }

    pub(super) fn tip(&self) -> Result<LiquidHeader, LiquidSyncError> {
        let responses = self.pipeline(&[Request::HeadersSubscribe])?;
        let body = &responses.first().ok_or(LiquidSyncError::Rejected)?.body;
        let decoded = liquid_electrum::decode_response(
            &HeaderRequest::HeadersSubscribe,
            1,
            body,
            self.header_limits(),
        )?;
        match decoded.response {
            HeaderResponse::Tip { height, header } => Ok(liquid_header(height, &header)),
            HeaderResponse::BlockHeader(_)
            | HeaderResponse::ScriptHistory(_)
            | HeaderResponse::Transaction(_) => Err(LiquidSyncError::Rejected),
        }
    }

    pub(super) fn headers(&self, heights: &[u32]) -> Result<Vec<LiquidHeader>, LiquidSyncError> {
        let mut headers = Vec::with_capacity(heights.len());
        for chunk in heights.chunks(MAX_BATCH_REQUESTS) {
            let requests: Vec<Request> = chunk
                .iter()
                .map(|height| Request::BlockHeader { height: *height })
                .collect();
            for ((response, height), id) in self.pipeline(&requests)?.iter().zip(chunk).zip(1_u64..)
            {
                let decoded = liquid_electrum::decode_response(
                    &HeaderRequest::BlockHeader { height: *height },
                    id,
                    &response.body,
                    self.header_limits(),
                )?;
                let HeaderResponse::BlockHeader(header) = decoded.response else {
                    return Err(LiquidSyncError::Rejected);
                };
                headers.push(liquid_header(*height, &header));
            }
        }
        Ok(headers)
    }

    pub(super) fn histories(
        &self,
        hashes: &[ScriptHash],
    ) -> Result<Vec<Vec<HistoryEntry>>, LiquidSyncError> {
        let requests: Vec<Request> = hashes
            .iter()
            .map(|script_hash| Request::ScriptHistory {
                script_hash: *script_hash,
            })
            .collect();
        self.pipeline(&requests)?
            .iter()
            .map(|response| match self.decoded(response)? {
                Decoded::ScriptHistory(entries) => Ok(entries),
                Decoded::TipHeader { .. }
                | Decoded::BlockHeader(_)
                | Decoded::ScriptStatus(_)
                | Decoded::Transaction(_) => Err(LiquidSyncError::Rejected),
            })
            .collect()
    }

    pub(super) fn statuses(
        &self,
        hashes: &[ScriptHash],
    ) -> Result<Vec<Option<Vec<u8>>>, LiquidSyncError> {
        let requests: Vec<Request> = hashes
            .iter()
            .map(|script_hash| Request::ScriptSubscribe {
                script_hash: *script_hash,
            })
            .collect();
        self.pipeline(&requests)?
            .iter()
            .map(|response| match self.decoded(response)? {
                Decoded::ScriptStatus(status) => Ok(status
                    .map(|status| Vec::<u8>::from_hex(&status))
                    .transpose()?),
                Decoded::TipHeader { .. }
                | Decoded::BlockHeader(_)
                | Decoded::ScriptHistory(_)
                | Decoded::Transaction(_) => Err(LiquidSyncError::Rejected),
            })
            .collect()
    }

    pub(super) fn transactions(
        &self,
        txids: &[Txid],
    ) -> Result<Vec<(Txid, Vec<u8>)>, LiquidSyncError> {
        let requests: Vec<Request> = txids
            .iter()
            .map(|txid| Request::Transaction { txid: *txid })
            .collect();
        self.pipeline(&requests)?
            .iter()
            .zip(txids)
            .map(|(response, txid)| Ok((*txid, self.raw_transaction(&response.body)?)))
            .collect()
    }

    fn raw_transaction(&self, body: &[u8]) -> Result<Vec<u8>, LiquidSyncError> {
        if body.len() > self.limits.max_response_bytes {
            return Err(LiquidSyncError::Decode(
                clams_source::electrum::DecodeError::PayloadTooLarge,
            ));
        }
        let envelope: serde_json::Value = serde_json::from_slice(body)?;
        if envelope.get("error").is_some_and(|error| !error.is_null()) {
            return Err(LiquidSyncError::Rejected);
        }
        let hex = envelope
            .get("result")
            .and_then(serde_json::Value::as_str)
            .ok_or(LiquidSyncError::Rejected)?;
        Ok(Vec::<u8>::from_hex(hex)?)
    }
}
