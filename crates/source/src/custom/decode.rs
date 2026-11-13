#![doc = "Decoding of custom CSV statements."]
use super::{
    CustomCsvMapping, CustomDecodeError, CustomLimits, CustomReviewReason, CustomRow,
    CustomRowOutcome, CustomRowProvenance, CustomStatement, MAX_CUSTOM_COLUMNS,
    MAX_CUSTOM_FIELD_BYTES, row::Fields,
};
use crate::Cause;
use crate::csv_statement::{CsvBounds, check_bytes, read_csv};
use csv::StringRecord;
use std::collections::{BTreeMap, BTreeSet};

const MAX_ORIGINAL_BYTES: usize = 64 * 1024 * 1024;

#[doc = r" Decodes one immutable fixed-dialect Custom CSV with explicit mapping."]
#[doc = r""]
#[doc = r" Bounds and all structural rules are checked before selected fields are"]
#[doc = r" cloned. Unknown columns and exact CSV spelling remain available in the"]
#[doc = r" caller-retained original bytes. Row value failures become typed reviews;"]
#[doc = r" structural failures reject the complete file."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a typed error for an invalid mapping, malformed UTF-8/CSV or headers,"]
#[doc = r" and caller-selected or hard bound violations."]
pub fn decode_custom_statement(
    bytes: &[u8],
    mapping: &CustomCsvMapping,
    limits: CustomLimits,
) -> Result<CustomStatement, CustomDecodeError> {
    validate_limits(limits)?;
    let bounds = CsvBounds::from(limits);
    check_bytes(bytes, &bounds)?;
    mapping.validate()?;
    let document = read_csv(bytes, &bounds, |headers| validate_headers(headers, mapping))?;
    let mut rows = document
        .records
        .iter()
        .map(|csv_record| {
            let (source_id, evidence, outcome) = Fields {
                headers: &document.headers,
                record: &csv_record.record,
            }
            .decode(mapping);
            CustomRow {
                provenance: CustomRowProvenance {
                    row_number: csv_record.row_number,
                    byte_start: csv_record.byte_start,
                    byte_end: csv_record.byte_end,
                },
                source_id,
                evidence,
                outcome,
            }
        })
        .collect::<Vec<_>>();
    if rows.is_empty() {
        return Err(CustomDecodeError::EmptyStatement);
    }
    quarantine_duplicates(&mut rows);
    Ok(CustomStatement {
        byte_length: document.byte_length,
        rows,
    })
}

const fn validate_limits(limits: CustomLimits) -> Result<(), CustomDecodeError> {
    if limits.max_bytes == 0
        || limits.max_bytes > MAX_ORIGINAL_BYTES
        || limits.max_field_bytes == 0
        || limits.max_field_bytes > MAX_CUSTOM_FIELD_BYTES
        || limits.max_columns == 0
        || limits.max_columns > MAX_CUSTOM_COLUMNS
    {
        return Err(CustomDecodeError::Limit(
            "configured bounds",
            Cause::Rejected,
        ));
    }
    Ok(())
}

fn validate_headers(
    headers: &StringRecord,
    mapping: &CustomCsvMapping,
) -> Result<(), CustomDecodeError> {
    let unique = headers.iter().collect::<BTreeSet<_>>();
    if unique.len() != headers.len()
        || headers.iter().any(str::is_empty)
        || mapping
            .referenced_columns()
            .iter()
            .any(|column| !unique.contains(column))
    {
        return Err(CustomDecodeError::Headers);
    }
    Ok(())
}

fn quarantine_duplicates(rows: &mut [CustomRow]) {
    let mut occurrences = BTreeMap::<String, (usize, usize)>::new();
    for row in rows.iter() {
        if let Some(source_id) = &row.source_id {
            let occurrence = occurrences.entry(source_id.clone()).or_default();
            occurrence.0 = occurrence.0.saturating_add(1);
        }
    }
    for row in rows.iter_mut() {
        if let Some(source_id) = &row.source_id
            && let Some((count, seen)) = occurrences.get_mut(source_id)
            && *count >= 2
        {
            row.outcome = CustomRowOutcome::Review(if *seen == 0 {
                CustomReviewReason::DuplicateSourceId(source_id.clone())
            } else {
                CustomReviewReason::DuplicateSourceOccurrence(source_id.clone())
            });
            *seen = seen.saturating_add(1);
        }
    }
}

impl From<CustomLimits> for CsvBounds {
    fn from(limits: CustomLimits) -> Self {
        Self {
            bytes: limits.max_bytes,
            columns: limits.max_columns,
            field_bytes: limits.max_field_bytes,
        }
    }
}
