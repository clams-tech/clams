#![doc = r" Classification of JSON input faults."]

use serde_json::error::Category;
use std::error::Error;
use std::fmt;

#[doc = r" Position and class of a JSON failure. `serde_json` messages can quote the"]
#[doc = r" offending value or an unknown key, which may be a credential, so only this"]
#[doc = r" projection is kept: a closed class plus, for missing or duplicate fields, the"]
#[doc = r" schema field name the target type declares."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonFault {
    class: Class,
    line: usize,
    column: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Class {
    Read,
    Syntax,
    EndOfInput,
    Data(DataClass),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum DataClass {
    UnknownField,
    UnknownVariant,
    MissingField(String),
    DuplicateField(String),
    InvalidType,
    InvalidValue,
    InvalidLength,
    Unexpected,
}

const MISSING_FIELD: &str = "missing field `";
const DUPLICATE_FIELD: &str = "duplicate field `";

impl JsonFault {
    #[doc = "The declared schema field named by a missing or duplicate-field error."]
    #[must_use]
    pub fn declared_field(&self) -> Option<&str> {
        if let Class::Data(DataClass::MissingField(name) | DataClass::DuplicateField(name)) =
            &self.class
        {
            Some(name)
        } else {
            None
        }
    }
}

impl DataClass {
    fn classify(message: &str) -> Self {
        if let Some(name) = schema_field(message, MISSING_FIELD) {
            return Self::MissingField(name);
        }
        if let Some(name) = schema_field(message, DUPLICATE_FIELD) {
            return Self::DuplicateField(name);
        }
        [
            ("unknown field `", Self::UnknownField),
            ("unknown variant `", Self::UnknownVariant),
            ("invalid type:", Self::InvalidType),
            ("invalid value:", Self::InvalidValue),
            ("invalid length ", Self::InvalidLength),
        ]
        .into_iter()
        .find_map(|(prefix, class)| message.starts_with(prefix).then_some(class))
        .unwrap_or(Self::Unexpected)
    }
}

#[doc = r" The field name serde reports after `prefix`, kept only when it is a plain"]
#[doc = r" schema identifier."]
fn schema_field(message: &str, prefix: &str) -> Option<String> {
    let name = message.strip_prefix(prefix)?.split('`').next()?;
    let schema = !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
    schema.then(|| name.to_owned())
}

impl fmt::Display for DataClass {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownField => formatter.write_str("unknown field"),
            Self::UnknownVariant => formatter.write_str("unknown variant"),
            Self::MissingField(name) => write!(formatter, "missing required field {name}"),
            Self::DuplicateField(name) => write!(formatter, "duplicate field {name}"),
            Self::InvalidType => formatter.write_str("value has the wrong type"),
            Self::InvalidValue => formatter.write_str("value is not accepted"),
            Self::InvalidLength => formatter.write_str("value has the wrong length"),
            Self::Unexpected => formatter.write_str("unexpected value"),
        }
    }
}

impl fmt::Display for JsonFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.class {
            Class::Read => formatter.write_str("read failure")?,
            Class::Syntax => formatter.write_str("syntax error")?,
            Class::EndOfInput => formatter.write_str("unexpected end of input")?,
            Class::Data(class) => fmt::Display::fmt(class, formatter)?,
        }
        write!(formatter, " at line {} column {}", self.line, self.column)
    }
}

impl Error for JsonFault {}

impl From<&serde_json::Error> for JsonFault {
    fn from(error: &serde_json::Error) -> Self {
        let class = match error.classify() {
            Category::Io => Class::Read,
            Category::Syntax => Class::Syntax,
            Category::Eof => Class::EndOfInput,
            Category::Data => Class::Data(DataClass::classify(&error.to_string())),
        };
        Self {
            class,
            line: error.line(),
            column: error.column(),
        }
    }
}
