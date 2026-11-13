#![doc = r" Wire-safe stable identity for LND gRPC `Invoice` rows."]

use super::super::{NormalizeError, invalid, invalid_caused};
use super::{ADD_INDEX_FIELD, DATASET, PROTOCOL, SETTLE_INDEX_FIELD, STATE_FIELD};
use crate::Cause;
use crate::lnd_grpc::{INVOICE_SCALARS, ScanError, scan};

#[doc = r" LND gRPC `Invoice` row fields recovered for stable identity evidence."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RowIdentity {
    pub(super) add_index: u64,
    pub(super) settle_index: u64,
    pub(super) state: i32,
}

#[doc = r" Strictly scans one LND `Invoice` row, rejecting duplicate non-repeated"]
#[doc = r" fields and malformed wire data, and recovers identity fields."]
pub(super) fn scan_invoice_row(bytes: &[u8]) -> Result<RowIdentity, NormalizeError> {
    let mut add_index = None;
    let mut settle_index = None;
    let mut state = None;
    scan::<_, ScanError>(bytes, INVOICE_SCALARS, |number, value| match number {
        ADD_INDEX_FIELD => {
            add_index = Some(
                value
                    .as_varint()
                    .ok_or(ScanError::InvalidWire(Cause::Rejected))?,
            );
            Ok(())
        }
        SETTLE_INDEX_FIELD => {
            settle_index = Some(
                value
                    .as_varint()
                    .ok_or(ScanError::InvalidWire(Cause::Rejected))?,
            );
            Ok(())
        }
        STATE_FIELD => {
            let raw = value
                .as_varint()
                .ok_or(ScanError::InvalidWire(Cause::Rejected))?;

            state = Some(
                i32::try_from(raw).map_err(|error| ScanError::InvalidWire(Cause::from(error)))?,
            );
            Ok(())
        }
        _ => Ok(()),
    })
    .map_err(|error| match error {
        ScanError::InvalidWire(cause) => invalid_caused(
            PROTOCOL,
            DATASET,
            "invalid LND invoice protobuf wire",
            cause,
        ),
        ScanError::DuplicateField => invalid(
            PROTOCOL,
            DATASET,
            "duplicate non-repeated LND invoice field",
        ),
    })?;
    Ok(RowIdentity {
        add_index: add_index.unwrap_or(0),
        settle_index: settle_index.unwrap_or(0),
        state: state.unwrap_or(0),
    })
}
