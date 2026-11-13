#![doc = "Indexed LND page specification and records."]
use super::DecodeError;
use super::index_fields::{IndexFields, IndexKeys, IndexedRecords};
use crate::Cause;
use crate::native_json::{self};
use crate::raw_records::{UniqueObject, from_exact};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub(super) struct PageSpec {
    pub(super) array_field: &'static str,
    pub(super) identity_field: &'static str,
    pub(super) expected: &'static str,
}

pub(super) struct IndexedPage<'a> {
    pub(super) records: Vec<IndexedRecord<'a>>,
    pub(super) next_offset: u64,
}

pub(super) struct IndexedRecord<'a> {
    pub(super) original: &'a [u8],
    pub(super) index: u64,
}

pub(super) fn decode(
    bytes: &[u8],
    offset: u64,
    limit: u16,
    spec: PageSpec,
) -> Result<IndexedPage<'_>, DecodeError> {
    let raw = from_exact(
        bytes,
        UniqueObject {
            fields: IndexFields::new(
                IndexKeys {
                    records: spec.array_field,
                    records_expecting: "a bounded LND record array",
                    first: "first_index_offset",
                    last: "last_index_offset",
                },
                usize::from(limit),
            ),
            expecting: spec.expected,
        },
    )
    .map_err(DecodeError::InvalidJson)?;
    if raw.too_large {
        return Err(DecodeError::PageTooLarge(Cause::Rejected));
    }
    validate_page(raw, offset, spec.identity_field)
}

fn validate_page<'a>(
    raw: IndexedRecords<'a>,
    offset: u64,
    identity_field: &str,
) -> Result<IndexedPage<'a>, DecodeError> {
    let (Some(first_offset), Some(last_offset)) = (raw.first, raw.last) else {
        return Err(DecodeError::InvalidJson(Cause::Rejected));
    };
    let mut previous = offset;
    let mut identities = BTreeSet::new();
    let records = raw
        .records
        .into_iter()
        .map(|raw| {
            let original = raw.get().as_bytes();
            let object = native_json::object(original).map_err(DecodeError::InvalidJson)?;
            let index = native_u64(object.get(identity_field))?;
            if index == 0 || index <= previous || !identities.insert(index) {
                return Err(DecodeError::InvalidOrder(Cause::Rejected));
            }
            previous = index;
            Ok(IndexedRecord { original, index })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if records.is_empty() {
        if first_offset != 0 || last_offset != 0 {
            return Err(DecodeError::InvalidOrder(Cause::Rejected));
        }
        return Ok(IndexedPage {
            records,
            next_offset: offset,
        });
    }
    if records.first().map(|record| record.index) != Some(first_offset) || last_offset != previous {
        return Err(DecodeError::InvalidOrder(Cause::Rejected));
    }
    Ok(IndexedPage {
        records,
        next_offset: previous,
    })
}

fn native_u64(value: Option<&Value>) -> Result<u64, DecodeError> {
    let text = value
        .and_then(Value::as_str)
        .ok_or(DecodeError::InvalidOrder(Cause::Rejected))?;
    native_json::parse_canonical_u64(text).ok_or(DecodeError::InvalidOrder(Cause::Rejected))
}
