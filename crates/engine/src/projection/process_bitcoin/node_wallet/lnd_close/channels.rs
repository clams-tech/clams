#![doc = "Retained closed-channel rows of an LND node and the close each reports."]

use bitcoin::{Txid, hashes::Hash as _};
use clams_bitcoin::archive::{ArchiveEvidence, BitcoinArchiveRecord, SupportInput};
use clams_core::node_wallet_lnd::{LndClosedChannel, LndResolution};
use clams_source::{
    RecordEncoding,
    closing::{ClosingInitiator, decode_lnd_closing_record, decode_lnd_grpc_closing_record},
    routing::{
        ChannelRecordKind, NativeResolutionAnchor, decode_channel_record,
        decode_lnd_closed_channel_record,
    },
};

use crate::projection::process_bitcoin::EvidenceGroup;

use super::super::super::LndSource;

#[doc = r" One retained closed-channel row and the close it reports."]
pub(super) struct Closed {
    pub evidence: ArchiveEvidence,
    pub channel: LndClosedChannel,
}

#[doc = r" Every retained closed-channel row of this node with a closing transaction,"]
#[doc = r" whether REST JSON or the protobuf of the gRPC and LNC transports."]
pub(super) fn closed_channels(
    group: &EvidenceGroup,
    lnd: &LndSource,
) -> Result<Vec<Closed>, String> {
    let mut closed: Vec<Closed> = Vec::new();
    for record in &group.records {
        let BitcoinArchiveRecord::Support(support) = record else {
            continue;
        };
        if support.evidence.source != lnd.provider_source
            || !support.evidence.record.starts_with("lnd-closed-channel:")
        {
            continue;
        }
        let Some(channel) = decode(support, lnd)? else {
            continue;
        };
        match closed
            .iter()
            .find(|known| known.evidence.record == support.evidence.record)
        {
            Some(known) if known.channel != channel => {
                return Err("conflicting LND closed-channel rows".into());
            }
            Some(_) => {}
            None => closed.push(Closed {
                evidence: support.evidence.clone(),
                channel,
            }),
        }
    }
    Ok(closed)
}

#[doc = r" The close a row reports."]
fn decode(support: &SupportInput, lnd: &LndSource) -> Result<Option<LndClosedChannel>, String> {
    let max_bytes = lnd.limits.native.max_payload_bytes;
    let payload = &support.payload;
    let invalid =
        |error: &dyn std::fmt::Display| format!("retained LND closed channel is invalid: {error}");
    let (routing, closing) = match payload.encoding {
        RecordEncoding::Json => (
            decode_channel_record(payload, ChannelRecordKind::LndClosedChannel, max_bytes)
                .map_err(|error| invalid(&error))?,
            decode_lnd_closing_record(payload, max_bytes).map_err(|error| invalid(&error))?,
        ),
        RecordEncoding::Protobuf => (
            decode_lnd_closed_channel_record(payload, max_bytes)
                .map_err(|error| invalid(&error))?,
            decode_lnd_grpc_closing_record(payload, max_bytes).map_err(|error| invalid(&error))?,
        ),
        RecordEncoding::BitcoinConsensus | RecordEncoding::OpaqueBytes | _ => return Ok(None),
    };
    let Some(closing_txid) = routing
        .closing_txid()
        .filter(|txid| *txid != Txid::all_zeros())
    else {
        return Ok(None);
    };
    let missing = |field: &str| format!("retained LND closed channel lacks {field}");
    let channel = LndClosedChannel {
        funding: routing.funding_outpoint(),
        closing_txid,
        close_type: routing.close_type().ok_or_else(|| missing("close_type"))?,
        opener: closing.opener().unwrap_or(ClosingInitiator::Unknown),
        capacity_sat: routing.capacity_sat().ok_or_else(|| missing("capacity"))?,
        settled_sat: closing
            .settled_balance_sat()
            .ok_or_else(|| missing("settled_balance"))?,
        resolutions: routing.resolutions().iter().map(resolution).collect(),
    };
    Ok(Some(channel))
}

const fn resolution(anchor: &NativeResolutionAnchor) -> LndResolution {
    LndResolution {
        kind: anchor.resolution_type(),
        outcome: anchor.outcome(),
        outpoint: anchor.outpoint(),
        amount_sat: anchor.amount_sat(),
        sweep_txid: anchor.sweep_txid(),
    }
}
