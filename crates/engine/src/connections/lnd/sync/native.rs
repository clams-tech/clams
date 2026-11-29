#![doc = "LND on-chain transaction sync and absorption into the archive."]

use super::decode::Decoded;
use super::indexed::Page;
use super::{Flow, REORG_WINDOW_BLOCKS, Stage};
use crate::Engine;
use crate::cause::because;
use crate::connections::SyncExecution;
use crate::connections::lnd::{LndConnectionError, LndSyncProgress, LndSyncSession};
use std::collections::BTreeMap;

use bitcoin::Txid;
use clams_ledger::ConnectionId;
use clams_source::funding::{
    NativeFundingPush, decode_lnd_funding_record, decode_lnd_grpc_funding_record,
};
use clams_source::lnd_rest::{
    ChannelSnapshotRequest, Request, TransactionPageRequest, TransactionPaginationMode,
};
use clams_source::transactions::{NativeTransactionLimits, NativeTransactionRecord};
use clams_source::{OriginalPayload, RecordEncoding};
use clams_storage_sqlite::api::catalogue::LndTransport;
use clams_storage_sqlite::{
    ChainTransaction, ConnectionTransaction, LndChannelSnapshot, LndChannelState, LndCheckpoint,
    LndInputAssertion, LndOutputAssertion, LndRecordEncoding, LndRecordKind, LndTransactionCursor,
    LndWalletRow,
};

impl LndSyncSession {
    pub(super) fn transactions(
        &mut self,
        engine: &mut Engine,
        execution: &mut SyncExecution<'_>,
    ) -> Result<Flow, LndConnectionError> {
        let connection_id = self.state.connection.id;
        let stored = self.resume(engine)?.transactions;
        let start = stored.start_height.saturating_sub(REORG_WINDOW_BLOCKS);
        let mode = self
            .progress
            .mode
            .ok_or(LndConnectionError::InvalidResponse)?;
        let mut limit = super::super::TRANSACTION_PAGE_SIZE;
        let mut offset = 0_u32;
        let mut checkpoint = LndCheckpoint::new(connection_id, self.state.settings.network);
        self.progress.fetched.clear();
        self.progress.highest_confirmed = stored.start_height;
        loop {
            let request = Request::GetTransactions(
                match mode {
                    TransactionPaginationMode::Indexed => {
                        TransactionPageRequest::new(start, offset, limit)
                    }
                    TransactionPaginationMode::WholeResponse => {
                        TransactionPageRequest::new_legacy_complete(start, limit)
                    }
                }
                .map_err(because(LndConnectionError::InvalidConfiguration))?,
            );
            let rows = match self.page(execution, &request)? {
                Page::Rows(Decoded::Transactions { rows }) => rows,
                Page::Rows(_) | Page::Retry => {
                    return Ok(Flow::Return(LndSyncProgress::RetryableFailure));
                }
                Page::TooLarge if mode == TransactionPaginationMode::Indexed && limit > 2 => {
                    limit = (limit / 2).max(2);
                    continue;
                }
                Page::TooLarge => {
                    return Err(LndConnectionError::ResponseTooLarge {
                        request: "GetTransactions",
                    });
                }
            };
            let count = rows.len();
            self.absorb_transactions(&rows, &mut checkpoint)?;
            let last =
                mode == TransactionPaginationMode::WholeResponse || count < usize::from(limit);
            if last {
                break;
            }
            offset = offset
                .checked_add(
                    u32::try_from(count).map_err(because(LndConnectionError::InvalidResponse))?,
                )
                .ok_or(LndConnectionError::InvalidResponse)?;
        }
        let named = crate::connections::lnd::chain_fill::named_transactions(
            &engine.store,
            connection_id,
            super::super::MAX_RESPONSE_BYTES,
        )
        .map_err(because(LndConnectionError::InvalidResponse))?;
        checkpoint.chain.removed_transactions = engine
            .store
            .lnd_transactions_from(connection_id, start)?
            .into_iter()
            .filter(|txid| !self.progress.fetched.contains(txid) && !named.contains(txid))
            .collect();
        checkpoint.push_cursor(
            LndTransactionCursor {
                start_height: self.progress.highest_confirmed,
            }
            .entry(),
        );
        self.commit(engine, &mut checkpoint)?;
        self.progress.stage = Stage::ClosedChannels;
        Ok(Flow::Return(LndSyncProgress::Advanced))
    }

    fn absorb_transactions(
        &mut self,
        rows: &[Vec<u8>],
        checkpoint: &mut LndCheckpoint,
    ) -> Result<(), LndConnectionError> {
        let max = super::super::MAX_RESPONSE_BYTES;
        let limits = NativeTransactionLimits {
            max_payload_bytes: max,
            max_transaction_bytes: max,
        };
        let encoding = match self.state.settings.transport {
            LndTransport::Rest => RecordEncoding::Json,
            LndTransport::Grpc | LndTransport::Lnc => RecordEncoding::Protobuf,
        };
        for row in rows {
            let payload = OriginalPayload::new(row.clone(), encoding);
            let record = crate::projection::decode_lnd_native_transaction(&payload, limits)
                .map_err(because(LndConnectionError::InvalidResponse))?;
            if let Some((txid, height)) = absorb_transaction_record(&record, checkpoint) {
                self.progress.fetched.insert(txid);
                self.progress.highest_confirmed = self.progress.highest_confirmed.max(height);
            }
        }
        Ok(())
    }

