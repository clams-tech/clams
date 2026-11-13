#![doc = r" Shared list-envelope page scanning for the invoice and payment profiles."]

use super::model::{DecodeError, IndexedRows};
use super::scan::{FieldValue, ScanError, scan};
use crate::Cause;
use prost::Message;

#[doc = r" Repeated record field in both list envelopes."]
const RECORD_FIELD: u32 = 1;

struct ListEnvelope<'a> {
    scalars: &'static [u32],
    first_field: u32,
    last_field: u32,
    limit: usize,
    rows: Vec<&'a [u8]>,
    first: Option<u64>,
    last: Option<u64>,
}

impl<'a> ListEnvelope<'a> {
    fn observe(&mut self, number: u32, value: FieldValue<'a>) -> Result<(), DecodeError> {
        match number {
            RECORD_FIELD => {
                let row = value
                    .as_bytes()
                    .ok_or(ScanError::InvalidWire(Cause::Rejected))?;
                if self.rows.len() >= self.limit {
                    return Err(DecodeError::PageTooLarge);
                }
                self.rows.push(row);
            }
            number if number == self.first_field => {
                self.first = Some(
                    value
                        .as_varint()
                        .ok_or(ScanError::InvalidWire(Cause::Rejected))?,
                );
            }
            number if number == self.last_field => {
                self.last = Some(
                    value
                        .as_varint()
                        .ok_or(ScanError::InvalidWire(Cause::Rejected))?,
                );
            }
            number if self.scalars.contains(&number) => {
                value
                    .as_varint()
                    .ok_or(ScanError::InvalidWire(Cause::Rejected))?;
            }
            _ => {}
        }
        Ok(())
    }
}

#[doc = r" Exact nested record bytes paired with their positive native index."]
type NativeRows<'a> = Vec<(&'a [u8], u64)>;

#[doc = r" Scans one list envelope: collects exact nested record byte slices, the"]
#[doc = r" first/last index offsets, and enforces the requested row cap. Known"]
#[doc = r" non-repeated envelope scalars other than first/last must use the varint"]
#[doc = r" wire type; distinct duplicates are already rejected by the scan. Unknown"]
#[doc = r" fields are preserved. Then validates each record and checks positive,"]
#[doc = r" strictly increasing, exclusive offsets; returns records with their native"]
#[doc = r" indexes and the next exclusive offset. An empty page requires absent"]
#[doc = r" (proto3 zero) first/last offsets and returns the unchanged request offset."]
pub(super) fn list_page<'a, F>(
    bytes: &'a [u8],
    offset: u64,
    limit: usize,
    scalars: &'static [u32],
    first_field: u32,
    last_field: u32,
    mut decode_row: F,
) -> Result<(NativeRows<'a>, u64), DecodeError>
where
    F: FnMut(&'a [u8]) -> Result<u64, DecodeError>,
{
    let mut envelope = ListEnvelope {
        scalars,
        first_field,
        last_field,
        limit,
        rows: Vec::with_capacity(limit.min(1000)),
        first: None,
        last: None,
    };
    scan::<_, DecodeError>(bytes, scalars, |number, value| {
        envelope.observe(number, value)
    })?;
    let ListEnvelope {
        rows, first, last, ..
    } = envelope;
    let (first, last) = (first.unwrap_or(0), last.unwrap_or(0));
    let mut previous = offset;
    let mut indexed = Vec::with_capacity(rows.len());
    for row in rows {
        let index = decode_row(row)?;
        if index <= previous {
            return Err(DecodeError::InvalidOrder(Cause::Rejected));
        }
        previous = index;
        indexed.push((row, index));
    }
    if indexed.is_empty() {
        if first != 0 || last != 0 {
            return Err(DecodeError::InvalidOrder(Cause::Rejected));
        }
        return Ok((indexed, offset));
    }
    let Some((_, first_index)) = indexed.first() else {
        return Err(DecodeError::InvalidOrder(Cause::Rejected));
    };
    if first != *first_index || last != previous {
        return Err(DecodeError::InvalidOrder(Cause::Rejected));
    }
    Ok((indexed, previous))
}

#[doc = r" Field numbers that distinguish one LND list envelope and its row message."]
pub(super) struct ListSpec {
    pub envelope_scalars: &'static [u32],
    pub first_field: u32,
    pub last_field: u32,
    pub row_scalars: &'static [u32],
}

#[doc = r" Decodes one list envelope into typed records keyed by the row message's native index."]
pub(super) fn indexed_page<'a, Row: Message + Default, Record>(
    spec: &ListSpec,
    bytes: &'a [u8],
    offset: u64,
    limit: usize,
    index_of: fn(&Row) -> u64,
    make: fn(&'a [u8], u64) -> Record,
) -> Result<IndexedRows<Record>, DecodeError> {
    let (rows, next_offset) = list_page(
        bytes,
        offset,
        limit,
        spec.envelope_scalars,
        spec.first_field,
        spec.last_field,
        |row| {
            scan::<_, ScanError>(row, spec.row_scalars, |_, _| Ok(()))
                .map_err(DecodeError::from)?;
            Row::decode(row)
                .map_err(|error| DecodeError::InvalidWire(Cause::from(error)))
                .map(|message| index_of(&message))
        },
    )?;
    Ok(IndexedRows {
        rows: rows
            .into_iter()
            .map(|(original, index)| make(original, index))
            .collect(),
        next_offset,
    })
}
