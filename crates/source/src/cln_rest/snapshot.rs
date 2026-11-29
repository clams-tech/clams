#![doc = "Core Lightning history snapshot and its records."]
use super::{DecodeError, SnapshotRequest, page};
use crate::Cause;
use crate::native_json;
use bitcoin::{OutPoint, Txid};
use serde_json::{Map, Value};
use std::collections::BTreeSet;

#[doc = r" Bounded exact history rows. Absence is not deletion or completeness authority."]
#[derive(Clone, PartialEq, Eq)]
pub struct HistorySnapshot<'a> {
    records: Vec<HistoryRecord<'a>>,
}

impl<'a> HistorySnapshot<'a> {
    #[doc = r" Original records in provider order, with unique checked native identities."]
    #[must_use]
    pub fn records(&self) -> &[HistoryRecord<'a>] {
        &self.records
    }
}

#[doc = r" One retained row; identity does not imply ownership, finality or accounting purpose."]
#[derive(Clone, PartialEq, Eq)]
pub struct HistoryRecord<'a> {
    original: &'a [u8],
    identity: String,
}

impl<'a> HistoryRecord<'a> {
    #[doc = r" Exact row bytes borrowed from the retained response."]
    #[must_use]
    pub const fn original(&self) -> &'a [u8] {
        self.original
    }

    #[doc = r" Canonical transaction ID or funding/wallet outpoint, scoped by request kind."]
    #[must_use]
    pub fn identity(&self) -> &str {
        &self.identity
    }
}

pub(super) fn decode<'a>(
    bytes: &'a [u8],
    field: &'static str,
    request: SnapshotRequest,
) -> Result<HistorySnapshot<'a>, DecodeError> {
    let raw = page::raw_page(
        bytes,
        field,
        usize::try_from(request.max_records())
            .map_err(|error| DecodeError::InvalidField(Cause::from(error)))?,
    )?;
    let mut identities = BTreeSet::new();
    let mut records = Vec::with_capacity(raw.records.len());
    for row in raw.records {
        let original = row.get().as_bytes();
        let object = native_json::object(original).map_err(DecodeError::InvalidJson)?;
        let identity = match field {
            "transactions" => transaction_id(&object)?.to_string(),
            "outputs" => outpoint(&object, "txid", "output")?.to_string(),
            "closedchannels" => outpoint(&object, "funding_txid", "funding_outnum")?.to_string(),
            _ => return Err(DecodeError::InvalidField(Cause::Rejected)),
        };
        if !identities.insert(identity.clone()) {
            return Err(DecodeError::InvalidIdentity(Cause::Rejected));
        }
        records.push(HistoryRecord { original, identity });
    }
    Ok(HistorySnapshot { records })
}

fn txid(object: &Map<String, Value>, field: &str) -> Result<Txid, DecodeError> {
    let text = object
        .get(field)
        .and_then(Value::as_str)
        .ok_or(DecodeError::InvalidIdentity(Cause::Rejected))?;
    let id: Txid = text
        .parse()
        .map_err(|error| DecodeError::InvalidIdentity(Cause::from(error)))?;
    if id.to_string() != text {
        return Err(DecodeError::InvalidIdentity(Cause::Rejected));
    }
    Ok(id)
}

pub(super) fn outpoint(
    object: &Map<String, Value>,
    hash: &str,
    index: &str,
) -> Result<OutPoint, DecodeError> {
    let vout =
        crate::native_json::u32_value(object.get(index)).map_err(DecodeError::InvalidIdentity)?;
    Ok(OutPoint {
        txid: txid(object, hash)?,
        vout,
    })
}

pub(super) fn transaction_id(object: &Map<String, Value>) -> Result<Txid, DecodeError> {
    txid(object, "hash")
}

impl std::fmt::Debug for HistorySnapshot<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("HistorySnapshot(<redacted>)")
    }
}

impl std::fmt::Debug for HistoryRecord<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("HistoryRecord(<redacted>)")
    }
}
