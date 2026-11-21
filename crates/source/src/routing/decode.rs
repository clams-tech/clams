#![doc = "Decoding of native channel records."]
use super::{ChannelDecodeError as Error, ChannelRecordKind as Kind, NativeChannelRecord};
use crate::Cause;
use crate::native_json::NativeAmountText;
use crate::{OriginalPayload, RecordEncoding, closing::NativeCloseType};
use bitcoin::{OutPoint, Txid};
use serde_json::{Map, Value};

#[doc = r" Decode one RPC channel object into routing facts, without economic inference."]
#[doc = r""]
#[doc = r" Missing optional values"]
#[doc = r" remain unknown. Callers must retain the original bytes and fetch context."]
#[doc = r" # Errors"]
#[doc = r" Rejects over-limit bytes, inconsistent metadata, non-JSON encoding, duplicate"]
#[doc = r" keys at any depth, parser-bounded excessive nesting and malformed routing fields."]
pub fn decode_channel_record(
    payload: &OriginalPayload,
    kind: Kind,
    max_bytes: usize,
) -> Result<NativeChannelRecord, Error> {
    if payload.bytes.len() > max_bytes {
        return Err(Error::PayloadTooLarge);
    }
    if payload.encoding != RecordEncoding::Json {
        return Err(Error::UnsupportedEncoding);
    }
    let fields = crate::native_json::object(&payload.bytes).map_err(Error::InvalidJson)?;
    match kind {
        Kind::ClnPeerChannel | Kind::ClnClosedChannel => decode_cln_record(&fields, kind),
        Kind::LndOpenChannel | Kind::LndClosedChannel => decode_lnd_record(&fields, kind),
    }
}
fn decode_cln_record(
    fields: &Map<String, Value>,
    kind: Kind,
) -> Result<NativeChannelRecord, Error> {
    let funding_outpoint = cln_anchor(fields)?;
    let cln_identity = super::identity::cln(fields)?;
    let capacity_sat = integer(fields, "total_msat", NativeAmountText::Msat)?
        .map(|value| {
            if value % 1000 == 0 {
                Ok(value / 1000)
            } else {
                Err(Error::InvalidField("total_msat", Cause::Rejected))
            }
        })
        .transpose()?;
    let mut record = NativeChannelRecord {
        kind,
        funding_outpoint,
        additional_funding_outpoints: Vec::new(),
        resolutions: Vec::new(),
        delayed_return: None,
        commitment_txids: Vec::new(),
        closing_txid: None,
        last_commitment_txid: None,
        close_type: None,
        cln_identity,
        capacity_sat,
    };
    if kind == Kind::ClnClosedChannel {
        record.last_commitment_txid = txid(fields, "last_commitment_txid")?;
    }
    if kind == Kind::ClnPeerChannel {
        record.delayed_return = super::anchors::delayed_return(fields)?;
        record.commitment_txids = super::anchors::commitments(fields)?;
        record.additional_funding_outpoints = inflight_anchors(fields, funding_outpoint)?;
    }
    Ok(record)
}
fn decode_lnd_record(
    fields: &Map<String, Value>,
    kind: Kind,
) -> Result<NativeChannelRecord, Error> {
    let funding_outpoint = string(fields, "channel_point")?
        .ok_or(Error::MissingField("channel_point"))?
        .parse()
        .map_err(|error| Error::InvalidField("channel_point", Cause::from(error)))?;
    let capacity_sat = integer(fields, "capacity", NativeAmountText::Plain)?;
    if capacity_sat.is_some_and(|value| i64::try_from(value).is_err()) {
        return Err(Error::InvalidField("capacity", Cause::Rejected));
    }
    let mut record = NativeChannelRecord {
        kind,
        funding_outpoint,
        additional_funding_outpoints: Vec::new(),
        resolutions: Vec::new(),
        delayed_return: None,
        commitment_txids: Vec::new(),
        closing_txid: None,
        last_commitment_txid: None,
        close_type: None,
        cln_identity: None,
        capacity_sat,
    };
    if kind == Kind::LndClosedChannel {
        record.closing_txid = txid(fields, "closing_tx_hash")?;
        record.close_type = close_type(fields)?;
        record.resolutions = super::anchors::resolutions(fields)?;
    }
    Ok(record)
}
fn inflight_anchors(
    fields: &Map<String, Value>,
    primary: OutPoint,
) -> Result<Vec<OutPoint>, Error> {
    let Some(value) = fields.get("inflight") else {
        return Ok(Vec::new());
    };
    let entries = value
        .as_array()
        .ok_or(Error::InvalidField("inflight", Cause::Rejected))?;
    let mut anchors = Vec::new();
    for entry in entries {
        let entry = entry
            .as_object()
            .ok_or(Error::InvalidField("inflight", Cause::Rejected))?;
        let anchor = cln_anchor(entry)?;
        if anchor != primary {
            anchors.push(anchor);
        }
    }
    anchors.sort_unstable();
    anchors.dedup();
    Ok(anchors)
}
fn cln_anchor(fields: &Map<String, Value>) -> Result<OutPoint, Error> {
    let txid = txid(fields, "funding_txid")?.ok_or(Error::MissingField("funding_txid"))?;
    let vout = integer(fields, "funding_outnum", NativeAmountText::Plain)?
        .ok_or(Error::MissingField("funding_outnum"))?;
    Ok(OutPoint {
        txid,
        vout: u32::try_from(vout)
            .map_err(|error| Error::InvalidField("funding_outnum", Cause::from(error)))?,
    })
}
pub(super) fn string<'a>(
    fields: &'a Map<String, Value>,
    field: &'static str,
) -> Result<Option<&'a str>, Error> {
    fields
        .get(field)
        .map(|v| {
            v.as_str()
                .ok_or(Error::InvalidField(field, Cause::Rejected))
        })
        .transpose()
}
pub(super) fn txid(
    fields: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<Txid>, Error> {
    string(fields, field)?
        .map(|v| {
            v.parse()
                .map_err(|error| Error::InvalidField(field, Cause::from(error)))
        })
        .transpose()
}
pub(super) fn integer(
    fields: &Map<String, Value>,
    field: &'static str,
    unit: NativeAmountText,
) -> Result<Option<u64>, Error> {
    fields
        .get(field)
        .map(|v| {
            crate::native_json::native_integer(v, unit)
                .ok_or(Error::InvalidField(field, Cause::Rejected))
        })
        .transpose()
}
fn close_type(fields: &Map<String, Value>) -> Result<Option<NativeCloseType>, Error> {
    fields
        .get("close_type")
        .map(|v| {
            match v {
                Value::String(v) => match v.as_str() {
                    "COOPERATIVE_CLOSE" => Some(NativeCloseType::Cooperative),
                    "LOCAL_FORCE_CLOSE" => Some(NativeCloseType::LocalForce),
                    "REMOTE_FORCE_CLOSE" => Some(NativeCloseType::RemoteForce),
                    "BREACH_CLOSE" => Some(NativeCloseType::Breach),
                    "FUNDING_CANCELED" => Some(NativeCloseType::FundingCanceled),
                    "ABANDONED" => Some(NativeCloseType::Abandoned),
                    _ => None,
                },
                Value::Number(v) => match v.as_u64() {
                    Some(0) => Some(NativeCloseType::Cooperative),
                    Some(1) => Some(NativeCloseType::LocalForce),
                    Some(2) => Some(NativeCloseType::RemoteForce),
                    Some(3) => Some(NativeCloseType::Breach),
                    Some(4) => Some(NativeCloseType::FundingCanceled),
                    Some(5) => Some(NativeCloseType::Abandoned),
                    _ => None,
                },
                Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => None,
            }
            .ok_or(Error::InvalidField("close_type", Cause::Rejected))
        })
        .transpose()
}