    pub(super) fn channels(
        &mut self,
        engine: &mut Engine,
        execution: &mut SyncExecution<'_>,
    ) -> Result<Flow, LndConnectionError> {
        let open = self.progress.stage == Stage::OpenChannels;
        let pushes = if open {
            BTreeMap::new()
        } else {
            self.known_pushes(engine)?
        };
        let snapshot = ChannelSnapshotRequest::new(if open {
            super::super::MAX_OPEN_CHANNELS
        } else {
            super::super::MAX_CLOSED_CHANNELS
        })
        .map_err(because(LndConnectionError::InvalidConfiguration))?;
        let request = if open {
            Request::ListChannels(snapshot)
        } else {
            Request::ClosedChannels(snapshot)
        };
        let Some(Decoded::Channels { rows }) = self.strict_page(execution, &request)? else {
            return Ok(Flow::Return(LndSyncProgress::RetryableFailure));
        };
        let converter = self.converter();
        let mut checkpoint =
            LndCheckpoint::new(self.state.connection.id, self.state.settings.network);
        let state = if open {
            LndChannelState::Open
        } else {
            LndChannelState::Closed
        };
        checkpoint.channels = Some(LndChannelSnapshot {
            state,
            channels: rows
                .into_iter()
                .map(|row| {
                    let push = pushes.get(&row.source_id).copied();
                    converter.channel(row, push, state)
                })
                .collect(),
        });
        self.commit(engine, &mut checkpoint)?;
        self.progress.stage = if open {
            Stage::Done
        } else {
            Stage::OpenChannels
        };
        Ok(Flow::Return(LndSyncProgress::Advanced))
    }

    #[doc = "The opening push of each channel the archive saw open or already closed, by closed-row id."]
    #[doc = ""]
    #[doc = "LND's closed-channel summary has no push, so a channel keeps the one its open row reported."]
    #[doc = "The closed snapshot is read before the open one replaces the rows that vanished."]
    fn known_pushes(&self, engine: &Engine) -> Result<BTreeMap<String, u64>, LndConnectionError> {
        known_pushes(engine, self.state.connection.id)
    }
}

#[doc = "Appends one confirmed native LND wallet transaction and its ownership assertions to `checkpoint`."]
pub(in crate::connections::lnd) fn absorb_transaction_record(
    record: &NativeTransactionRecord,
    checkpoint: &mut LndCheckpoint,
) -> Option<(Txid, u32)> {
    let height = record
        .observed()
        .block_height
        .map_or(0, |height| u32::try_from(height).unwrap_or_default());
    if height == 0 {
        return None;
    }
    let txid: Txid = record.transaction().compute_txid();
    checkpoint.chain.transactions.push(ChainTransaction {
        txid,
        bytes: record.raw_transaction_bytes().to_vec(),
    });
    checkpoint
        .chain
        .connection_transactions
        .push(ConnectionTransaction { txid, height });
    checkpoint
        .outputs
        .extend(record.output_ownership().iter().filter_map(|output| {
            output.is_our_address().map(|owned| LndOutputAssertion {
                txid,
                vout: output.output_index(),
                owned,
                height,
            })
        }));
    checkpoint
        .inputs
        .extend(record.previous_outpoints().iter().filter_map(|input| {
            input.is_our_output().map(|owned| LndInputAssertion {
                txid,
                vin: input.input_index(),
                owned,
                height,
            })
        }));
    let observed = record.observed();
    checkpoint.wallet.push(LndWalletRow {
        txid,
        height,
        block_hash: observed
            .block_hash
            .map(bitcoin::hashes::Hash::to_byte_array),
        timestamp: observed
            .timestamp_seconds
            .filter(|time| *time > 0)
            .map(i64::unsigned_abs),
    });
    Some((txid, height))
}

#[doc = "The opening push of each channel the archive saw open or already closed, by closed-row id."]
pub(in crate::connections::lnd) fn known_pushes(
    engine: &Engine,
    id: ConnectionId,
) -> Result<BTreeMap<String, u64>, LndConnectionError> {
    let max = super::super::MAX_RESPONSE_BYTES;
    let mut pushes = BTreeMap::new();
    for (provider_id, push) in engine.store.lnd_channel_pushes(id)? {
        pushes.insert(String::from_utf8_lossy(&provider_id).into_owned(), push);
    }
    let mut after: Option<Vec<u8>> = None;
    loop {
        let page = engine.store.lnd_records_page(
            id,
            LndRecordKind::Channels(LndChannelState::Open),
            after.as_deref(),
            1_000,
        )?;
        let Some(last) = page.last() else {
            return Ok(pushes);
        };
        after = Some(last.provider_id.clone());
        for stored in page {
            let payload = OriginalPayload::new(
                stored.record.bytes,
                match stored.record.encoding {
                    LndRecordEncoding::Json => RecordEncoding::Json,
                    LndRecordEncoding::Protobuf => RecordEncoding::Protobuf,
                },
            );
            let record = match payload.encoding {
                RecordEncoding::Protobuf => decode_lnd_grpc_funding_record(&payload, max),
                RecordEncoding::Json
                | RecordEncoding::BitcoinConsensus
                | RecordEncoding::OpaqueBytes => decode_lnd_funding_record(&payload, max),
            }
            .map_err(because(LndConnectionError::InvalidResponse))?;
            if let Some(NativeFundingPush::TruncatedSat(sat)) = record.push() {
                pushes.insert(format!("lnd-closed-channel:{}", record.outpoint()), sat);
            }
        }
    }
}
