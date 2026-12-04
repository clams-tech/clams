#![doc = "Core Lightning wallet, transaction and channel snapshots, and the sync completion marker."]

use super::decode::Decoded;
use super::pages::Answer;
use super::{Flow, STREAMS, SnapshotStage, Stage};
use crate::Engine;
use crate::cause::because;
use crate::connections::SyncExecution;
use crate::connections::core_ln::{
    CoreLnConnectionError, CoreLnSyncCompletion, CoreLnSyncProgress, CoreLnSyncSession,
};
use crate::connections::lightning_records::RECORDS_PER_CHECKPOINT;
use bitcoin::{BlockHash, OutPoint, Transaction, Txid, hex::FromHex as _};
use clams_source::cln_rest::{MAX_SNAPSHOT_RECORDS, PeerChannelsRequest, Request, SnapshotRequest};
use clams_storage_sqlite::{
    ChainTransaction, ClnCheckpoint, ClnSyncMark, ClnTip, ClnWalletOutput, ConnectionTransaction,
    LndChannel, LndChannelSnapshot, LndChannelState, LndRecordBytes, LndRecordEncoding,
    LndWalletRow, MAX_CHECKPOINT_ITEMS,
};
use std::collections::BTreeSet;

pub(in crate::connections::core_ln) fn record(original: Vec<u8>) -> LndRecordBytes {
    LndRecordBytes {
        encoding: LndRecordEncoding::Json,
        bytes: original,
    }
}

pub(in crate::connections::core_ln) fn channel_snapshot(
    state: LndChannelState,
    prefix: &str,
    rows: Vec<(OutPoint, Vec<u8>)>,
) -> LndChannelSnapshot {
    LndChannelSnapshot {
        state,
        channels: rows
            .into_iter()
            .map(|(outpoint, original)| LndChannel {
                provider_id: format!("{prefix}:{outpoint}").into_bytes(),
                funding_txid: outpoint.txid,
                funding_vout: outpoint.vout,
                capacity_sat: None,
                opened_height: None,
                closed_height: None,
                closing_txid: None,
                push_sat: None,
                channel_id: None,
                remote_node: None,
                record: record(original),
            })
            .collect(),
    }
}

pub(in crate::connections::core_ln) fn confirmed_transaction(
    row: &[u8],
) -> Result<Option<(ChainTransaction, ConnectionTransaction)>, CoreLnConnectionError> {
    let value: serde_json::Value =
        serde_json::from_slice(row).map_err(because(CoreLnConnectionError::InvalidResponse))?;
    let hex = value
        .get("rawtx")
        .and_then(serde_json::Value::as_str)
        .ok_or(CoreLnConnectionError::InvalidResponse)?;
    let height = value
        .get("blockheight")
        .and_then(serde_json::Value::as_u64)
        .map_or(Ok(0), u32::try_from)
        .map_err(because(CoreLnConnectionError::InvalidResponse))?;
    if height == 0 {
        return Ok(None);
    }
    let bytes =
        Vec::<u8>::from_hex(hex).map_err(because(CoreLnConnectionError::InvalidResponse))?;
    let transaction: Transaction = bitcoin::consensus::deserialize(&bytes)
        .map_err(because(CoreLnConnectionError::InvalidResponse))?;
    let txid = transaction.compute_txid();
    Ok(Some((
        ChainTransaction { txid, bytes },
        ConnectionTransaction { txid, height },
    )))
}

pub(in crate::connections::core_ln) fn wallet_row(
    chain: &ChainTransaction,
    attached: ConnectionTransaction,
    raw: &[u8],
) -> Result<LndWalletRow, CoreLnConnectionError> {
    let value: serde_json::Value =
        serde_json::from_slice(raw).map_err(because(CoreLnConnectionError::InvalidResponse))?;
    let block_hash = value
        .get("blockhash")
        .and_then(serde_json::Value::as_str)
        .map(str::parse::<BlockHash>)
        .transpose()
        .map_err(because(CoreLnConnectionError::InvalidResponse))?
        .map(bitcoin::hashes::Hash::to_byte_array);
    let timestamp = value
        .get("time")
        .or_else(|| value.get("timestamp"))
        .and_then(serde_json::Value::as_u64);
    Ok(LndWalletRow {
        txid: chain.txid,
        height: attached.height,
        block_hash,
        timestamp,
        record: record(raw.to_vec()),
    })
}

