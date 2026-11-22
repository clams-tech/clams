#![doc = "Binds CSV and JSON layouts and exposes mapped rows with original byte positions."]

use super::{CsvColumn, CsvLayout, CsvMapping, CsvMappingDecodeError, CsvTransform};
use crate::Cause;
use crate::csv_statement::{CsvBounds, CsvDocument, check_bytes, read_csv_with_layout};
use crate::custom::CustomTextHandling;
use csv::StringRecord;
use std::collections::BTreeMap;

#[doc = "Caller-selected input limits for a mapped CSV statement."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CsvLimits {
    #[doc = "Maximum original file bytes."]
    pub max_bytes: usize,
    #[doc = "Maximum decoded bytes in one cell."]
    pub max_field_bytes: usize,
    #[doc = "Maximum columns including unmapped columns."]
    pub max_columns: usize,
}

impl From<CsvLimits> for CsvBounds {
    fn from(limits: CsvLimits) -> Self {
        Self {
            bytes: limits.max_bytes,
            columns: limits.max_columns,
            field_bytes: limits.max_field_bytes,
        }
    }
}

#[doc = "One parsed statement whose fields borrow the chosen layout and original decoded cells."]
pub struct CsvRows<'mapping> {
    #[doc = "Original file length in bytes."]
    pub byte_length: u64,
    document: CsvDocument,
    layout: BoundLayout<'mapping>,
    prepared: Option<Vec<PreparedFields<'mapping>>>,
}

impl std::fmt::Debug for CsvRows<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CsvRows")
            .field("byte_length", &self.byte_length)
            .field("layout_index", &self.layout_index())
            .field("rows", &self.document.records.len())
            .finish_non_exhaustive()
    }
}

impl CsvRows<'_> {
    #[doc = "Returns the zero-based index of the single layout matched by the CSV header."]
    #[must_use]
    pub const fn layout_index(&self) -> usize {
        self.layout.index
    }

    #[doc = "Iterates over all data records in original source order."]
    pub fn rows(&self) -> impl Iterator<Item = CsvRow<'_>> {
        self.document
            .records
            .iter()
            .enumerate()
            .map(|(index, record)| CsvRow {
                row_number: record.row_number,
                byte_start: record.byte_start,
                byte_end: record.byte_end,
                record: &record.record,
                layout: &self.layout,
                prepared: self.prepared.as_ref().and_then(|rows| rows.get(index)),
            })
    }
}

#[doc = "A decoded CSV row and its location in the exact original file."]
#[derive(Clone, Copy)]
pub struct CsvRow<'row> {
    #[doc = "One-based data record index, excluding the header."]
    pub row_number: u64,
    #[doc = "Inclusive start offset in the original file."]
    pub byte_start: u64,
    #[doc = "Exclusive end offset in the original file, including the record terminator."]
    pub byte_end: u64,
    record: &'row StringRecord,
    layout: &'row BoundLayout<'row>,
    prepared: Option<&'row PreparedFields<'row>>,
}

impl std::fmt::Debug for CsvRow<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CsvRow")
            .field("row_number", &self.row_number)
            .field("byte_start", &self.byte_start)
            .field("byte_end", &self.byte_end)
            .finish_non_exhaustive()
    }
}

impl CsvRow<'_> {
    #[doc = "Returns the exact original decoded cell, absent for missing columns or literals."]
    #[must_use]
    pub fn raw_field(&self, name: &str) -> Option<&str> {
        self.layout.columns.get(name)?.raw(self.record)
    }

    #[doc = "Returns the canonical field value after the layout's explicit handling."]
    #[must_use]
    pub fn field(&self, name: &str) -> Option<&str> {
        let column = self.layout.columns.get(name)?;
        if column.needs_preparation() {
            self.prepared?.get(name).map(String::as_str)
        } else {
            column.selected(self.record)
        }
    }

    #[doc = "Returns whether the original data row has the same field count as the header."]
    #[must_use]
    pub fn has_expected_field_count(&self) -> bool {
        self.record.len() == self.layout.width
    }
}

#[doc = "Reads a UTF-8 CSV or JSON export using the declared input format and exactly one matching layout."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Rejects malformed input, missing or ambiguous layouts, invalid conversions and exceeded bounds."]
pub fn decode_csv_rows<'mapping>(
    bytes: &[u8],
    mapping: &'mapping CsvMapping,
    limits: CsvLimits,
) -> Result<CsvRows<'mapping>, CsvMappingDecodeError> {
    let bounds = limits.into();
    check_bytes(bytes, &bounds)?;
    mapping.validate()?;
    decode_rows(bytes, &mapping.layouts, &bounds)
}

pub(crate) fn decode_rows<'mapping>(
    bytes: &[u8],
    layouts: &'mapping [CsvLayout],
    bounds: &CsvBounds,
) -> Result<CsvRows<'mapping>, CsvMappingDecodeError> {
    let dialect = layouts
        .first()
        .map_or_else(super::CsvDialect::default, |layout| layout.dialect);
    let (document, layout) = if let Some(path) = layouts
        .first()
        .and_then(|layout| layout.json_records.as_deref())
    {
        let (document, headers) = super::json::read(bytes, path, layouts, bounds)?;
        (
            document,
            bind(&headers, layouts).map_err(super::json::layout_error)?,
        )
    } else {
        read_csv_with_layout(bytes, bounds, dialect, |headers| bind(headers, layouts))?
    };
    let prepared = prepare_fields(&document, &layout)?;
    Ok(CsvRows {
        byte_length: document.byte_length,
        document,
        layout,
        prepared,
    })
}

