#![doc = "Reads LND chain transactions named by channel rows for chain fill."]

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{Txid, hashes::Hash as _};
use clams_ledger::ConnectionId;
use clams_source::{
    OriginalPayload, RecordEncoding,
    closing::{decode_lnd_closing_record, decode_lnd_grpc_closing_record},
    funding::{
        decode_lnd_closed_funding_record, decode_lnd_funding_record, decode_lnd_grpc_funding_record,
    },
    routing::{
        NativeResolutionOutcome as Outcome, NativeResolutionType as Kind,
        decode_lnd_closed_channel_record,
    },
};
use clams_storage_sqlite::{
    LndChannelState, LndRecordBytes, LndRecordEncoding, LndRecordKind, SqliteStorage,
};

use super::ChainFillError;
use crate::connections::lnd::archive::closed_with_push;


const PAGE_ROWS: usize = 1_000;

fn payload(record: LndRecordBytes) -> OriginalPayload {
    let encoding = match record.encoding {
        LndRecordEncoding::Json => RecordEncoding::Json,
        LndRecordEncoding::Protobuf => RecordEncoding::Protobuf,
    };
    OriginalPayload::new(record.bytes, encoding)
}

fn visit(
    store: &SqliteStorage,
    connection_id: ConnectionId,
    state: LndChannelState,
    mut each: impl FnMut(&OriginalPayload, &[u8]) -> Result<(), ChainFillError>,
) -> Result<(), ChainFillError> {
    let mut after: Option<Vec<u8>> = None;
    loop {
        let page = store.lnd_records_page(
            connection_id,
            LndRecordKind::Channels(state),
            after.as_deref(),
            PAGE_ROWS,
        )?;
        let Some(last) = page.last() else {
            return Ok(());
        };
        after = Some(last.provider_id.clone());
        for stored in page {
            each(&payload(stored.record), &stored.provider_id)?;
        }
    }
}

fn closing(
    found: &mut BTreeSet<Txid>,
    payload: &OriginalPayload,
    (max_bytes, with_peer_spends, push_sat): (usize, bool, Option<u64>),
) -> Result<(), ChainFillError> {
    let record = match payload.encoding {
        RecordEncoding::Json => decode_lnd_closing_record(payload, max_bytes),
        RecordEncoding::Protobuf => decode_lnd_grpc_closing_record(payload, max_bytes),
        RecordEncoding::BitcoinConsensus | RecordEncoding::OpaqueBytes => return Ok(()),
    }
    .map_err(ChainFillError::channel)?;
    if let Some(txid) = record
        .closing_txid()
        .filter(|txid| *txid != Txid::all_zeros())
    {
        found.insert(txid);
    }
    if payload.encoding == RecordEncoding::Json {
        let bytes = closed_with_push(&payload.bytes, push_sat).map_err(ChainFillError::channel)?;
        let patched = OriginalPayload::new(bytes, RecordEncoding::Json);
        if let Ok(funding) = decode_lnd_closed_funding_record(&patched, max_bytes)
            && funding.pushed_by_peer()
        {
            found.insert(funding.outpoint().txid);
        }
    }
    if !with_peer_spends {
        return Ok(());
    }
    let channel =
        decode_lnd_closed_channel_record(payload, max_bytes).map_err(ChainFillError::channel)?;
    for resolution in channel.resolutions() {
        let peer = matches!(
            (resolution.resolution_type(), resolution.outcome()),
            (Kind::OutgoingHtlc, Outcome::Claimed)
        );
        if let (true, Some(spend)) = (peer, resolution.sweep_txid()) {
            found.insert(spend);
        }
    }
    Ok(())
}

fn opening(
    found: &mut BTreeSet<Txid>,
    payload: &OriginalPayload,
    max_bytes: usize,
) -> Result<(), ChainFillError> {
    let record = match payload.encoding {
        RecordEncoding::Json => decode_lnd_funding_record(payload, max_bytes),
        RecordEncoding::Protobuf => decode_lnd_grpc_funding_record(payload, max_bytes),
        RecordEncoding::BitcoinConsensus | RecordEncoding::OpaqueBytes => return Ok(()),
    }
    .map_err(ChainFillError::channel)?;
    if record.pushed_by_peer() {
        found.insert(record.outpoint().txid);
    }
    Ok(())
}

fn collect(
    store: &SqliteStorage,
    connection_id: ConnectionId,
    (max_bytes, with_peer_spends): (usize, bool),
) -> Result<BTreeSet<Txid>, ChainFillError> {
    let mut found = BTreeSet::new();
    let pushes: BTreeMap<Vec<u8>, u64> = store
        .lnd_channel_pushes(connection_id)?
        .into_iter()
        .collect();
    visit(
        store,
        connection_id,
        LndChannelState::Closed,
        |payload, provider_id| {
            let push = pushes.get(provider_id).copied();
            closing(&mut found, payload, (max_bytes, with_peer_spends, push))
        },
    )?;
    visit(store, connection_id, LndChannelState::Open, |payload, _| {
        opening(&mut found, payload, max_bytes)
    })?;
    Ok(found)
}

#[doc = "Transactions the stored channel rows name but the node's wallet does not list."]
#[doc = ""]
#[doc = "LND omits its own force-close commitments from `GetTransactions`, so a closed channel's"]
#[doc = "closing transaction and the peer's HTLC spends of it are known only by id. A channel a peer"]
#[doc = "opened with a push to this node names the peer's funding transaction the same way."]
pub(crate) fn named_transactions(
    store: &SqliteStorage,
    connection_id: ConnectionId,
    max_bytes: usize,
) -> Result<BTreeSet<Txid>, ChainFillError> {
    collect(store, connection_id, (max_bytes, true))
}

#[doc = "The named transactions that belong in the journals: closing transactions and pushed fundings."]
#[doc = ""]
#[doc = "The peer's HTLC spends are archived with them but are not this node's activity."]
pub(crate) fn lifecycle_transactions(
    store: &SqliteStorage,
    connection_id: ConnectionId,
    max_bytes: usize,
) -> Result<BTreeSet<Txid>, ChainFillError> {
    collect(store, connection_id, (max_bytes, false))
}
