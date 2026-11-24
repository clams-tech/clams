#![doc = "Binds CSV layout headers to column indices and prepares transformed or multi-column fields."]

use super::{CsvColumn, CsvLayout, CsvMappingDecodeError, CsvTransform};
use crate::Cause;
use crate::csv_statement::CsvDocument;
use crate::custom::{CustomTextHandling, MAX_CUSTOM_FIELD_BYTES};
use csv::StringRecord;
use std::collections::BTreeMap;

pub(super) struct BoundLayout<'mapping> {
    pub(super) index: usize,
    pub(super) width: usize,
    pub(super) columns: BTreeMap<&'mapping str, BoundColumn<'mapping>>,
}

pub(super) struct BoundColumn<'mapping> {
    sources: BoundSources,
    selector: &'mapping CsvColumn,
}

enum BoundSources {
    Field(Option<usize>),
    Multiple(Vec<usize>),
    Literal,
}

pub(super) type PreparedFields<'mapping> = BTreeMap<&'mapping str, String>;

impl BoundColumn<'_> {
    pub(super) fn raw<'row>(&self, record: &'row StringRecord) -> Option<&'row str> {
        if let BoundSources::Field(Some(index)) = self.sources {
            record.get(index)
        } else {
            None
        }
    }

    pub(super) fn selected<'row>(&'row self, record: &'row StringRecord) -> Option<&'row str> {
        match self.selector {
            CsvColumn::Literal { literal } => Some(literal),
            CsvColumn::Composite { .. }
            | CsvColumn::Join { .. }
            | CsvColumn::FirstNonEmpty { .. } => None,
            CsvColumn::Column {
                handling, values, ..
            } => {
                let text = handle_text(self.raw(record)?, *handling);
                Some(values.get(text).map_or(text, String::as_str))
            }
        }
    }

    pub(super) fn needs_preparation(&self) -> bool {
        match self.selector {
            CsvColumn::Column { transform, .. } => *transform != CsvTransform::Identity,
            CsvColumn::Composite { .. }
            | CsvColumn::Join { .. }
            | CsvColumn::FirstNonEmpty { .. } => true,
            CsvColumn::Literal { .. } => false,
        }
    }

    fn prepare(&self, record: &StringRecord) -> Result<Option<String>, Cause> {
        match self.selector {
            CsvColumn::Column { transform, .. } => self
                .selected(record)
                .map(|value| apply_transform(value, transform))
                .transpose(),
            CsvColumn::Composite { .. } => match &self.sources {
                BoundSources::Multiple(indexes) => composite(record, indexes).map(Some),
                BoundSources::Field(_) | BoundSources::Literal => Err(Cause::Rejected),
            },
            CsvColumn::Join {
                separator,
                handling,
                transform,
                ..
            } => match &self.sources {
                BoundSources::Multiple(indexes) => {
                    join(record, indexes, separator, *handling, transform).map(Some)
                }
                BoundSources::Field(_) | BoundSources::Literal => Err(Cause::Rejected),
            },
            CsvColumn::FirstNonEmpty {
                handling,
                values,
                transform,
                ..
            } => match &self.sources {
                BoundSources::Multiple(indexes) => {
                    first_non_empty(record, indexes, *handling, values, transform).map(Some)
                }
                BoundSources::Field(_) | BoundSources::Literal => Err(Cause::Rejected),
            },
            CsvColumn::Literal { .. } => Ok(None),
        }
    }
}

fn handle_text(raw: &str, handling: CustomTextHandling) -> &str {
    match handling {
        CustomTextHandling::Exact => raw,
        CustomTextHandling::Trim => raw.trim(),
    }
}

fn apply_transform(value: &str, transform: &CsvTransform) -> Result<String, Cause> {
    if value.is_empty() {
        Ok(String::new())
    } else {
        transform.apply(value)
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

fn join(
    record: &StringRecord,
    indexes: &[usize],
    separator: &str,
    handling: CustomTextHandling,
    transform: &CsvTransform,
) -> Result<String, Cause> {
    let mut parts = Vec::with_capacity(indexes.len());
    for index in indexes {
        let Some(raw) = record.get(*index) else {
            return Ok(String::new());
        };
        let value = handle_text(raw, handling);
        if value.is_empty() {
            return Ok(String::new());
        }
        parts.push(value);
    }
    let joined = parts.join(separator);
    if joined.len() > MAX_CUSTOM_FIELD_BYTES {
        return Err(Cause::Rejected);
    }
    apply_transform(&joined, transform)
}

fn first_non_empty(
    record: &StringRecord,
    indexes: &[usize],
    handling: CustomTextHandling,
    values: &BTreeMap<String, String>,
    transform: &CsvTransform,
) -> Result<String, Cause> {
    for index in indexes {
        if let Some(raw) = record.get(*index) {
            let text = handle_text(raw, handling);
            if !text.is_empty() {
                let mapped = values.get(text).map_or(text, String::as_str);
                return apply_transform(mapped, transform);
            }
        }
    }
    Ok(String::new())
}

pub(super) fn prepare_fields<'mapping>(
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

pub(super) fn bind<'mapping>(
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
            let sources = bind_sources(headers, selector)?;
            Some((name.as_str(), BoundColumn { sources, selector }))
        })
        .collect::<Option<BTreeMap<_, _>>>()?;
    Some(BoundLayout {
        index,
        width: headers.len(),
        columns,
    })
}

fn bind_sources(headers: &BTreeMap<&str, usize>, selector: &CsvColumn) -> Option<BoundSources> {
    match selector {
        CsvColumn::Column {
            column, optional, ..
        } => {
            let index = headers.get(column.as_str()).copied();
            if !optional && index.is_none() {
                return None;
            }
            Some(BoundSources::Field(index))
        }
        CsvColumn::Literal { .. } => Some(BoundSources::Literal),
        CsvColumn::Composite { composite: names }
        | CsvColumn::Join { join: names, .. }
        | CsvColumn::FirstNonEmpty {
            first_non_empty: names,
            ..
        } => names
            .iter()
            .map(|column| headers.get(column.as_str()).copied())
            .collect::<Option<Vec<_>>>()
            .map(BoundSources::Multiple),
    }
}
