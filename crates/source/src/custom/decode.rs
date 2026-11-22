#![doc = "Decoding of custom CSV statements."]
use super::{
    CustomCsvMapping, CustomDecodeError, CustomLimits, CustomRow, CustomRowProvenance,
    CustomStatement, MAX_CUSTOM_COLUMNS, MAX_CUSTOM_FIELD_BYTES, row::Fields,
};
use crate::Cause;
use crate::csv_mapping::{CsvLayout, decode_rows};
use crate::csv_statement::{CsvBounds, check_bytes};

const MAX_ORIGINAL_BYTES: usize = 64 * 1024 * 1024;

#[doc = "Decodes one immutable Custom CSV according to its explicitly selected mapping."]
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
    let columns = mapping.referenced_columns();
    let default_layout;
    let layouts = if mapping.layouts.is_empty() {
        default_layout = [CsvLayout::identity(&columns, &[])];
        &default_layout
    } else {
        mapping.layouts.as_slice()
    };
    let document = decode_rows(bytes, layouts, &bounds)?;
    let mut rows = document
        .rows()
        .map(|row| {
            let (source_id, evidence, outcome) = Fields(row).decode(mapping, &columns);
            CustomRow {
                provenance: CustomRowProvenance {
                    row_number: row.row_number,
                    byte_start: row.byte_start,
                    byte_end: row.byte_end,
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
    super::paired::resolve(&mut rows);
    Ok(CustomStatement {
        layout_index: document.layout_index(),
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

impl From<CustomLimits> for CsvBounds {
    fn from(limits: CustomLimits) -> Self {
        Self {
            bytes: limits.max_bytes,
            columns: limits.max_columns,
            field_bytes: limits.max_field_bytes,
        }
    }
}
