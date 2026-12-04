#![doc = "Selects records and exact field values from JSON exports, retaining original byte ranges."]

use super::{CsvColumn, CsvLayout, CsvMappingDecodeError as Error};
use crate::{
    Cause,
    csv_statement::{CsvBounds, CsvDocument, CsvRecord},
    native_json,
};
use csv::StringRecord;
use serde_json::{Value, value::RawValue};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn read(
    bytes: &[u8],
    path: &str,
    layouts: &[CsvLayout],
    bounds: &CsvBounds,
) -> Result<(CsvDocument, StringRecord), Error> {
    let document = native_json::unique_value(bytes).map_err(invalid)?;
    let selected = document
        .pointer(path)
        .ok_or(Error::Json("json_records path is absent", Cause::Rejected))?;
    let raw: &RawValue = serde_json::from_slice(bytes).map_err(invalid)?;
    let selected_raw = at_path(raw, path)?;
    let (rows, slices) = match selected {
        Value::Array(rows) => (
            rows.as_slice(),
            serde_json::from_str::<Vec<&RawValue>>(selected_raw.get()).map_err(invalid)?,
        ),
        Value::Object(_) => (std::slice::from_ref(selected), vec![selected_raw]),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            return Err(Error::Json(
                "json_records must select an array of objects or a single object",
                Cause::Rejected,
            ));
        }
    };
    if rows.is_empty() || rows.iter().any(|row| !row.is_object()) {
        return Err(Error::Json(
            "expected one or more record objects",
            Cause::Rejected,
        ));
    }
    let headers: StringRecord = selectors(layouts)
        .into_iter()
        .filter(|name| rows.iter().any(|row| field(row, name).is_some()))
        .collect();
    if headers.len() > bounds.columns {
        return Err(Error::Limit("selected JSON fields", Cause::Rejected));
    }
    let records = slices
        .iter()
        .enumerate()
        .map(|(index, raw)| {
            let mut record = StringRecord::new();
            for name in &headers {
                let cell = raw_field(raw, name)?;
                let text = raw_scalar_text(cell)?;
                if text.len() > bounds.field_bytes {
                    return Err(Error::Limit("JSON field bytes", Cause::Rejected));
                }
                record.push_field(&text);
            }
            let start = raw
                .get()
                .as_ptr()
                .addr()
                .checked_sub(bytes.as_ptr().addr())
                .ok_or(Error::Json("record offset", Cause::Rejected))?;
            Ok(CsvRecord {
                record,
                row_number: offset(index)?
                    .checked_add(1)
                    .ok_or(Error::Limit("rows", Cause::Rejected))?,
                byte_start: offset(start)?,
                byte_end: offset(
                    start
                        .checked_add(raw.get().len())
                        .ok_or(Error::Limit("bytes", Cause::Rejected))?,
                )?,
            })
        })
        .collect::<Result<_, Error>>()?;
    Ok((
        CsvDocument {
            records,
            byte_length: offset(bytes.len())?,
        },
        headers,
    ))
}

pub(super) fn layout_error(error: Error) -> Error {
    match error {
        Error::Headers => Error::Json(
            "selected objects do not contain the fields required by any layout",
            Cause::Rejected,
        ),
        Error::AmbiguousHeaders => Error::Json(
            "multiple layouts match these fields; set requires or excludes",
            Cause::Rejected,
        ),
        other @ (Error::Json(..)
        | Error::Mapping(_)
        | Error::Transform { .. }
        | Error::Limit(..)
        | Error::Syntax(_)) => other,
    }
}

fn invalid(error: serde_json::Error) -> Error {
    Error::Json("malformed document", error.into())
}

fn offset(value: usize) -> Result<u64, Error> {
    u64::try_from(value).map_err(|error| Error::Limit("bytes", error.into()))
}

fn field<'a>(record: &'a Value, path: &str) -> Option<&'a Value> {
    if path.starts_with('/') {
        record.pointer(path)
    } else {
        record.get(path)
    }
}

