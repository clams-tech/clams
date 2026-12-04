#![doc = r" Routing facts of one retained LND gRPC `ChannelCloseSummary` row."]
use super::{
    ChannelDecodeError as Error, ChannelRecordKind, NativeChannelRecord, NativeResolutionAnchor,
    anchors::{OUTCOMES, RESOLUTION_TYPES, resolution_txid, signed_amount},
    decode_channel_record,
};
use crate::closing::{ClosingDecodeError, close_summary};
use crate::{Cause, OriginalPayload, RecordEncoding};
use bitcoin::{OutPoint, Txid, hashes::Hash as _};
use lnd_rs::proto::lnrpc::Resolution;

#[doc = r" Decode one retained LND closed-channel row in either transport encoding."]
#[doc = r""]
#[doc = r" REST JSON rows use [`decode_channel_record`]; gRPC rows are exact"]
#[doc = r" `lnrpc.ChannelCloseSummary` messages. Both yield the funding anchor, closing"]
#[doc = r" transaction, close type, capacity and resolutions, without economic"]
#[doc = r" inference. In a protobuf row an omitted close type is `COOPERATIVE_CLOSE`,"]
#[doc = r" the proto3 default, while unknown resolution types and outcomes, including"]
#[doc = r" zero, are rejected as in JSON."]
#[doc = r" # Errors"]
#[doc = r" Rejects over-limit bytes, inconsistent metadata, unsupported encodings,"]
#[doc = r" malformed JSON or protobuf, and malformed routing fields."]
pub fn decode_lnd_closed_channel_record(
    payload: &OriginalPayload,
    max_bytes: usize,
) -> Result<NativeChannelRecord, Error> {
    match payload.encoding {
        RecordEncoding::Json => {
            decode_channel_record(payload, ChannelRecordKind::LndClosedChannel, max_bytes)
        }
        RecordEncoding::Protobuf => decode_protobuf(payload, max_bytes),
        RecordEncoding::BitcoinConsensus | RecordEncoding::Csv | RecordEncoding::OpaqueBytes => {
            Err(Error::UnsupportedEncoding)
        }
    }
}

fn decode_protobuf(
    payload: &OriginalPayload,
    max_bytes: usize,
) -> Result<NativeChannelRecord, Error> {
    let summary = close_summary(payload, max_bytes).map_err(Error::from)?;
    let mut resolutions = summary
        .resolutions
        .iter()
        .map(resolution)
        .collect::<Result<Vec<_>, _>>()?;
    resolutions.sort_unstable();
    resolutions.dedup();
    Ok(NativeChannelRecord {
        kind: ChannelRecordKind::LndClosedChannel,
        funding_outpoint: summary.outpoint,
        additional_funding_outpoints: Vec::new(),
        resolutions,
        delayed_return: None,
        commitment_txids: Vec::new(),
        closing_txid: summary.closing_txid,
        last_commitment_txid: None,
        close_type: Some(summary.close_type),
        cln_identity: None,
        capacity_sat: summary.capacity_sat,
    })
}

impl From<ClosingDecodeError> for Error {
    fn from(error: ClosingDecodeError) -> Self {
        match error {
            ClosingDecodeError::PayloadTooLarge => Self::PayloadTooLarge,
            ClosingDecodeError::UnsupportedEncoding => Self::UnsupportedEncoding,
            ClosingDecodeError::InvalidJson(cause) => Self::InvalidJson(cause),
            ClosingDecodeError::InvalidProtobuf(cause) => Self::InvalidProtobuf(cause),
            ClosingDecodeError::MissingField(field) => Self::MissingField(field),
            ClosingDecodeError::InvalidField(field, cause) => Self::InvalidField(field, cause),
        }
    }
}

fn resolution(raw: &Resolution) -> Result<NativeResolutionAnchor, Error> {
    let outpoint = raw
        .outpoint
        .as_ref()
        .ok_or(Error::MissingField("outpoint"))?;
    let text = (!outpoint.txid_str.is_empty())
        .then(|| {
            outpoint
                .txid_str
                .parse::<Txid>()
                .map_err(|error| Error::InvalidField("txid_str", Cause::from(error)))
        })
        .transpose()?;
    let bytes = (!outpoint.txid_bytes.is_empty())
        .then(|| {
            <[u8; 32]>::try_from(outpoint.txid_bytes.as_slice())
                .map(Txid::from_byte_array)
                .map_err(|error| Error::InvalidField("txid_bytes", Cause::from(error)))
        })
        .transpose()?;
    let sweep_txid = (!raw.sweep_txid.is_empty())
        .then(|| {
            raw.sweep_txid
                .parse()
                .map_err(|error| Error::InvalidField("sweep_txid", Cause::from(error)))
        })
        .transpose()?;
    Ok(NativeResolutionAnchor {
        outpoint: OutPoint {
            txid: resolution_txid(text, bytes)?,
            vout: outpoint.output_index,
        },
        resolution_type: enumerated(raw.resolution_type, "resolution_type", RESOLUTION_TYPES)?,
        outcome: enumerated(raw.outcome, "outcome", OUTCOMES)?,
        amount_sat: signed_amount(raw.amount_sat)?,
        sweep_txid,
    })
}

fn enumerated<T: Copy>(
    value: i32,
    field: &'static str,
    table: &[(&str, u64, T)],
) -> Result<T, Error> {
    let value =
        u64::try_from(value).map_err(|error| Error::InvalidField(field, Cause::from(error)))?;
    table
        .iter()
        .find(|(_, number, _)| *number == value)
        .map(|(_, _, variant)| *variant)
        .ok_or(Error::InvalidField(field, Cause::Rejected))
}
