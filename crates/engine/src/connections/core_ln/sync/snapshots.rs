#![doc = "Core Lightning sync snapshots and the profile code stored with the completion marker."]

use super::decode::Decoded;
use super::pages::Answer;
use super::{Flow, Stage, streams};
use crate::Engine;
use crate::cause::because;
use crate::connections::SyncExecution;
use crate::connections::core_ln::{
    CoreLnConnectionError, CoreLnSyncCompletion, CoreLnSyncProgress, CoreLnSyncSession,
};
use bitcoin::{OutPoint, Transaction, Txid, hex::FromHex as _};
use clams_source::cln_rest::{MAX_SNAPSHOT_RECORDS, PeerChannelsRequest, Request, SnapshotRequest};
use clams_storage_sqlite::api::catalogue::CoreLnSyncProfile;
use clams_storage_sqlite::{
    ChainTransaction, ClnCheckpoint, ClnSyncMark, ClnTip, ClnWalletOutput, ConnectionTransaction,
    LndChannel, LndChannelSnapshot, LndChannelState, LndRecordBytes, LndRecordEncoding,
};
use std::collections::BTreeSet;

#[doc = r" Opaque code stored with the completion marker so a profile change reads as unsynced."]
pub(crate) const fn profile_code(profile: CoreLnSyncProfile) -> u64 {
    match profile {
        CoreLnSyncProfile::SettlementHistory => 0,
        CoreLnSyncProfile::SettlementAndNativeMovements => 1,
        CoreLnSyncProfile::SettlementAndNativeMovementsAndPeerChannels => 2,
        CoreLnSyncProfile::NativeHistory => 3,
    }
}

fn record(original: Vec<u8>) -> LndRecordBytes {
    LndRecordBytes {
        encoding: LndRecordEncoding::Json,
        bytes: original,
    }
}

fn channel_snapshot(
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
                record: record(original),
            })
            .collect(),
    }
}

fn confirmed_transaction(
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

impl CoreLnSyncSession {
    fn rows(
        &mut self,
        execution: &mut crate::connections::SyncExecution<'_>,
        request: &Request,
    ) -> Result<Option<Decoded>, CoreLnConnectionError> {
        Ok(match self.answer(execution, request)? {
            Answer::Decoded(decoded) => Some(decoded),
            Answer::Retry => None,
        })
    }

    pub(super) fn snapshots(
        &mut self,
        engine: &mut Engine,
        execution: &mut SyncExecution<'_>,
    ) -> Result<Flow, CoreLnConnectionError> {
        let connection_id = self.state.connection.id;
        let profile = self.state.settings.sync_profile;
        let mut checkpoint = ClnCheckpoint::new(connection_id, self.state.settings.network);
        if profile == CoreLnSyncProfile::NativeHistory {
            let everything = SnapshotRequest::new(MAX_SNAPSHOT_RECORDS)
                .map_err(because(CoreLnConnectionError::InvalidConfiguration))?;
            let Some(Decoded::Rows(funds)) =
                self.rows(execution, &Request::ListFunds(everything))?
            else {
                return Ok(Flow::Return(CoreLnSyncProgress::RetryableFailure));
            };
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
            let Some(Decoded::Transactions(rows)) =
                self.rows(execution, &Request::ListTransactions(everything))?
            else {
                return Ok(Flow::Return(CoreLnSyncProgress::RetryableFailure));
            };
            let mut fetched = BTreeSet::<Txid>::new();
            for row in &rows {
                if let Some((chain, attached)) = confirmed_transaction(row)? {
                    fetched.insert(chain.txid);
                    checkpoint.chain.transactions.push(chain);
                    checkpoint.chain.connection_transactions.push(attached);
                }
            }
            checkpoint.chain.removed_transactions = engine
                .store
                .lnd_transactions_from(connection_id, 0)?
                .into_iter()
                .filter(|txid| !fetched.contains(txid))
                .collect();
            let Some(Decoded::Rows(closed)) =
                self.rows(execution, &Request::ListClosedChannels(everything))?
            else {
                return Ok(Flow::Return(CoreLnSyncProgress::RetryableFailure));
            };
            checkpoint
                .channels
                .push(channel_snapshot(LndChannelState::Closed, "closed", closed));
        }
        if profile.includes_peer_channels() {
            let cap = PeerChannelsRequest::new(super::super::MAX_PEER_CHANNELS)
                .map_err(because(CoreLnConnectionError::InvalidConfiguration))?;
            let Some(Decoded::Rows(open)) =
                self.rows(execution, &Request::ListPeerChannels(cap))?
            else {
                return Ok(Flow::Return(CoreLnSyncProgress::RetryableFailure));
            };
            checkpoint
                .channels
                .push(channel_snapshot(LndChannelState::Open, "peer", open));
        }
        self.progress.snapshots = Some(checkpoint);
        self.progress.stage = streams(profile)
            .first()
            .map_or(Stage::Finish, |first| Stage::Stream(*first));
        Ok(Flow::Return(CoreLnSyncProgress::Advanced))
    }

    pub(super) fn finish(
        &mut self,
        engine: &mut Engine,
        completion: &CoreLnSyncCompletion,
    ) -> Result<Flow, CoreLnConnectionError> {
        let profile = self.state.settings.sync_profile;
        let mut checkpoint = self.progress.snapshots.take().unwrap_or_else(|| {
            ClnCheckpoint::new(self.state.connection.id, self.state.settings.network)
        });
        if let Some(height) = self.progress.tip {
            checkpoint.push_cursor(ClnTip { height }.entry());
        }
        checkpoint.completion = Some(ClnSyncMark {
            completed_at: u64::try_from(completion.completed_at.seconds())
                .map_err(because(CoreLnConnectionError::InvalidResponse))?,
            profile: profile_code(profile),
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
