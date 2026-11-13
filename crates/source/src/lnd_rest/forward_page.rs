#![doc = "LND forwarding history pages."]
use super::{DecodeError, ForwardPageCursor, ForwardPageRequest};
use crate::Cause;
use crate::native_json::{self};
use crate::raw_records::{
    ObjectFields, RawRecords, UniqueObject, from_exact, records_member, skip_value,
};
use serde::de::MapAccess;
use serde_json::value::RawValue;
use std::fmt;

#[doc = r" One exact native forwarding event borrowed from the retained response."]
#[derive(Clone, PartialEq, Eq)]
pub struct ForwardPageRecord<'a> {
    original: &'a [u8],
    timestamp_ns: u64,
}

impl ForwardPageRecord<'_> {
    #[doc = r" Exact JSON object slice from the response body."]
    #[must_use]
    pub const fn original(&self) -> &[u8] {
        self.original
    }

    #[doc = r" Positive native LND forwarding-log key in Unix nanoseconds."]
    #[must_use]
    pub const fn timestamp_ns(&self) -> u64 {
        self.timestamp_ns
    }
}

#[doc = r" A bounded forwarding-history page with a locally derived resume cursor."]
#[derive(Clone, PartialEq, Eq)]
pub struct ForwardPage<'a> {
    records: Vec<ForwardPageRecord<'a>>,
    next_cursor: ForwardPageCursor,
}

impl<'a> ForwardPage<'a> {
    #[doc = r" Exact native records in strict timestamp order."]
    #[must_use]
    pub fn records(&self) -> &[ForwardPageRecord<'a>] {
        &self.records
    }

    #[doc = r" Cursor for the next request in the same fixed-boundary run."]
    #[must_use]
    pub const fn next_cursor(&self) -> ForwardPageCursor {
        self.next_cursor
    }

    #[doc = r" Whether the response contained no forwarding records."]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

pub(super) fn decode(
    bytes: &[u8],
    request: ForwardPageRequest,
) -> Result<ForwardPage<'_>, DecodeError> {
    let raw = from_exact(
        bytes,
        UniqueObject {
            fields: ForwardFields {
                limit: usize::from(request.limit()),
                records: None,
                last_offset: None,
            },
            expecting: "a bounded LND forwarding-history response",
        },
    )
    .map_err(DecodeError::InvalidJson)?;
    if raw.too_large {
        return Err(DecodeError::PageTooLarge(Cause::Rejected));
    }
    validate_page(raw, request)
}

fn validate_page(
    raw: RawPage<'_>,
    request: ForwardPageRequest,
) -> Result<ForwardPage<'_>, DecodeError> {
    let count = u32::try_from(raw.records.len())
        .map_err(|error| DecodeError::PageTooLarge(Cause::from(error)))?;
    let expected_offset = request
        .index_offset()
        .checked_add(count)
        .ok_or(DecodeError::InvalidOrder(Cause::Rejected))?;
    if raw.last_offset_index != expected_offset {
        return Err(DecodeError::InvalidOrder(Cause::Rejected));
    }

    let mut previous = request.cursor().last_timestamp_ns();
    let end_ns = request
        .end_time()
        .checked_mul(1_000_000_000)
        .ok_or(DecodeError::InvalidOrder(Cause::Rejected))?;
    let records = raw
        .records
        .into_iter()
        .map(|raw| {
            let original = raw.get().as_bytes();
            let object = native_json::object(original).map_err(DecodeError::InvalidJson)?;
            let timestamp_ns = native_timestamp(object.get("timestamp_ns"))?;
            if timestamp_ns <= previous || timestamp_ns > end_ns {
                return Err(DecodeError::InvalidOrder(Cause::Rejected));
            }
            previous = timestamp_ns;
            Ok(ForwardPageRecord {
                original,
                timestamp_ns,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;

    let next_cursor = if records.is_empty() {
        request.cursor()
    } else {
        let final_timestamp = records
            .last()
            .ok_or(DecodeError::InvalidOrder(Cause::Rejected))?
            .timestamp_ns;
        let final_second = final_timestamp / 1_000_000_000;
        let final_second_count = u32::try_from(
            records
                .iter()
                .rev()
                .take_while(|record| record.timestamp_ns / 1_000_000_000 == final_second)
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
            .map_err(|error| DecodeError::InvalidOrder(Cause::from(error)))?
    };
    Ok(ForwardPage {
        records,
        next_cursor,
    })
}

fn native_timestamp(value: Option<&serde_json::Value>) -> Result<u64, DecodeError> {
    let text = value
        .and_then(serde_json::Value::as_str)
        .ok_or(DecodeError::InvalidOrder(Cause::Rejected))?;
    native_json::parse_canonical_u64(text)
        .filter(|value| *value > 0 && i64::try_from(*value).is_ok())
        .ok_or(DecodeError::InvalidOrder(Cause::Rejected))
}

struct RawPage<'a> {
    records: Vec<&'a RawValue>,
    last_offset_index: u32,
    too_large: bool,
}

impl fmt::Debug for ForwardPageRecord<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ForwardPageRecord([redacted])")
    }
}

impl fmt::Debug for ForwardPage<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ForwardPage([redacted])")
    }
}

struct ForwardFields<'de> {
    limit: usize,
    records: Option<RawRecords<'de>>,
    last_offset: Option<u32>,
}

impl<'de> ObjectFields<'de> for ForwardFields<'de> {
    type Output = RawPage<'de>;

    fn field<A: MapAccess<'de>>(&mut self, key: &str, map: &mut A) -> Result<(), A::Error> {
        if key == "forwarding_events" {
            records_member(
                map,
                &mut self.records,
                self.limit,
                "a bounded LND forwarding-event array",
            )
        } else if key == "last_offset_index" {
            self.last_offset = Some(map.next_value::<u32>()?);
            Ok(())
        } else {
            skip_value(map)
        }
    }

    fn finish(self) -> Result<Self::Output, &'static str> {
        let page = self.records.ok_or("missing forwarding events")?;
        Ok(RawPage {
            records: page.records,
            last_offset_index: self.last_offset.ok_or("missing last offset")?,
            too_large: page.too_large,
        })
    }
}
