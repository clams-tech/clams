#![doc = "Decoding of Phoenix payment history CSV statements."]
use super::{
    PhoenixDecodeError, PhoenixLimits, PhoenixReviewReason, PhoenixRow, PhoenixRowEvidence,
    PhoenixRowOutcome, PhoenixRowProvenance, PhoenixStatement, row::Fields,
};
use crate::csv_mapping::{CsvLayout, CsvLimits, CsvMapping, decode_csv_rows};

const REQUIRED_HEADERS: [&str; 7] = [
    "date",
    "id",
    "type",
    "amount_msat",
    "fee_credit_msat",
    "mining_fee_sat",
    "service_fee_msat",
];
const OPTIONAL_HEADERS: [&str; 7] = [
    "amount_fiat",
    "mining_fee_fiat",
    "service_fee_fiat",
    "payment_hash",
    "tx_id",
    "destination",
    "description",
];

#[doc = "Returns the bundled mapping for official Phoenix and Phoenixd wallet-payment exports."]
#[must_use]
pub fn payment_history_mapping() -> CsvMapping {
    CsvMapping {
        version: crate::csv_mapping::MappingVersion::default(),
        layouts: vec![CsvLayout::identity(&REQUIRED_HEADERS, &OPTIONAL_HEADERS)],
    }
}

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
    decode_payment_history_with_mapping(bytes, &payment_history_mapping(), limits)
}

#[doc = "Decodes payment history using an explicit local layout and the Phoenix source-fact contract."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Rejects invalid layout rules, invalid headers, malformed CSV, or exceeded bounds."]
pub fn decode_payment_history_with_mapping(
    bytes: &[u8],
    mapping: &CsvMapping,
    limits: PhoenixLimits,
) -> Result<PhoenixStatement, PhoenixDecodeError> {
    mapping
        .require_fields(&REQUIRED_HEADERS)
        .map_err(crate::csv_mapping::CsvMappingDecodeError::Mapping)?;
    let document = decode_csv_rows(bytes, mapping, CsvLimits::from(limits))?;
    let rows = document
        .rows()
        .map(|row| {
            let fields = Fields(row);
            let evidence = PhoenixRowEvidence::from(&fields);
            let outcome = if row.has_expected_field_count() {
                fields
                    .payment()
                    .map_or_else(PhoenixRowOutcome::Review, PhoenixRowOutcome::Supported)
            } else {
                PhoenixRowOutcome::Review(PhoenixReviewReason::FieldCount)
            };
            PhoenixRow {
                mapped_id: row
                    .field("id")
                    .filter(|id| Some(*id) != row.raw_field("id"))
                    .map(str::to_owned),
                provenance: PhoenixRowProvenance {
                    row_number: row.row_number,
                    byte_start: row.byte_start,
                    byte_end: row.byte_end,
                },
                evidence,
                outcome,
            }
        })
        .collect();
    Ok(PhoenixStatement {
        layout_index: document.layout_index(),
        byte_length: document.byte_length,
        rows,
    })
}
