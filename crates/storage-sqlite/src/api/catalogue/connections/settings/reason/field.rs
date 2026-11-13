#![doc = r" Field problems reported by configuration validation."]

use std::fmt;

#[doc = r" The bound one named settings field breaks. Bounds are static, never supplied values."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldProblem {
    #[doc = r" The field is absent or empty."]
    Required,
    #[doc = r" The field is present but this contract does not accept it."]
    NotAccepted,
    #[doc = r" The field must be nonempty, trimmed, control-free text within a byte bound."]
    Text {
        #[doc = r" Maximum UTF-8 byte length."]
        max_bytes: usize,
    },
    #[doc = r" The field does not parse as the expected kind of value."]
    Format {
        #[doc = r" Static description of the accepted form."]
        expected: &'static str,
    },
    #[doc = r" The number lies outside an inclusive range."]
    Range {
        #[doc = r" Smallest accepted value."]
        min: u64,
        #[doc = r" Largest accepted value."]
        max: u64,
    },
    #[doc = r" The collection holds too few or too many entries."]
    Entries {
        #[doc = r" Fewest accepted entries."]
        min: u64,
        #[doc = r" Most accepted entries."]
        max: u64,
    },
    #[doc = r" The field must not be smaller than another field."]
    AtLeast {
        #[doc = r" The other static field path."]
        other: &'static str,
    },
    #[doc = r" The field must be greater than another field."]
    Exceeds {
        #[doc = r" The other static field path."]
        other: &'static str,
    },
    #[doc = r" The field must not exceed another field."]
    AtMost {
        #[doc = r" The other static field path."]
        other: &'static str,
    },
}

impl FieldProblem {
    pub(super) const fn code(self) -> &'static str {
        match self {
            Self::Required => "field_required",
            Self::NotAccepted => "field_not_accepted",
            Self::Text { .. } => "field_text_invalid",
            Self::Format { .. } => "field_format_invalid",
            Self::Range { .. } => "field_out_of_range",
            Self::Entries { .. } => "field_entry_count_out_of_range",
            Self::AtLeast { .. } => "field_below_other_field",
            Self::Exceeds { .. } => "field_not_above_other_field",
            Self::AtMost { .. } => "field_above_other_field",
        }
    }

    pub(super) fn describe(self, field: &str, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Required => write!(formatter, "{field} is required"),
            Self::NotAccepted => write!(formatter, "{field} is not accepted"),
            Self::Text { max_bytes } => write!(
                formatter,
                "{field} must be nonempty trimmed text without control characters, at most {max_bytes} bytes"
            ),
            Self::Format { expected } => write!(formatter, "{field} must be {expected}"),
            Self::Range { min, max } => {
                write!(formatter, "{field} must be between {min} and {max}")
            }
            Self::Entries { min, max } => {
                write!(
                    formatter,
                    "{field} must contain between {min} and {max} entries"
                )
            }
            Self::AtLeast { other } => write!(formatter, "{field} must be at least {other}"),
            Self::Exceeds { other } => write!(formatter, "{field} must exceed {other}"),
            Self::AtMost { other } => write!(formatter, "{field} must not exceed {other}"),
        }
    }
}
