#![doc = "Decoding of Core Lightning peer channels keyed by funding outpoint."]
use super::{DecodeError, PeerChannelRecord, PeerChannelsRequest, PeerChannelsSnapshot};
use crate::Cause;
use crate::raw_records::{from_exact, records_object};
use bitcoin::OutPoint;
use serde_json::Value;
use std::collections::BTreeSet;

pub(super) fn decode(
    bytes: &[u8],
    request: PeerChannelsRequest,
) -> Result<PeerChannelsSnapshot<'_>, DecodeError> {
    let raw = from_exact(
        bytes,
        records_object(
            "channels",
            usize::from(request.max_records()),
            "a Core Lightning peer-channel snapshot",
        ),
    )
    .map_err(DecodeError::InvalidJson)?;
    if raw.too_large {
        return Err(DecodeError::PageTooLarge);
    }
    let mut outpoints = BTreeSet::new();
    let records = raw
        .records
        .into_iter()
        .map(|raw| {
            let original = raw.get().as_bytes();
            let object = crate::native_json::object(original).map_err(DecodeError::InvalidJson)?;
            let outpoint = canonical_outpoint(&object)?;
            if !outpoints.insert(outpoint) {
                return Err(DecodeError::InvalidIdentity(Cause::Rejected));
            }
            Ok(PeerChannelRecord { original, outpoint })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PeerChannelsSnapshot { records })
}

pub(super) fn canonical_outpoint(
    object: &serde_json::Map<String, Value>,
) -> Result<OutPoint, DecodeError> {
    let txid = object
        .get("funding_txid")
        .and_then(Value::as_str)
        .ok_or(DecodeError::InvalidIdentity(Cause::Rejected))?;
    let outnum = object
        .get("funding_outnum")
        .and_then(Value::as_u64)
        .ok_or(DecodeError::InvalidIdentity(Cause::Rejected))?;
    let txid = txid
        .parse()
        .map_err(|error| DecodeError::InvalidIdentity(Cause::from(error)))?;
    let vout =
        u32::try_from(outnum).map_err(|error| DecodeError::InvalidIdentity(Cause::from(error)))?;
    Ok(OutPoint { txid, vout })
}

