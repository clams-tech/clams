#![doc = r" Validated fields of one retained LND gRPC `ChannelCloseSummary` row."]
use super::{ClosingDecodeError as Error, ClosingInitiator, NativeCloseType, NativeClosingRecord};
use crate::Cause;
use crate::lnd_grpc::{CLOSE_SUMMARY_SCALARS, ScanError, scan};
use crate::{OriginalPayload, RecordEncoding, SourceProtocol};
use bitcoin::{OutPoint, Txid};
use lnd_rs::proto::lnrpc::{ChannelCloseSummary, Resolution};
use prost::Message;

#[doc = r" `ChannelCloseSummary.channel_point` field number."]
const CHANNEL_POINT_FIELD: u32 = 1;
#[doc = r" `ChannelCloseSummary.capacity` field number."]
const CAPACITY_FIELD: u32 = 6;

#[doc = r" One closed-channel row decoded once and shared by the closing, routing and"]
#[doc = r" funding views of it."]
#[doc = r""]
#[doc = r" proto3 omits zero scalars on the wire, so omitted balances are reported"]
#[doc = r" zeros and an omitted close type is `COOPERATIVE_CLOSE`, exactly as LND's"]
#[doc = r" REST gateway renders the same row. Capacity keeps its tag presence, and a"]
#[doc = r" zero close height or empty closing hash stays unknown."]
pub(crate) struct CloseSummary {
    pub(crate) outpoint: OutPoint,
    pub(crate) short_channel_id: Option<u64>,
    pub(crate) capacity_sat: Option<u64>,
    pub(crate) closing_txid: Option<Txid>,
    pub(crate) close_height: Option<u32>,
    pub(crate) settled_balance_sat: u64,
    pub(crate) time_locked_balance_sat: u64,
    pub(crate) close_type: NativeCloseType,
    pub(crate) open_initiator: ClosingInitiator,
    pub(crate) close_initiator: ClosingInitiator,
    pub(crate) custom_channel: bool,
    pub(crate) resolutions: Vec<Resolution>,
}

#[doc = r" Decode one retained LND gRPC `ChannelCloseSummary` row."]
#[doc = r""]
#[doc = r" The record carries the same typed facts as the REST JSON row; see"]
#[doc = r" [`super::decode_lnd_closing_record`]. Omitted proto3 balances are reported"]
#[doc = r" zeros, a zero close height stays unknown, and capacity is present only when"]
#[doc = r" its tag occurred in the retained row."]
#[doc = r" # Errors"]
#[doc = r" Rejects invalid metadata, over-limit bytes, malformed or duplicated"]
#[doc = r" protobuf fields, unknown enum numbers, negative amounts and missing or"]
#[doc = r" noncanonical funding anchors."]
pub fn decode_lnd_grpc_closing_record(
    payload: &OriginalPayload,
    max_bytes: usize,
) -> Result<NativeClosingRecord, Error> {
    let summary = close_summary(payload, max_bytes)?;
    Ok(NativeClosingRecord {
        protocol: SourceProtocol::Lnd,
        outpoint: summary.outpoint,
        short_channel_id: summary.short_channel_id,
        closing_txid: summary.closing_txid,
        close_height: summary.close_height,
        last_commitment_txid: None,
        capacity_sat: summary.capacity_sat,
        final_to_us_msat: None,
        to_us_msat: None,
        settled_balance_sat: Some(summary.settled_balance_sat),
        time_locked_balance_sat: Some(summary.time_locked_balance_sat),
        opener: Some(summary.open_initiator),
        closer: Some(summary.close_initiator),
        close_type: Some(summary.close_type),
        close_cause: None,
    })
}

#[doc = r" Decodes and validates one exact retained `ChannelCloseSummary` row."]
pub(crate) fn close_summary(
    payload: &OriginalPayload,
    max_bytes: usize,
) -> Result<CloseSummary, Error> {
    if payload.bytes.len() > max_bytes {
        return Err(Error::PayloadTooLarge);
    }
    if payload.encoding != RecordEncoding::Protobuf {
        return Err(Error::UnsupportedEncoding);
    }
    let mut channel_point = false;
    let mut capacity = false;
    scan::<_, ScanError>(&payload.bytes, CLOSE_SUMMARY_SCALARS, |field, _| {
        channel_point |= field == CHANNEL_POINT_FIELD;
        capacity |= field == CAPACITY_FIELD;
        Ok(())
    })
    .map_err(|error| Error::InvalidProtobuf(Cause::from(error)))?;
    let row = ChannelCloseSummary::decode(payload.bytes.as_slice())
        .map_err(|error| Error::InvalidProtobuf(Cause::from(error)))?;
    if !channel_point {
        return Err(Error::MissingField("channel_point"));
    }
    let outpoint = row
        .channel_point
        .parse::<OutPoint>()
        .map_err(|error| Error::InvalidField("channel_point", Cause::from(error)))?;
    if outpoint.is_null() || row.channel_point != outpoint.to_string() {
        return Err(Error::InvalidField("channel_point", Cause::Rejected));
    }
    Ok(CloseSummary {
        outpoint,
        short_channel_id: (row.chan_id > 0).then_some(row.chan_id),
        capacity_sat: capacity
            .then(|| amount(row.capacity, "capacity"))
            .transpose()?,
        closing_txid: (!row.closing_tx_hash.is_empty())
            .then(|| {
                row.closing_tx_hash
                    .parse()
                    .map_err(|error| Error::InvalidField("closing_tx_hash", Cause::from(error)))
            })
            .transpose()?,
        close_height: (row.close_height > 0).then_some(row.close_height),
        settled_balance_sat: amount(row.settled_balance, "settled_balance")?,
        time_locked_balance_sat: amount(row.time_locked_balance, "time_locked_balance")?,
        close_type: number(
            row.close_type,
            "close_type",
            NativeCloseType::from_lnd_number,
        )?,
        open_initiator: number(
            row.open_initiator,
            "open_initiator",
            ClosingInitiator::from_lnd_number,
        )?,
        close_initiator: number(
            row.close_initiator,
            "close_initiator",
            ClosingInitiator::from_lnd_number,
        )?,
        custom_channel: !row.custom_channel_data.is_empty(),
        resolutions: row.resolutions,
    })
}

fn amount(value: i64, field: &'static str) -> Result<u64, Error> {
    u64::try_from(value).map_err(|error| Error::InvalidField(field, Cause::from(error)))
}

fn number<T>(
    value: i32,
    field: &'static str,
    variant: impl FnOnce(u64) -> Option<T>,
) -> Result<T, Error> {
    let value =
        u64::try_from(value).map_err(|error| Error::InvalidField(field, Cause::from(error)))?;
    variant(value).ok_or(Error::InvalidField(field, Cause::Rejected))
}
