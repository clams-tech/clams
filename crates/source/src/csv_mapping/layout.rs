#![doc = "Column selectors and exact header alternatives for CSV mappings."]

use super::{CsvDialect, CsvTransform, MAX_CSV_SKIP_ROWS, MappingVersion};
use crate::custom::{
    CustomMappingError, CustomTextHandling, MAX_CUSTOM_COLUMNS, MAX_CUSTOM_FIELD_BYTES,
    MAX_CUSTOM_MAPPING_BYTES, MAX_CUSTOM_PATTERNS,
};
use crate::{Cause, JsonFault, native_json};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[doc = "Alternative layouts for the same typed statement, using CSV headers or JSON field paths."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CsvMapping {
    #[doc = "Schema version declared by this mapping document, defaulting to `1.0`."]
    #[serde(default, skip_serializing_if = "MappingVersion::is_default")]
    pub version: MappingVersion,
    #[doc = "Layouts in declaration order. Exactly one must match the input header."]
    pub layouts: Vec<CsvLayout>,
}

#[doc = "One input layout and its canonical output fields."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CsvLayout {
    #[doc = "JSON Pointer selecting the record array or object. Use an empty string for a top-level array or object. Omit for CSV."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub json_records: Option<String>,
    #[doc = "Source field and quote syntax, shared by every alternative in the mapping."]
    #[serde(default, skip_serializing_if = "is_default")]
    pub dialect: CsvDialect,
    #[doc = "Canonical field names and their source selectors."]
    pub columns: BTreeMap<String, CsvColumn>,
    #[doc = "Additional exact source headers required for this layout."]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
    #[doc = "Exact source headers that disqualify this layout."]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excludes: Vec<String>,
}

#[doc = "One named input column or an explicitly asserted textual constant."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum CsvColumn {
    #[doc = "Selects an exact source header and interprets its decoded cell."]
    Column {
        #[doc = "Exact case-sensitive header name."]
        column: String,
        #[doc = "Whether the header may be absent."]
        #[serde(default, skip_serializing_if = "is_default")]
        optional: bool,
        #[doc = "Whitespace policy applied before exact value substitution."]
        #[serde(default, skip_serializing_if = "is_default")]
        handling: CustomTextHandling,
        #[doc = "Exact source values and their replacements. Unlisted values pass through."]
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        values: BTreeMap<String, String>,
        #[doc = "Exact value conversion applied after whitespace handling and substitution."]
        #[serde(default, skip_serializing_if = "is_default")]
        transform: CsvTransform,
    },
    #[doc = "Supplies an explicit constant without claiming it was present in the file."]
    Literal {
        #[doc = "Canonical value asserted by this mapping."]
        literal: String,
    },
    #[doc = "Builds an unambiguous text identity from multiple original source columns."]
    Composite {
        #[doc = "Exact header names in identity order. Each nonempty cell is length-prefixed."]
        composite: Vec<String>,
    },
    #[doc = "Joins multiple original source columns with an explicit separator, yielding empty text when any part is empty."]
    Join {
        #[doc = "Exact header names in output order."]
        join: Vec<String>,
        #[doc = "Exact separator placed between consecutive cells."]
        #[serde(default, skip_serializing_if = "String::is_empty")]
        separator: String,
        #[doc = "Whitespace policy applied to each component before joining."]
        #[serde(default, skip_serializing_if = "is_default")]
        handling: CustomTextHandling,
        #[doc = "Exact value conversion applied to the joined nonempty text."]
        #[serde(default, skip_serializing_if = "is_default")]
        transform: CsvTransform,
    },
    #[doc = "Selects the first nonempty cell among multiple source columns, yielding empty text when all are empty."]
    FirstNonEmpty {
        #[doc = "Exact header names checked in priority order."]
        first_non_empty: Vec<String>,
        #[doc = "Whitespace policy applied before testing whether a cell is nonempty."]
        #[serde(default, skip_serializing_if = "is_default")]
        handling: CustomTextHandling,
        #[doc = "Exact source values and their replacements. Unlisted values pass through."]
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        values: BTreeMap<String, String>,
        #[doc = "Exact value conversion applied after whitespace handling and substitution."]
        #[serde(default, skip_serializing_if = "is_default")]
        transform: CsvTransform,
    },
}

