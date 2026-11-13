#![doc = "Decoding of Core Lightning and LND closing records."]
use super::{ClosingDecodeError as Error, ClosingInitiator, NativeCloseType, NativeClosingRecord};
use crate::Cause;
use crate::native_json::NativeAmountText;
use crate::{OriginalPayload, RecordEncoding, SourceProtocol};
use bitcoin::{OutPoint, Txid};
use serde_json::{Map, Value};

#[doc = r" Decode one retained CLN `listclosedchannels.closedchannels[]` object."]
#[doc = r""]
#[doc = r" Final commitment balance and last commitment txid retain their native meaning;"]
#[doc = r" neither close cause nor closer proves a mutual close or fee allocation."]
#[doc = r" # Errors"]
#[doc = r" Rejects invalid metadata, over-limit bytes, duplicate keys at any depth,"]
#[doc = r" malformed fields and missing funding anchors. JSON nesting is parser-bounded."]
pub fn decode_cln_closing_record(
    payload: &OriginalPayload,
    max_bytes: usize,
) -> Result<NativeClosingRecord, Error> {
    let fields = object(payload, max_bytes)?;
    let funding_txid = txid(&fields, "funding_txid")?.ok_or(Error::MissingField("funding_txid"))?;
    let vout = integer(&fields, "funding_outnum", NativeAmountText::Plain)?
        .ok_or(Error::MissingField("funding_outnum"))?;
    let vout = u32::try_from(vout)
        .map_err(|error| Error::InvalidField("funding_outnum", Cause::from(error)))?;
    let capacity_sat = integer(&fields, "total_msat", NativeAmountText::Msat)?
        .map(|value| {
            if value % 1000 != 0 {
                Err(Error::InvalidField("total_msat", Cause::Rejected))
            } else {
                Ok(value / 1000)
            }
        })
        .transpose()?;
    let close_cause = string(&fields, "close_cause")?.map(str::to_owned);
    if close_cause.as_deref().is_some_and(|cause| {
        !matches!(
            cause,
            "unknown" | "local" | "user" | "remote" | "protocol" | "onchain"
        )
    }) {
        return Err(Error::InvalidField("close_cause", Cause::Rejected));
    }
    Ok(NativeClosingRecord {
        protocol: SourceProtocol::Cln,
        outpoint: OutPoint {
            txid: funding_txid,
            vout,
        },
        short_channel_id: None,
        closing_txid: None,
        close_height: None,
        last_commitment_txid: txid(&fields, "last_commitment_txid")?,
        capacity_sat,
        final_to_us_msat: integer(&fields, "final_to_us_msat", NativeAmountText::Msat)?,
        to_us_msat: integer(&fields, "to_us_msat", NativeAmountText::Msat)?,
        settled_balance_sat: None,
        time_locked_balance_sat: None,
        opener: cln_initiator(&fields, "opener")?,
        closer: cln_initiator(&fields, "closer")?,
        close_type: None,
        close_cause,
    })
}

#[doc = r" Decode one retained LND `ClosedChannels.channels[]` object."]
#[doc = r""]
#[doc = r" Settled and time-locked balances are observations at closure, not reconstructed"]
#[doc = r" pre-fee balances. Missing protobuf JSON fields remain unknown, including enum"]
#[doc = r" zero defaults; close classification does not prove a protocol exchange."]
#[doc = r" # Errors"]
#[doc = r" Rejects invalid metadata, over-limit bytes, duplicate keys at any depth,"]
#[doc = r" malformed fields and missing funding anchors. JSON nesting is parser-bounded."]
pub fn decode_lnd_closing_record(
    payload: &OriginalPayload,
    max_bytes: usize,
) -> Result<NativeClosingRecord, Error> {
    let fields = object(payload, max_bytes)?;
    lnd_closing_fields(&fields)
}

