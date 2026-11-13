#![doc = "Decoding of River Account Activity and realized-sales CSV statements."]
use super::{
    RiverDecodeError, RiverLimits, RiverReviewReason, RiverRow, RiverRowOutcome,
    RiverRowProvenance, RiverStatement, row::Fields,
};
use crate::csv_statement::{CsvBounds, check_bytes, read_csv};
use csv::StringRecord;
use std::collections::BTreeSet;

#[doc = r" Decodes one immutable Account Activity or realized-sales file, retaining every data record."]
#[doc = r""]
#[doc = r" Account Activity headers require Date, Reference Code, and Transaction Type. A realized-sales"]
#[doc = r" file (Date Sold, Amount Sold, Bitcoin Price, Sale Proceeds, Cost Basis, Gain/Loss) decodes"]
#[doc = r" every row as a sell of the BTC sold for the USD sale proceeds; the source's cost basis and"]
#[doc = r" gain are never read. Named monetary"]
#[doc = r" columns are validated per record; unknown columns stay bound by original hashes."]
#[doc = r" Original bytes must be retained by the caller. Deserialized facts are not a"]
#[doc = r" substitute for running this decoder against original bytes on replay."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects malformed CSV/UTF-8, duplicate/missing headers, the compact Bitcoin Activity export and exceeded limits."]
#[doc = r" No partial statement is returned for whole-file failures."]
pub fn decode_account_activity(
    bytes: &[u8],
    limits: RiverLimits,
) -> Result<RiverStatement, RiverDecodeError> {
    let bounds = CsvBounds::from(limits);
    check_bytes(bytes, &bounds)?;
    let document = read_csv(bytes, &bounds, validate_headers)?;
    let realized_sales = !document
        .headers
        .iter()
        .any(|name| name == "Transaction Type");
    let rows = document
        .records
        .iter()
        .map(|csv_record| {
            let fields = Fields {
                headers: &document.headers,
                record: &csv_record.record,
            };
            let outcome = if document.headers.len() == csv_record.record.len() {
                match fields.outcome(realized_sales) {
                    Ok(value) => value,
                    Err(reason) => RiverRowOutcome::Review(reason),
                }
            } else {
                RiverRowOutcome::Review(RiverReviewReason::FieldCount)
            };
            RiverRow {
                provenance: RiverRowProvenance {
                    row_number: csv_record.row_number,
                    byte_start: csv_record.byte_start,
                    byte_end: csv_record.byte_end,
                },
                reference_code: fields.reference(realized_sales),
                outcome,
            }
        })
        .collect();
    Ok(RiverStatement {
        byte_length: document.byte_length,
        rows,
    })
}

const COMPACT_ACTIVITY_HEADERS: [&str; 8] = [
    "Date",
    "Sent Amount",
    "Sent Currency",
    "Received Amount",
    "Received Currency",
    "Fee Amount",
    "Fee Currency",
    "Tag",
];

const REALIZED_SALES_HEADERS: [&str; 6] = [
    "Date Sold",
    "Amount Sold",
    "Bitcoin Price",
    "Sale Proceeds",
    "Cost Basis",
    "Gain/Loss",
];

fn validate_headers(headers: &StringRecord) -> Result<(), RiverDecodeError> {
    let unique: BTreeSet<_> = headers.iter().collect();
    if unique.len() != headers.len() || headers.iter().any(str::is_empty) {
        return Err(RiverDecodeError::Headers);
    }
    let has_all = |names: &[&str]| names.iter().all(|name| unique.contains(name));
    if unique.contains("Transaction Type") {
        return if has_all(&["Date", "Reference Code"]) {
            Ok(())
        } else {
            Err(RiverDecodeError::Headers)
        };
    }
    if has_all(&COMPACT_ACTIVITY_HEADERS) {
        return Err(RiverDecodeError::BitcoinActivity);
    }
    if has_all(&REALIZED_SALES_HEADERS) {
        return Ok(());
    }
    Err(RiverDecodeError::Headers)
}