impl CsvColumn {
    #[doc = "Selects a required header with exact text handling."]
    #[must_use]
    pub fn column(name: &str) -> Self {
        Self::Column {
            column: name.to_owned(),
            optional: false,
            handling: CustomTextHandling::Exact,
            values: BTreeMap::new(),
            transform: CsvTransform::Identity,
        }
    }

    #[doc = "Selects an optional header with exact text handling."]
    #[must_use]
    pub fn optional(name: &str) -> Self {
        Self::Column {
            column: name.to_owned(),
            optional: true,
            handling: CustomTextHandling::Exact,
            values: BTreeMap::new(),
            transform: CsvTransform::Identity,
        }
    }

    #[doc = "Supplies a constant without selecting original evidence."]
    #[must_use]
    pub fn literal(value: &str) -> Self {
        Self::Literal {
            literal: value.to_owned(),
        }
    }

    #[doc = "Trims whitespace around column values before exact substitution."]
    #[must_use]
    pub fn trimmed(mut self) -> Self {
        if let Self::Column { handling, .. } = &mut self {
            *handling = CustomTextHandling::Trim;
        }
        self
    }

    fn validate(&self) -> Result<(), CustomMappingError> {
        match self {
            Self::Column {
                column,
                values,
                transform,
                ..
            } => {
                validate_name(column)?;
                transform.validate()?;
                for (raw, normalized) in values {
                    validate_value(raw)?;
                    validate_value(normalized)?;
                }
            }
            Self::Literal { literal } => validate_value(literal)?,
            Self::Composite { composite } => {
                validate_column_list(composite, "composite CSV identity columns")?;
            }
            Self::Join {
                join,
                separator,
                transform,
                ..
            } => {
                validate_column_list(join, "joined CSV columns")?;
                validate_separator(separator)?;
                transform.validate()?;
            }
            Self::FirstNonEmpty {
                first_non_empty,
                values,
                transform,
                ..
            } => {
                validate_column_list(first_non_empty, "first_non_empty CSV columns")?;
                transform.validate()?;
                for (raw, normalized) in values {
                    validate_value(raw)?;
                    validate_value(normalized)?;
                }
            }
        }
        Ok(())
    }
}

fn validate_column_list(columns: &[String], label: &'static str) -> Result<(), CustomMappingError> {
    if columns.len() < 2 || columns.len() > MAX_CUSTOM_COLUMNS {
        return Err(CustomMappingError::Invalid(label));
    }
    for name in columns {
        validate_name(name)?;
    }
    Ok(())
}

fn validate_separator(separator: &str) -> Result<(), CustomMappingError> {
    if separator.len() > MAX_CUSTOM_FIELD_BYTES {
        return Err(CustomMappingError::Limit(
            "mapped field bytes",
            Cause::Rejected,
        ));
    }
    if separator.chars().any(char::is_control) {
        return Err(CustomMappingError::Invalid("CSV join separator"));
    }
    Ok(())
}

impl CsvLayout {
    #[doc = "Selects columns whose source headers already use the canonical names."]
    #[must_use]
    pub fn identity(required: &[&str], optional: &[&str]) -> Self {
        let columns = required
            .iter()
            .map(|name| ((*name).to_owned(), CsvColumn::column(name)))
            .chain(
                optional
                    .iter()
                    .map(|name| ((*name).to_owned(), CsvColumn::optional(name))),
            )
            .collect();
        Self {
            json_records: None,
            dialect: CsvDialect::default(),
            columns,
            requires: Vec::new(),
            excludes: Vec::new(),
        }
    }
}

impl CsvMapping {
    #[doc = "Decodes and validates a strict bounded JSON column mapping."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects unsupported fields, duplicate JSON keys, or invalid layouts."]
    pub fn decode(bytes: &[u8]) -> Result<Self, CustomMappingError> {
        let value = mapping_json(bytes)?;
        if let serde_json::Value::Object(fields) = &value {
            super::version::check_json_version(fields)?;
        }
        let mapping: Self = serde_json::from_value(value).map_err(|error| json_fault(&error))?;
        mapping.validate()?;
        Ok(mapping)
    }