#[doc = r" Decode the fields of one parsed LND `ClosedChannels.channels[]` object."]
pub(crate) fn lnd_closing_fields(
    fields: &Map<String, Value>,
) -> Result<NativeClosingRecord, Error> {
    let outpoint = string(fields, "channel_point")?
        .ok_or(Error::MissingField("channel_point"))?
        .parse()
        .map_err(|error| Error::InvalidField("channel_point", Cause::from(error)))?;
    let close_type = enum_index(
        fields,
        "close_type",
        &[
            "COOPERATIVE_CLOSE",
            "LOCAL_FORCE_CLOSE",
            "REMOTE_FORCE_CLOSE",
            "BREACH_CLOSE",
            "FUNDING_CANCELED",
            "ABANDONED",
        ],
    )?
    .map(|index| lnd_number(index, "close_type", NativeCloseType::from_lnd_number))
    .transpose()?;
    Ok(NativeClosingRecord {
        protocol: SourceProtocol::Lnd,
        outpoint,
        short_channel_id: integer(fields, "chan_id", NativeAmountText::Plain)?
            .filter(|scid| *scid > 0),
        closing_txid: txid(fields, "closing_tx_hash")?,
        close_height: close_height(fields)?,
        last_commitment_txid: None,
        capacity_sat: lnd_amount(fields, "capacity")?,
        final_to_us_msat: None,
        to_us_msat: None,
        settled_balance_sat: lnd_amount(fields, "settled_balance")?,
        time_locked_balance_sat: lnd_amount(fields, "time_locked_balance")?,
        opener: lnd_initiator(fields, "open_initiator")?,
        closer: lnd_initiator(fields, "close_initiator")?,
        close_type,
        close_cause: None,
    })
}
fn object(payload: &OriginalPayload, max_bytes: usize) -> Result<Map<String, Value>, Error> {
    if payload.bytes.len() > max_bytes {
        return Err(Error::PayloadTooLarge);
    }
    if payload.encoding != RecordEncoding::Json {
        return Err(Error::UnsupportedEncoding);
    }
    crate::native_json::object(&payload.bytes).map_err(Error::InvalidJson)
}
fn string<'a>(
    fields: &'a Map<String, Value>,
    field: &'static str,
) -> Result<Option<&'a str>, Error> {
    fields
        .get(field)
        .map(|value| {
            value
                .as_str()
                .ok_or(Error::InvalidField(field, Cause::Rejected))
        })
        .transpose()
}
fn txid(fields: &Map<String, Value>, field: &'static str) -> Result<Option<Txid>, Error> {
    string(fields, field)?
        .map(|text| {
            text.parse()
                .map_err(|error| Error::InvalidField(field, Cause::from(error)))
        })
        .transpose()
}
fn integer(
    fields: &Map<String, Value>,
    field: &'static str,
    unit: NativeAmountText,
) -> Result<Option<u64>, Error> {
    fields
        .get(field)
        .map(|value| {
            crate::native_json::native_integer(value, unit)
                .ok_or(Error::InvalidField(field, Cause::Rejected))
        })
        .transpose()
}
fn lnd_amount(fields: &Map<String, Value>, field: &'static str) -> Result<Option<u64>, Error> {
    let value = integer(fields, field, NativeAmountText::Plain)?;
    if value.is_some_and(|value| i64::try_from(value).is_err()) {
        return Err(Error::InvalidField(field, Cause::Rejected));
    }
    Ok(value)
}
fn close_height(fields: &Map<String, Value>) -> Result<Option<u32>, Error> {
    integer(fields, "close_height", NativeAmountText::Plain)?
        .filter(|height| *height > 0)
        .map(|height| {
            u32::try_from(height)
                .map_err(|error| Error::InvalidField("close_height", Cause::from(error)))
        })
        .transpose()
}
fn cln_initiator(
    fields: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<ClosingInitiator>, Error> {
    string(fields, field)?
        .map(|value| match value {
            "local" => Ok(ClosingInitiator::Local),
            "remote" => Ok(ClosingInitiator::Remote),
            _ => Err(Error::InvalidField(field, Cause::Rejected)),
        })
        .transpose()
}
fn enum_index(
    fields: &Map<String, Value>,
    field: &'static str,
    names: &[&str],
) -> Result<Option<usize>, Error> {
    fields
        .get(field)
        .map(|value| {
            let index = match value {
                Value::String(name) => names.iter().position(|candidate| *candidate == name),
                Value::Number(number) => number
                    .as_u64()
                    .map(usize::try_from)
                    .transpose()
                    .map_err(|error| Error::InvalidField(field, Cause::from(error)))?,
                Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => None,
            };
            index
                .filter(|index| *index < names.len())
                .ok_or(Error::InvalidField(field, Cause::Rejected))
        })
        .transpose()
}
fn lnd_initiator(
    fields: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<ClosingInitiator>, Error> {
    enum_index(
        fields,
        field,
        &[
            "INITIATOR_UNKNOWN",
            "INITIATOR_LOCAL",
            "INITIATOR_REMOTE",
            "INITIATOR_BOTH",
        ],
    )?
    .map(|index| lnd_number(index, field, ClosingInitiator::from_lnd_number))
    .transpose()
}
fn lnd_number<T>(
    index: usize,
    field: &'static str,
    variant: impl FnOnce(u64) -> Option<T>,
) -> Result<T, Error> {
    let number =
        u64::try_from(index).map_err(|error| Error::InvalidField(field, Cause::from(error)))?;
    variant(number).ok_or(Error::InvalidField(field, Cause::Rejected))
}