impl CoreLnSyncSession {
    fn rows(
        &mut self,
        execution: &mut SyncExecution<'_>,
        request: &Request,
    ) -> Result<Option<Decoded>, CoreLnConnectionError> {
        match self.answer(execution, request)? {
            Answer::Decoded(decoded) => Ok(Some(decoded)),
            Answer::Retry => Ok(None),
            Answer::TooLarge => Err(CoreLnConnectionError::ResponseTooLarge {
                request: request.method(),
            }),
        }
    }

    pub(super) fn snapshot_step(
        &mut self,
        engine: &mut Engine,
        execution: &mut SyncExecution<'_>,
        stage: SnapshotStage,
    ) -> Result<Flow, CoreLnConnectionError> {
        let everything = SnapshotRequest::new(MAX_SNAPSHOT_RECORDS)
            .map_err(because(CoreLnConnectionError::InvalidConfiguration))?;
        match stage {
            SnapshotStage::WalletOutputs => self.wallet_outputs_step(engine, execution, everything),
            SnapshotStage::Transactions => self.transactions_step(engine, execution, everything),
            SnapshotStage::ClosedChannels => {
                self.closed_channels_step(engine, execution, everything)
            }
            SnapshotStage::PeerChannels => self.peer_channels_step(engine, execution),
        }
    }

    fn wallet_outputs_step(
        &mut self,
        engine: &mut Engine,
        execution: &mut SyncExecution<'_>,
        everything: SnapshotRequest,
    ) -> Result<Flow, CoreLnConnectionError> {
        let Some(Decoded::Rows(funds)) = self.rows(execution, &Request::ListFunds(everything))?
        else {
            return Ok(Flow::Return(CoreLnSyncProgress::RetryableFailure));
        };
        let mut checkpoint =
            ClnCheckpoint::new(self.state.connection.id, self.state.settings.network);
        checkpoint.wallet_outputs = Some(
            funds
                .into_iter()
                .map(|(outpoint, original)| ClnWalletOutput {
                    txid: outpoint.txid,
                    vout: outpoint.vout,
                    record: record(original),
                })
                .collect(),
        );
        self.commit(engine, &mut checkpoint)?;
        self.progress.stage = Stage::Snapshots(SnapshotStage::Transactions);
        Ok(Flow::Return(CoreLnSyncProgress::Advanced))
    }

    fn transactions_step(
        &mut self,
        engine: &mut Engine,
        execution: &mut SyncExecution<'_>,
        everything: SnapshotRequest,
    ) -> Result<Flow, CoreLnConnectionError> {
        let connection_id = self.state.connection.id;
        let network = self.state.settings.network;
        let Some(Decoded::Transactions(rows)) =
            self.rows(execution, &Request::ListTransactions(everything))?
        else {
            return Ok(Flow::Return(CoreLnSyncProgress::RetryableFailure));
        };
        let mut fetched = BTreeSet::<Txid>::new();
        let mut confirmed = Vec::new();
        for row in rows {
            if let Some((chain, attached)) = confirmed_transaction(&row)? {
                fetched.insert(chain.txid);
                let wallet = wallet_row(&chain, attached, &row)?;
                confirmed.push((chain, attached, wallet));
            }
        }
        let mut removed: Vec<Txid> = engine
            .store
            .lnd_transactions_from(connection_id, 0)?
            .into_iter()
            .filter(|txid| !fetched.contains(txid))
            .collect();
        for chunk in confirmed.chunks(RECORDS_PER_CHECKPOINT) {
            let mut checkpoint = ClnCheckpoint::new(connection_id, network);
            for (chain, attached, wallet) in chunk {
                checkpoint.chain.transactions.push(chain.clone());
                checkpoint.chain.connection_transactions.push(*attached);
                checkpoint.wallet.push(wallet.clone());
            }
            self.commit(engine, &mut checkpoint)?;
        }
        while !removed.is_empty() {
            let tail = if removed.len() > MAX_CHECKPOINT_ITEMS {
                removed.split_off(MAX_CHECKPOINT_ITEMS)
            } else {
                Vec::new()
            };
            let chunk = std::mem::replace(&mut removed, tail);
            let mut checkpoint = ClnCheckpoint::new(connection_id, network);
            checkpoint.chain.removed_transactions = chunk;
            self.commit(engine, &mut checkpoint)?;
        }
        self.progress.stage = Stage::Snapshots(SnapshotStage::ClosedChannels);
        Ok(Flow::Return(CoreLnSyncProgress::Advanced))
    }