    #[doc = "Checks the source and output names, values and layout bounds."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects empty mappings or layouts and invalid names, values or bounds."]
    pub fn validate(&self) -> Result<(), CustomMappingError> {
        self.version.check_supported()?;
        validate_layouts(&self.layouts)?;
        crate::custom::check_mapping_size(self)
    }

    #[doc = "Checks that every layout can produce the typed decoder's mandatory fields."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects a layout that omits a required field or maps it from an optional header."]
    pub fn require_fields(&self, names: &[&str]) -> Result<(), CustomMappingError> {
        for layout in &self.layouts {
            for name in names {
                if !matches!(
                    layout.columns.get(*name),
                    Some(
                        CsvColumn::Column {
                            optional: false,
                            ..
                        } | CsvColumn::Literal { .. }
                            | CsvColumn::Composite { .. }
                            | CsvColumn::Join { .. }
                            | CsvColumn::FirstNonEmpty { .. }
                    )
                ) {
                    return Err(CustomMappingError::Invalid(
                        "CSV layout is missing a mandatory output field",
                    ));
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn validate_layouts(layouts: &[CsvLayout]) -> Result<(), CustomMappingError> {
    let Some((first, alternatives)) = layouts.split_first() else {
        return Err(CustomMappingError::Invalid("CSV layouts"));
    };
    if layouts.len() > MAX_CUSTOM_PATTERNS {
        return Err(CustomMappingError::Invalid("CSV layouts"));
    }
    if alternatives
        .iter()
        .any(|layout| layout.dialect != first.dialect || layout.json_records != first.json_records)
    {
        return Err(CustomMappingError::Invalid(
            "layouts must use the same input format, JSON records path and CSV dialect",
        ));
    }
    layouts.iter().try_for_each(validate_layout)
}

fn validate_layout(layout: &CsvLayout) -> Result<(), CustomMappingError> {
    if layout.dialect.skip_rows > MAX_CSV_SKIP_ROWS {
        return Err(CustomMappingError::Invalid("CSV dialect skip_rows"));
    }
    if let Some(path) = &layout.json_records
        && ((!path.is_empty() && !path.starts_with('/')) || layout.dialect != CsvDialect::default())
    {
        return Err(CustomMappingError::Invalid(
            "json_records requires a JSON Pointer and the default dialect",
        ));
    }
    if layout.columns.is_empty()
        || layout.columns.len() > MAX_CUSTOM_COLUMNS
        || layout.requires.len() > MAX_CUSTOM_COLUMNS
        || layout.excludes.len() > MAX_CUSTOM_COLUMNS
    {
        return Err(CustomMappingError::Invalid("CSV layout columns"));
    }
    for name in layout.requires.iter().chain(&layout.excludes) {
        validate_name(name)?;
    }
    for (name, selector) in &layout.columns {
        validate_name(name)?;
        selector.validate()?;
    }
    Ok(())
}

pub(super) fn mapping_json(bytes: &[u8]) -> Result<serde_json::Value, CustomMappingError> {
    if bytes.len() > MAX_CUSTOM_MAPPING_BYTES {
        return Err(CustomMappingError::Limit("bytes", Cause::Rejected));
    }
    native_json::unique_value(bytes).map_err(|error| json_fault(&error))
}

pub(super) fn json_fault(error: &serde_json::Error) -> CustomMappingError {
    CustomMappingError::Syntax(JsonFault::from(error))
}

fn validate_name(name: &str) -> Result<(), CustomMappingError> {
    if name.is_empty()
        || name.len() > MAX_CUSTOM_FIELD_BYTES
        || name.trim() != name
        || name.chars().any(char::is_control)
    {
        return Err(CustomMappingError::Invalid("CSV column name"));
    }
    Ok(())
}

fn validate_value(value: &str) -> Result<(), CustomMappingError> {
    if value.len() > MAX_CUSTOM_FIELD_BYTES {
        return Err(CustomMappingError::Limit(
            "mapped field bytes",
            Cause::Rejected,
        ));
    }
    Ok(())
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}
