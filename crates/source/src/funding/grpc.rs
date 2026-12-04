#![doc = "Decoding of LND gRPC funding records."]
use super::{
    FundingDecodeError as Error, FundingOpener, NativeFundingPush, NativeFundingRecord, metadata,
};
use crate::Cause;
use crate::closing::close_summary;
use crate::lnd_grpc::{CHANNEL_SCALARS, ScanError, scan};
use crate::{OriginalPayload, RecordEncoding, SourceProtocol};
use bitcoin::OutPoint;
use lnd_rs::proto::lnrpc::Channel;
use prost::Message;

#[derive(Default)]
struct LndFundingPresence(u8);

impl LndFundingPresence {
    const CHANNEL_POINT: u8 = 1 << 0;
    const CAPACITY: u8 = 1 << 1;
    const COMMITMENT_TYPE: u8 = 1 << 3;
    const PUSH_AMOUNT: u8 = 1 << 4;
    const CUSTOM_DATA_NONEMPTY: u8 = 1 << 5;

    fn observe(&mut self, field: u32, bytes: Option<&[u8]>) {
        match field {
            3 => self.0 |= Self::CHANNEL_POINT,
            5 => self.0 |= Self::CAPACITY,
            26 => self.0 |= Self::COMMITMENT_TYPE,
            27 => self.0 |= Self::PUSH_AMOUNT,
            37 if bytes.is_none_or(|value| !value.is_empty()) => {
                self.0 |= Self::CUSTOM_DATA_NONEMPTY;
            }
            _ => {}
        }
    }

    const fn contains(&self, field: u8) -> bool {
        self.0 & field != 0
    }
}

#[doc = r" Decodes one exact retained LND gRPC `Channel` row into source-native"]
#[doc = r" funding facts. The opener follows the proto3 boolean value: omitted or false"]
#[doc = r" means remote, true means local. Capacity retains scalar presence and contributions"]
#[doc = r" remain absent. The push keeps"]
#[doc = r" LND's satoshi truncation and omitted proto3 scalar distinction; neither"]
#[doc = r" establishes an exact millisatoshi amount."]
#[doc = r""]
#[doc = r" The caller retains the protobuf payload and supplies separate evidence"]
#[doc = r" before treating this as an original opening. This function performs no"]
#[doc = r" accounting inference and is bounded by `max_bytes`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects oversized or invalidly retained payloads, malformed protobuf,"]
#[doc = r" unsupported channel features, and missing or noncanonical funding anchors."]
pub fn decode_lnd_grpc_funding_record(
    payload: &OriginalPayload,
    max_bytes: usize,
) -> Result<NativeFundingRecord, Error> {
    metadata(payload, max_bytes, RecordEncoding::Protobuf)?;

    let mut presence = LndFundingPresence::default();
    scan::<_, ScanError>(&payload.bytes, CHANNEL_SCALARS, |field, value| {
        presence.observe(field, value.as_bytes());
        Ok(())
    })
    .map_err(|error| Error::InvalidProtobuf(Cause::from(error)))?;

    let channel = Channel::decode(payload.bytes.as_slice())
        .map_err(|error| Error::InvalidProtobuf(Cause::from(error)))?;
    if !presence.contains(LndFundingPresence::CHANNEL_POINT) {
        return Err(Error::MissingField("channel_point"));
    }
    if presence.contains(LndFundingPresence::CUSTOM_DATA_NONEMPTY) {
        return Err(Error::Unsupported("custom channel"));
    }
    if presence.contains(LndFundingPresence::COMMITMENT_TYPE)
        && !matches!(channel.commitment_type, 0..=3)
    {
        return Err(Error::Unsupported("commitment type"));
    }
    let outpoint = canonical_channel_point(&channel.channel_point)?;
    let capacity_sat = capacity(
        presence.contains(LndFundingPresence::CAPACITY),
        channel.capacity,
    )?;

    Ok(NativeFundingRecord {
        protocol: SourceProtocol::Lnd,
        outpoint,
        capacity_sat,
        local_contribution_sat: None,
        remote_contribution_sat: None,
        push: presence
            .contains(LndFundingPresence::PUSH_AMOUNT)
            .then_some(NativeFundingPush::TruncatedSat(channel.push_amount_sat)),
        opener: Some(if channel.initiator {
            FundingOpener::Local
        } else {
            FundingOpener::Remote
        }),
    })
}

#[doc = r" Decodes one exact retained LND gRPC `ChannelCloseSummary` row into"]
#[doc = r" source-native funding facts."]
#[doc = r""]
#[doc = r" The funding anchor, capacity, and `open_initiator` come from the closed"]
#[doc = r" row. `INITIATOR_LOCAL` and `INITIATOR_REMOTE` set the opener;"]
#[doc = r" `INITIATOR_BOTH` and `INITIATOR_UNKNOWN`, including the omitted proto3"]
#[doc = r" default, leave it unknown. A closed row has no push amount or commitment"]
#[doc = r" type, so the push stays absent. Contributions remain absent."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects oversized or invalidly retained payloads, malformed protobuf,"]
#[doc = r" unknown initiator values, custom channels, and missing or noncanonical"]
#[doc = r" funding anchors."]
pub fn decode_lnd_grpc_closed_funding_record(
    payload: &OriginalPayload,
    max_bytes: usize,
) -> Result<NativeFundingRecord, Error> {
    let summary = close_summary(payload, max_bytes)?;
    if summary.custom_channel {
        return Err(Error::Unsupported("custom channel"));
    }
    Ok(NativeFundingRecord {
        protocol: SourceProtocol::Lnd,
        outpoint: summary.outpoint,
        capacity_sat: summary.capacity_sat,
        local_contribution_sat: None,
        remote_contribution_sat: None,
        push: None,
        opener: super::closed::opener(summary.open_initiator),
    })
}

#[doc = "Decodes an LND closed channel and restores the push the same channel reported while open."]
#[doc = "# Errors"]
#[doc = "Rejects an invalid closed-channel row or unsupported encoding."]
pub fn decode_lnd_archived_closed_funding_record(
    payload: &OriginalPayload,
    max_bytes: usize,
    push_sat: Option<u64>,
) -> Result<NativeFundingRecord, Error> {
    let mut record = match payload.encoding {
        RecordEncoding::Json => super::decode_lnd_closed_funding_record(payload, max_bytes),
        RecordEncoding::Protobuf => decode_lnd_grpc_closed_funding_record(payload, max_bytes),
        RecordEncoding::BitcoinConsensus | RecordEncoding::Csv | RecordEncoding::OpaqueBytes => {
            Err(Error::UnsupportedEncoding)
        }
    }?;
    if let Some(sat) = push_sat {
        record.push = Some(NativeFundingPush::TruncatedSat(sat));
    }
    Ok(record)
}

fn canonical_channel_point(text: &str) -> Result<OutPoint, Error> {
    let outpoint = text
        .parse::<OutPoint>()
        .map_err(|error| Error::InvalidField("channel_point", Cause::from(error)))?;
    if outpoint.is_null() || text != outpoint.to_string() {
        return Err(Error::InvalidField("channel_point", Cause::Rejected));
    }
    Ok(outpoint)
}

fn capacity(present: bool, value: i64) -> Result<Option<u64>, Error> {
    present
        .then(|| {
            u64::try_from(value)
                .map_err(|error| Error::InvalidField("capacity", Cause::from(error)))
        })
        .transpose()
}