    fn closed_channels_step(
        &mut self,
        engine: &mut Engine,
        execution: &mut SyncExecution<'_>,
        everything: SnapshotRequest,
    ) -> Result<Flow, CoreLnConnectionError> {
        let Some(Decoded::Rows(closed)) =
            self.rows(execution, &Request::ListClosedChannels(everything))?
        else {
            return Ok(Flow::Return(CoreLnSyncProgress::RetryableFailure));
        };
        let mut checkpoint =
            ClnCheckpoint::new(self.state.connection.id, self.state.settings.network);
        checkpoint
            .channels
            .push(channel_snapshot(LndChannelState::Closed, "closed", closed));
        self.commit(engine, &mut checkpoint)?;
        self.progress.stage = Stage::Snapshots(SnapshotStage::PeerChannels);
        Ok(Flow::Return(CoreLnSyncProgress::Advanced))
    }

    fn peer_channels_step(
        &mut self,
        engine: &mut Engine,
        execution: &mut SyncExecution<'_>,
    ) -> Result<Flow, CoreLnConnectionError> {
        let cap = PeerChannelsRequest::new(super::super::MAX_PEER_CHANNELS)
            .map_err(because(CoreLnConnectionError::InvalidConfiguration))?;
        let Some(Decoded::Rows(open)) = self.rows(execution, &Request::ListPeerChannels(cap))?
        else {
            return Ok(Flow::Return(CoreLnSyncProgress::RetryableFailure));
        };
        let mut checkpoint =
            ClnCheckpoint::new(self.state.connection.id, self.state.settings.network);
        checkpoint
            .channels
            .push(channel_snapshot(LndChannelState::Open, "peer", open));
        self.commit(engine, &mut checkpoint)?;
        self.progress.stage = STREAMS
            .first()
            .map_or(Stage::Finish, |first| Stage::Stream(*first));
        Ok(Flow::Return(CoreLnSyncProgress::Advanced))
    }

    pub(super) fn finish(
        &mut self,
        engine: &mut Engine,
        completion: &CoreLnSyncCompletion,
    ) -> Result<Flow, CoreLnConnectionError> {
        let mut checkpoint =
            ClnCheckpoint::new(self.state.connection.id, self.state.settings.network);
        if let Some(height) = self.progress.tip {
            checkpoint.push_cursor(ClnTip { height }.entry());
        }
        checkpoint.completion = Some(ClnSyncMark {
            completed_at: u64::try_from(completion.completed_at.seconds())
                .map_err(because(CoreLnConnectionError::InvalidResponse))?,
        });
        checkpoint.completion_required = self.progress.wrote
            || engine
                .store
                .read_cln_resume(self.state.connection.id)?
                .completed_at
                .is_none();
        self.commit(engine, &mut checkpoint)?;
        self.progress.stage = Stage::Done;
        Ok(Flow::Continue)
    }
}
