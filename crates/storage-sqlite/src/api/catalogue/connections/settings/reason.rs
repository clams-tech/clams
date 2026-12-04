#![doc = r" Closed, secret-free reasons for rejected connection settings."]
#![doc = r""]
#![doc = r" A reason names a settings field and a static bound or rule. It never carries a"]
#![doc = r" supplied value, so endpoints, keys, descriptors and credentials cannot reach its"]
#![doc = r" stable code or its message."]

mod field;
mod rule;

pub use field::FieldProblem;
pub use rule::ConfigurationRule;

use super::StorageError;
use std::fmt;

#[doc = r" Why supplied connection settings were rejected."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigurationReason {
    #[doc = r" One named field breaks its own bound."]
    Field {
        #[doc = r" Static settings field path, such as `definitions.target.end`."]
        field: &'static str,
        #[doc = r" The bound the field breaks."]
        problem: FieldProblem,
    },
    #[doc = r" A rule spanning fields or definitions is broken."]
    Rule(ConfigurationRule),
}

impl ConfigurationReason {
    #[doc = r" A field-level rejection."]
    #[must_use]
    pub const fn field(field: &'static str, problem: FieldProblem) -> Self {
        Self::Field { field, problem }
    }

    #[doc = r" The stable machine-readable code for this reason."]
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Field { problem, .. } => problem.code(),
            Self::Rule(rule) => rule.code(),
        }
    }
}

impl fmt::Display for ConfigurationReason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Field { field, problem } => problem.describe(field, formatter),
            Self::Rule(rule) => rule.describe(formatter),
        }
    }
}

impl std::error::Error for ConfigurationReason {}

impl From<ConfigurationRule> for ConfigurationReason {
    fn from(rule: ConfigurationRule) -> Self {
        Self::Rule(rule)
    }
}

impl From<ConfigurationReason> for StorageError {
    fn from(reason: ConfigurationReason) -> Self {
        Self::InvalidInput(reason.to_string())
    }
}

#[doc = r" Requires `value` to lie in the inclusive range `min..=max`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a range reason naming `field` and both bounds."]
pub(crate) fn within(
    field: &'static str,
    value: u64,
    min: u64,
    max: u64,
) -> Result<(), ConfigurationReason> {
    if (min..=max).contains(&value) {
        Ok(())
    } else {
        Err(ConfigurationReason::field(
            field,
            FieldProblem::Range { min, max },
        ))
    }
}

#[doc = r" Requires nonempty, trimmed, control-free text of at most `max_bytes` bytes."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a text reason naming `field` and its byte bound."]
pub(crate) fn bounded_text(
    field: &'static str,
    value: &str,
    max_bytes: usize,
) -> Result<(), ConfigurationReason> {
    if value.is_empty()
        || value.len() > max_bytes
        || value.trim() != value
        || value.chars().any(char::is_control)
    {
        return Err(ConfigurationReason::field(
            field,
            FieldProblem::Text { max_bytes },
        ));
    }
    Ok(())
}

#[doc = r" Requires a collection of `count` entries to hold `min..=max` entries."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a count reason naming `field` and both bounds."]
pub(crate) fn entries(
    field: &'static str,
    count: usize,
    min: usize,
    max: usize,
) -> Result<(), ConfigurationReason> {
    if (min..=max).contains(&count) {
        Ok(())
    } else {
        Err(ConfigurationReason::field(
            field,
            FieldProblem::Entries {
                min: widen(min),
                max: widen(max),
            },
        ))
    }
}

#[doc = r" Widens a platform size for display; sizes beyond `u64` saturate."]
#[must_use]
fn widen(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}
