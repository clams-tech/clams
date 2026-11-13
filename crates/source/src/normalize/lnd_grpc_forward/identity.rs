#![doc = r" Wire-safe stable identity for LND gRPC `ForwardingEvent` rows."]

use super::super::{NormalizeError, invalid, invalid_caused};
use super::{DATASET, PROTOCOL};
use crate::Cause;
use crate::lnd_grpc::{
    EVENT_SCALARS, EVENT_TIMESTAMP_FIELD, EVENT_TIMESTAMP_NS_FIELD, ScanError, scan,
};

#[doc = r" LND gRPC `ForwardingEvent` row fields recovered for stable identity"]
#[doc = r" evidence."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RowIdentity {
    pub(super) timestamp_ns: u64,
    pub(super) deprecated_timestamp: Result<u64, ScanError>,
}

#[doc = r" Strictly scans one LND `ForwardingEvent` row, rejecting duplicate"]
#[doc = r" non-repeated fields and malformed wire data, and recovers the native"]
#[doc = r" timestamp identity."]
pub(super) fn scan_forward_row(bytes: &[u8]) -> Result<RowIdentity, NormalizeError> {
    let mut timestamp_ns = None;
    let mut deprecated_timestamp = Ok(0);
    scan::<_, ScanError>(bytes, EVENT_SCALARS, |number, value| {
        if number == EVENT_TIMESTAMP_NS_FIELD {
            timestamp_ns = Some(
                value
                    .as_varint()
                    .ok_or(ScanError::InvalidWire(Cause::Rejected))?,
            );
        }
        if number == EVENT_TIMESTAMP_FIELD {
            deprecated_timestamp = value
                .as_varint()
                .ok_or(ScanError::InvalidWire(Cause::Rejected));
        }
        Ok(())
    })
    .map_err(|error| match error {
        ScanError::InvalidWire(cause) => invalid_caused(
            PROTOCOL,
            DATASET,
            "invalid LND forward protobuf wire",
            cause,
        ),
        ScanError::DuplicateField => invalid(
            PROTOCOL,
            DATASET,
            "duplicate non-repeated LND forward field",
        ),
    })?;
    Ok(RowIdentity {
        timestamp_ns: timestamp_ns.unwrap_or(0),
        deprecated_timestamp,
    })
}