fn raw_field<'a>(raw: &'a RawValue, path: &str) -> Result<Option<&'a RawValue>, Error> {
    if path.starts_with('/') {
        raw_pointer_opt(raw, path)
    } else {
        let fields: BTreeMap<String, &RawValue> =
            serde_json::from_str(raw.get()).map_err(invalid)?;
        Ok(fields.get(path).copied())
    }
}

fn raw_pointer_opt<'a>(mut raw: &'a RawValue, path: &str) -> Result<Option<&'a RawValue>, Error> {
    for token in path.split('/').skip(1) {
        let part = token.replace("~1", "/").replace("~0", "~");
        let trimmed = raw.get().trim_start();
        let selected = if trimmed.starts_with('[') {
            let items: Vec<&RawValue> = serde_json::from_str(trimmed).map_err(invalid)?;
            match part.parse::<usize>() {
                Ok(index) => items.get(index).copied(),
                Err(error) => {
                    let _: std::num::ParseIntError = error;
                    None
                }
            }
        } else if trimmed.starts_with('{') {
            let fields: BTreeMap<String, &RawValue> =
                serde_json::from_str(trimmed).map_err(invalid)?;
            fields.get(&part).copied()
        } else {
            None
        };
        let Some(next) = selected else {
            return Ok(None);
        };
        raw = next;
    }
    Ok(Some(raw))
}

fn raw_scalar_text(cell: Option<&RawValue>) -> Result<std::borrow::Cow<'_, str>, Error> {
    let Some(raw) = cell else {
        return Ok(std::borrow::Cow::Borrowed(""));
    };
    let text = raw.get().trim();
    if text == "null" {
        return Ok(std::borrow::Cow::Borrowed(""));
    }
    if text.starts_with('"') {
        let decoded: String = serde_json::from_str(text).map_err(invalid)?;
        return Ok(std::borrow::Cow::Owned(decoded));
    }
    if text.starts_with('{') || text.starts_with('[') {
        let compact: Value = serde_json::from_str(text).map_err(invalid)?;
        return Ok(std::borrow::Cow::Owned(compact.to_string()));
    }
    Ok(std::borrow::Cow::Borrowed(text))
}

fn selectors(layouts: &[CsvLayout]) -> BTreeSet<&str> {
    let mut names = BTreeSet::new();
    for layout in layouts {
        names.extend(
            layout
                .requires
                .iter()
                .chain(&layout.excludes)
                .map(String::as_str),
        );
        for column in layout.columns.values() {
            match column {
                CsvColumn::Column { column, .. } => {
                    names.insert(column.as_str());
                }
                CsvColumn::Composite { composite } => {
                    names.extend(composite.iter().map(String::as_str));
                }
                CsvColumn::Join { join, .. } => {
                    names.extend(join.iter().map(String::as_str));
                }
                CsvColumn::FirstNonEmpty {
                    first_non_empty, ..
                } => {
                    names.extend(first_non_empty.iter().map(String::as_str));
                }
                CsvColumn::Literal { .. } => {}
            }
        }
    }
    names
}

fn at_path<'a>(mut raw: &'a RawValue, path: &str) -> Result<&'a RawValue, Error> {
    for token in path.split('/').skip(1) {
        let part = token.replace("~1", "/").replace("~0", "~");
        let selected = if raw.get().starts_with('[') {
            let items: Vec<&RawValue> = serde_json::from_str(raw.get()).map_err(invalid)?;
            let index = part.parse::<usize>().map_err(|error| {
                Error::Json("invalid array index in json_records", error.into())
            })?;
            items.get(index).copied()
        } else {
            let fields: BTreeMap<String, &RawValue> =
                serde_json::from_str(raw.get()).map_err(invalid)?;
            fields.get(&part).copied()
        };
        raw = selected.ok_or(Error::Json("json_records path is absent", Cause::Rejected))?;
    }
    Ok(raw)
}
