#![doc = "Decoding of Phoenix payment history CSV statements."]
use super::{
    PhoenixDecodeError, PhoenixLimits, PhoenixReviewReason, PhoenixRow, PhoenixRowEvidence,
    PhoenixRowOutcome, PhoenixRowProvenance, PhoenixStatement, row::Fields,
};
use crate::csv_statement::{CsvBounds, check_bytes, read_csv};
use csv::StringRecord;
use std::collections::BTreeSet;

const REQUIRED_HEADERS: [&str; 7] = [
    "date",
    "id",
    "type",
    "amount_msat",
    "fee_credit_msat",
    "mining_fee_sat",
    "service_fee_msat",
];

#[doc = r" Decodes one immutable Phoenix or Phoenixd wallet-payment history export."]
#[doc = r""]
#[doc = r" Bounds are checked before any field is cloned. Unknown columns and exact CSV"]
#[doc = r" spelling remain available in caller-retained original bytes. Row-level value"]
#[doc = r" failures become review records; structural failures reject the complete file."]
#[doc = r" The caller separately asserts the producer and its official successful-history"]
#[doc = r" export path because the CSV has no settlement status or producer marker."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects malformed CSV or UTF-8, invalid headers, and exceeded limits."]
pub fn decode_payment_history(
    bytes: &[u8],
    limits: PhoenixLimits,
) -> Result<PhoenixStatement, PhoenixDecodeError> {
    let bounds = CsvBounds::from(limits);
    check_bytes(bytes, &bounds)?;
    let document = read_csv(bytes, &bounds, validate_headers)?;
    let rows = document
        .records
        .iter()
        .map(|csv_record| {
            let fields = Fields {
                headers: &document.headers,
                record: &csv_record.record,
            };
            let evidence = PhoenixRowEvidence::from(&fields);
            let outcome = if document.headers.len() == csv_record.record.len() {
                fields
                    .payment()
                    .map_or_else(PhoenixRowOutcome::Review, PhoenixRowOutcome::Supported)
            } else {
                PhoenixRowOutcome::Review(PhoenixReviewReason::FieldCount)
            };
            PhoenixRow {
                provenance: PhoenixRowProvenance {
                    row_number: csv_record.row_number,
                    byte_start: csv_record.byte_start,
                    byte_end: csv_record.byte_end,
                },
                evidence,
                outcome,
            }
        })
        .collect();
    Ok(PhoenixStatement {
        byte_length: document.byte_length,
        rows,
    })
}

fn validate_headers(headers: &StringRecord) -> Result<(), PhoenixDecodeError> {
    let unique: BTreeSet<_> = headers.iter().collect();
    if unique.len() != headers.len()
        || headers.iter().any(str::is_empty)
        || REQUIRED_HEADERS.iter().any(|name| !unique.contains(name))
    {
        return Err(PhoenixDecodeError::Headers);
    }
    Ok(())
}
