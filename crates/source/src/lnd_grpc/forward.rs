#![doc = r" `ForwardingHistoryResponse` page decoding in LND's nanosecond series."]

use super::model::{DecodeError, ForwardPage, ForwardRecord};
use super::scan::{ScanError, scan};
use crate::Cause;
use crate::lnd_rest::{ForwardPageCursor, ForwardPageRequest};
use lnd_rs::proto::lnrpc::ForwardingEvent;
use prost::Message;

#[doc = r" Repeated forwarding event field of `ForwardingHistoryResponse`."]
const RECORD_FIELD: u32 = 1;
#[doc = r" `ForwardingHistoryResponse` non-repeated fields."]
const RESPONSE_SCALARS: &[u32] = &[2];
#[doc = r" `ForwardingHistoryResponse.last_offset_index` field number."]
const LAST_OFFSET: u32 = 2;
#[doc = r" Deprecated `ForwardingEvent.timestamp` field number."]
pub(crate) const EVENT_TIMESTAMP_FIELD: u32 = 1;
#[doc = r" `ForwardingEvent.timestamp_ns` field number."]
pub(crate) const EVENT_TIMESTAMP_NS_FIELD: u32 = 11;
#[doc = r" `ForwardingEvent` non-repeated fields."]
pub(crate) const EVENT_SCALARS: &[u32] = &[
    EVENT_TIMESTAMP_FIELD,
    2,
    4,
    5,
    6,
    7,
    8,
    9,
    10,
    EVENT_TIMESTAMP_NS_FIELD,
    12,
    13,
];
#[doc = r" Nanoseconds in one whole second."]
const NS_PER_SECOND: u64 = 1_000_000_000;

#[doc = r" Decodes one forwarding-history envelope and its exact nested event rows."]
#[doc = r""]
#[doc = r" The envelope's `last_offset_index` must equal the request's native"]
#[doc = r" positional offset plus the returned row count. Each row's `timestamp_ns`"]
#[doc = r" must be positive, within LND's signed nanosecond domain and the fixed"]
#[doc = r" request end second, and strictly increasing after the request cursor. Only"]
#[doc = r" an empty page seals; a nonempty page derives the next cursor from the"]
#[doc = r" final-second suffix, matching the REST forward contract."]
pub(super) fn forward_page(
    bytes: &[u8],
    request: ForwardPageRequest,
) -> Result<ForwardPage<'_>, DecodeError> {
    let limit = usize::from(request.limit());
    let mut raw_rows: Vec<&[u8]> = Vec::with_capacity(limit);
    let mut last_offset = None;
    scan::<_, DecodeError>(bytes, RESPONSE_SCALARS, |number, value| {
        match number {
            RECORD_FIELD => {
                let row = value
                    .as_bytes()
                    .ok_or(ScanError::InvalidWire(Cause::Rejected))?;
                if raw_rows.len() >= limit {
                    return Err(DecodeError::PageTooLarge);
                }
                raw_rows.push(row);
            }
            LAST_OFFSET => {
                let offset = value
                    .as_varint()
                    .ok_or(ScanError::InvalidWire(Cause::Rejected))?;
                if offset > u64::from(u32::MAX) {
                    return Err(ScanError::InvalidWire(Cause::Rejected).into());
                }
                last_offset = Some(offset);
            }
            _ => {}
        }
        Ok(())
    })?;
    let row_count = u64::try_from(raw_rows.len())
        .map_err(|error| DecodeError::InvalidOrder(Cause::from(error)))?;
    let expected = u64::from(request.index_offset())
        .checked_add(row_count)
        .ok_or(DecodeError::InvalidOrder(Cause::Rejected))?;
    if last_offset.unwrap_or(0) != expected {
        return Err(DecodeError::InvalidOrder(Cause::Rejected));
    }
    let rows = ordered_rows(raw_rows, request)?;
    let next_cursor = next_cursor(&rows, request)?;
    Ok(ForwardPage { rows, next_cursor })
}

#[doc = r" Decodes each event row and enforces strictly increasing in-window timestamps."]
fn ordered_rows(
    raw_rows: Vec<&[u8]>,
    request: ForwardPageRequest,
) -> Result<Vec<ForwardRecord<'_>>, DecodeError> {
    let end_ns = request
        .end_time()
        .checked_mul(NS_PER_SECOND)
        .ok_or(DecodeError::InvalidOrder(Cause::Rejected))?;
    let mut previous = request.cursor().last_timestamp_ns();
    let mut rows = Vec::with_capacity(raw_rows.len());
    for original in raw_rows {
        scan::<_, ScanError>(original, EVENT_SCALARS, |_, _| Ok(())).map_err(DecodeError::from)?;
        let timestamp_ns = ForwardingEvent::decode(original)
            .map_err(|error| DecodeError::InvalidWire(Cause::from(error)))?
            .timestamp_ns;
        if timestamp_ns == 0
            || timestamp_ns > i64::MAX.cast_unsigned()
            || timestamp_ns > end_ns
            || timestamp_ns <= previous
        {
            return Err(DecodeError::InvalidOrder(Cause::Rejected));
        }
        previous = timestamp_ns;
        rows.push(ForwardRecord {
            original,
            timestamp_ns,
        });
    }
    Ok(rows)
}

#[doc = r" Derives the next cursor from the final-second suffix, or keeps it for an empty page."]
fn next_cursor(
    rows: &[ForwardRecord<'_>],
    request: ForwardPageRequest,
) -> Result<ForwardPageCursor, DecodeError> {
    let Some(final_row) = rows.last() else {
        return Ok(request.cursor());
    };
    let final_timestamp = final_row.timestamp_ns;
    let final_second = final_timestamp / NS_PER_SECOND;
    let final_second_count = u32::try_from(
        rows.iter()
            .rev()
            .take_while(|row| row.timestamp_ns / NS_PER_SECOND == final_second)
            .count(),
    )
    .map_err(|error| DecodeError::InvalidOrder(Cause::from(error)))?;
    let offset = if final_second == request.start_time() {
        request
            .index_offset()
            .checked_add(final_second_count)
            .ok_or(DecodeError::InvalidOrder(Cause::Rejected))?
    } else {
        final_second_count
    };
    ForwardPageCursor::new(final_timestamp, offset)
        .map_err(|error| DecodeError::InvalidOrder(Cause::from(error)))
}
