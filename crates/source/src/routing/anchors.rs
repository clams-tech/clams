#![doc = "Commitment and resolution anchors of native channel records."]
use super::{
    ChannelDecodeError as Error, NativeResolutionAnchor, NativeResolutionOutcome as Outcome,
    NativeResolutionType as Type, decode,
};
use crate::Cause;
use base64::{Engine, engine::general_purpose::STANDARD};
use bitcoin::{OutPoint, Txid, hashes::Hash};
use serde_json::{Map, Value};

#[doc = "CLN onchaind names the outpoint in its pending or broadcast wallet-return proposal."]
pub(super) fn delayed_return(raw: &Map<String, Value>) -> Result<Option<OutPoint>, Error> {
    let Some(statuses) = raw.get("status") else {
        return Ok(None);
    };
    let statuses = statuses
        .as_array()
        .ok_or(Error::InvalidField("status", Cause::Rejected))?;
    let point = statuses
        .iter()
        .filter_map(Value::as_str)
        .find_map(|status| {
            let text = status
                .strip_prefix("ONCHAIN:")?
                .strip_suffix(") using OUR_DELAYED_RETURN_TO_WALLET")?;
            let (_, point) = text.rsplit_once(" DELAYED_OUTPUT_TO_US (")?;
            Some(point)
        });
    point
        .map(|text| {
            text.parse()
                .map_err(|error| Error::InvalidField("status", Cause::from(error)))
        })
        .transpose()
}

pub(super) fn commitments(raw: &Map<String, Value>) -> Result<Vec<Txid>, Error> {
    let mut txids = Vec::new();
    if let Some(txid) = decode::txid(raw, "scratch_txid")? {
        txids.push(txid);
    }
    if let Some(inflight) = raw.get("inflight") {
        for entry in inflight
            .as_array()
            .ok_or(Error::InvalidField("inflight", Cause::Rejected))?
        {
            let entry = entry
                .as_object()
                .ok_or(Error::InvalidField("inflight", Cause::Rejected))?;
            if let Some(txid) = decode::txid(entry, "scratch_txid")? {
                txids.push(txid);
            }
        }
    }
    txids.sort_unstable();
    txids.dedup();
    Ok(txids)
}
pub(super) fn resolutions(raw: &Map<String, Value>) -> Result<Vec<NativeResolutionAnchor>, Error> {
    let Some(entries) = raw.get("resolutions") else {
        return Ok(Vec::new());
    };
    let entries = entries
        .as_array()
        .ok_or(Error::InvalidField("resolutions", Cause::Rejected))?;
    let mut anchors = Vec::new();
    for entry in entries {
        let entry = entry
            .as_object()
            .ok_or(Error::InvalidField("resolutions", Cause::Rejected))?;
        let outpoint = entry
            .get("outpoint")
            .ok_or(Error::MissingField("outpoint"))?
            .as_object()
            .ok_or(Error::InvalidField("outpoint", Cause::Rejected))?;

        let sweep_txid = decode::string(entry, "sweep_txid")?
            .filter(|s| !s.is_empty())
            .map(|s| {
                s.parse()
                    .map_err(|error| Error::InvalidField("sweep_txid", Cause::from(error)))
            })
            .transpose()?;
        anchors.push(NativeResolutionAnchor {
            outpoint: lnd_outpoint(outpoint)?,
            resolution_type: enumerated(entry, "resolution_type", RESOLUTION_TYPES)?,
            outcome: enumerated(entry, "outcome", OUTCOMES)?,
            amount_sat: amount(entry)?,
            sweep_txid,
        });
    }
    anchors.sort_unstable();
    anchors.dedup();
    Ok(anchors)
}
fn lnd_outpoint(raw: &Map<String, Value>) -> Result<OutPoint, Error> {
    let text = decode::string(raw, "txid_str")?
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.parse::<Txid>()
                .map_err(|error| Error::InvalidField("txid_str", Cause::from(error)))
        })
        .transpose()?;

    let bytes = decode::string(raw, "txid_bytes")?
        .filter(|s| !s.is_empty())
        .map(|s| {
            let bytes = if let Some(bytes) = crate::bytes32::decode_hex(s) {
                bytes
            } else {
                let decoded = STANDARD
                    .decode(s)
                    .map_err(|error| Error::InvalidField("txid_bytes", Cause::from(error)))?;
                decoded
                    .try_into()
                    .map_err(|error| Error::InvalidField("txid_bytes", Cause::from(error)))?
            };
            Ok::<_, Error>(Txid::from_byte_array(bytes))
        })
        .transpose()?;
    let txid = resolution_txid(text, bytes)?;
    let index = decode::integer(
        raw,
        "output_index",
        crate::native_json::NativeAmountText::Plain,
    )?
    .unwrap_or(0);
    let vout = u32::try_from(index)
        .map_err(|error| Error::InvalidField("output_index", Cause::from(error)))?;
    Ok(OutPoint { txid, vout })
}
#[doc = r" Reconciles the textual and byte forms of one LND resolution outpoint txid."]
pub(super) fn resolution_txid(text: Option<Txid>, bytes: Option<Txid>) -> Result<Txid, Error> {
    match (text, bytes) {
        (Some(a), Some(b)) if a != b => Err(Error::InvalidField("txid_bytes", Cause::Rejected)),
        (Some(txid), _) | (_, Some(txid)) => Ok(txid),
        (None, None) => Err(Error::MissingField("txid_str/txid_bytes")),
    }
}
pub(super) const RESOLUTION_TYPES: &[(&str, u64, Type)] = &[
    ("ANCHOR", 1, Type::Anchor),
    ("INCOMING_HTLC", 2, Type::IncomingHtlc),
    ("OUTGOING_HTLC", 3, Type::OutgoingHtlc),
    ("COMMIT", 4, Type::Commit),
];
pub(super) const OUTCOMES: &[(&str, u64, Outcome)] = &[
    ("CLAIMED", 1, Outcome::Claimed),
    ("UNCLAIMED", 2, Outcome::Unclaimed),
    ("ABANDONED", 3, Outcome::Abandoned),
    ("FIRST_STAGE", 4, Outcome::FirstStage),
    ("TIMEOUT", 5, Outcome::Timeout),
];
fn enumerated<T: Copy>(
    raw: &Map<String, Value>,
    field: &'static str,
    table: &[(&str, u64, T)],
) -> Result<T, Error> {
    let value = raw.get(field).ok_or(Error::MissingField(field))?;
    table
        .iter()
        .find(|(name, number, _)| match value {
            Value::String(text) => text == name,
            Value::Number(native) => native.as_u64() == Some(*number),
            Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => false,
        })
        .map(|(_, _, variant)| *variant)
        .ok_or(Error::InvalidField(field, Cause::Rejected))
}
fn amount(raw: &Map<String, Value>) -> Result<u64, Error> {
    signed_amount(
        decode::integer(
            raw,
            "amount_sat",
            crate::native_json::NativeAmountText::Plain,
        )?
        .ok_or(Error::MissingField("amount_sat"))?,
    )
}
#[doc = r" A resolution amount, representable as LND's non-negative `int64`."]
pub(super) fn signed_amount(value: u64) -> Result<u64, Error> {
    if i64::try_from(value).is_err() {
        return Err(Error::InvalidField("amount_sat", Cause::Rejected));
    }
    Ok(value)
}
