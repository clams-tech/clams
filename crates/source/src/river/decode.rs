#![doc = "Decoding of River Account Activity and realized-sales CSV statements."]
use super::{
    RiverDecodeError, RiverLimits, RiverReviewReason, RiverRow, RiverRowOutcome,
    RiverRowProvenance, RiverStatement, row::Fields,
};
use crate::csv_mapping::{CsvLayout, CsvLimits, CsvMapping, decode_csv_rows};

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
    decode_mapped_activity(bytes, limits, &account_activity_mapping())
}

#[doc = "The column layouts used for River exports, including the unsupported compact report."]
#[must_use]
pub fn account_activity_mapping() -> CsvMapping {
    let account = CsvLayout::identity(
        &["Date", "Reference Code", "Transaction Type"],
        &[
            "Sent Amount",
            "Sent Currency",
            "Received Amount",
            "Received Currency",
            "Fee Amount",
            "Fee Currency",
            "Method",
            "Source",
            "Destination",
            "Transaction ID",
            "Status",
        ],
    );
    let mut compact = CsvLayout::identity(&COMPACT_ACTIVITY_HEADERS, &[]);
    compact.excludes.push("Transaction Type".into());
    let mut sales = CsvLayout::identity(&REALIZED_SALES_HEADERS, &[]);
    sales.excludes.push("Transaction Type".into());
    CsvMapping {
        version: crate::csv_mapping::MappingVersion::default(),
        layouts: vec![account, compact, sales],
    }
}

#[doc = "Reads an export mapped to River account-activity or realized-sales field semantics."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Rejects invalid or ambiguous headers, unsupported export types, malformed CSV and exceeded limits."]
pub fn decode_mapped_activity(
    bytes: &[u8],
    limits: RiverLimits,
    mapping: &CsvMapping,
) -> Result<RiverStatement, RiverDecodeError> {
    let document = decode_csv_rows(
        bytes,
        mapping,
        CsvLimits {
            max_bytes: limits.max_bytes,
            max_columns: limits.max_columns,
            max_field_bytes: limits.max_field_bytes,
        },
    )?;
    let columns = &mapping
        .layouts
        .get(document.layout_index())
        .ok_or(RiverDecodeError::Headers)?
        .columns;
    let has = |names: &[&str]| names.iter().all(|name| columns.contains_key(*name));
    let realized_sales = if has(&["Transaction Type", "Date", "Reference Code"]) {
        false
    } else if has(&COMPACT_ACTIVITY_HEADERS) {
        return Err(RiverDecodeError::BitcoinActivity);
    } else if has(&REALIZED_SALES_HEADERS) {
        true
    } else {
        return Err(RiverDecodeError::Headers);
    };
    let rows = document
        .rows()
        .map(|record| {
            let count_matches = record.has_expected_field_count();
            let (row_number, byte_start, byte_end) =
                (record.row_number, record.byte_start, record.byte_end);
            let fields = Fields(record);
            let outcome = if count_matches {
                match fields.outcome(realized_sales) {
                    Ok(value) => value,
                    Err(reason) => RiverRowOutcome::Review(reason),
                }
            } else {
                RiverRowOutcome::Review(RiverReviewReason::FieldCount)
            };
            RiverRow {
                provenance: RiverRowProvenance {
                    row_number,
                    byte_start,
                    byte_end,
                },
                reference_code: fields.reference(realized_sales),
                outcome,
            }
        })
        .collect();
    Ok(RiverStatement {
        layout_index: document.layout_index(),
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