struct BoundLayout<'mapping> {
    index: usize,
    width: usize,
    columns: BTreeMap<&'mapping str, BoundColumn<'mapping>>,
}

struct BoundColumn<'mapping> {
    sources: BoundSources,
    selector: &'mapping CsvColumn,
}

enum BoundSources {
    Field(Option<usize>),
    Composite(Vec<usize>),
    Literal,
}

type PreparedFields<'mapping> = BTreeMap<&'mapping str, String>;

impl BoundColumn<'_> {
    fn raw<'row>(&self, record: &'row StringRecord) -> Option<&'row str> {
        if let BoundSources::Field(Some(index)) = self.sources {
            record.get(index)
        } else {
            None
        }
    }

    fn selected<'row>(&'row self, record: &'row StringRecord) -> Option<&'row str> {
        match self.selector {
            CsvColumn::Literal { literal } => Some(literal),
            CsvColumn::Composite { .. } => None,
            CsvColumn::Column {
                handling, values, ..
            } => {
                let raw = self.raw(record)?;
                let text = match handling {
                    CustomTextHandling::Exact => raw,
                    CustomTextHandling::Trim => raw.trim(),
                };
                Some(values.get(text).map_or(text, String::as_str))
            }
        }
    }

    fn needs_preparation(&self) -> bool {
        match self.selector {
            CsvColumn::Column { transform, .. } => *transform != CsvTransform::Identity,
            CsvColumn::Composite { .. } => true,
            CsvColumn::Literal { .. } => false,
        }
    }

    fn prepare(&self, record: &StringRecord) -> Result<Option<String>, Cause> {
        match self.selector {
            CsvColumn::Column { transform, .. } => self
                .selected(record)
                .map(|value| {
                    if value.is_empty() {
                        Ok(String::new())
                    } else {
                        transform.apply(value)
                    }
                })
                .transpose(),
            CsvColumn::Composite { .. } => match &self.sources {
                BoundSources::Composite(indexes) => composite(record, indexes).map(Some),
                BoundSources::Field(_) | BoundSources::Literal => Err(Cause::Rejected),
            },
            CsvColumn::Literal { .. } => Ok(None),
        }
    }
}

fn composite(record: &StringRecord, indexes: &[usize]) -> Result<String, Cause> {
    let mut text = String::new();
    for index in indexes {
        let value = record
            .get(*index)
            .filter(|value| !value.is_empty())
            .ok_or(Cause::Rejected)?;
        text.push_str(&value.len().to_string());
        text.push(':');
        text.push_str(value);
    }
    Ok(text)
}

fn prepare_fields<'mapping>(
    document: &CsvDocument,
    layout: &BoundLayout<'mapping>,
) -> Result<Option<Vec<PreparedFields<'mapping>>>, CsvMappingDecodeError> {
    let columns: Vec<_> = layout
        .columns
        .iter()
        .filter(|(_, column)| column.needs_preparation())
        .collect();
    if columns.is_empty() {
        return Ok(None);
    }
    document
        .records
        .iter()
        .map(|row| {
            let mut prepared = BTreeMap::new();
            if row.record.len() == layout.width {
                for (name, column) in &columns {
                    if let Some(value) = column.prepare(&row.record).map_err(|cause| {
                        CsvMappingDecodeError::Transform {
                            row_number: row.row_number,
                            column: (**name).to_owned(),
                            cause,
                        }
                    })? {
                        prepared.insert(**name, value);
                    }
                }
            }
            Ok(prepared)
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

fn bind<'mapping>(
    headers: &StringRecord,
    layouts: &'mapping [CsvLayout],
) -> Result<BoundLayout<'mapping>, CsvMappingDecodeError> {
    let header_index: BTreeMap<_, _> = headers
        .iter()
        .enumerate()
        .map(|(index, header)| (header, index))
        .collect();
    if header_index.len() != headers.len() || header_index.contains_key("") || headers.is_empty() {
        return Err(CsvMappingDecodeError::Headers);
    }
    let mut matches = layouts
        .iter()
        .enumerate()
        .filter_map(|(index, layout)| bind_layout(&header_index, index, layout));
    let layout = matches.next().ok_or(CsvMappingDecodeError::Headers)?;
    if matches.next().is_some() {
        return Err(CsvMappingDecodeError::AmbiguousHeaders);
    }
    Ok(layout)
}

fn bind_layout<'mapping>(
    headers: &BTreeMap<&str, usize>,
    index: usize,
    layout: &'mapping CsvLayout,
) -> Option<BoundLayout<'mapping>> {
    if layout
        .requires
        .iter()
        .any(|name| !headers.contains_key(name.as_str()))
        || layout
            .excludes
            .iter()
            .any(|name| headers.contains_key(name.as_str()))
    {
        return None;
    }
    let columns = layout
        .columns
        .iter()
        .map(|(name, selector)| {
            let sources = match selector {
                CsvColumn::Column {
                    column, optional, ..
                } => {
                    let index = headers.get(column.as_str()).copied();
                    if !optional && index.is_none() {
                        return None;
                    }
                    BoundSources::Field(index)
                }
                CsvColumn::Literal { .. } => BoundSources::Literal,
                CsvColumn::Composite { composite } => BoundSources::Composite(
                    composite
                        .iter()
                        .map(|column| headers.get(column.as_str()).copied())
                        .collect::<Option<Vec<_>>>()?,
                ),
            };
            Some((name.as_str(), BoundColumn { sources, selector }))
        })
        .collect::<Option<BTreeMap<_, _>>>()?;
    Some(BoundLayout {
        index,
        width: headers.len(),
        columns,
    })
}
