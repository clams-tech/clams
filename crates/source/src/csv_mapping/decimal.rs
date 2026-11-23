#![doc = "Mapping-declared decimal spellings and their conversion to canonical decimal text."]

use crate::custom::{CustomMappingError, MAX_CUSTOM_FIELD_BYTES};
use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeSet;
use std::fmt;

#[doc = "Minus characters no separator or affix may contain, whichever one `minus_sign` selects."]
const MINUS_SIGNS: [char; 2] = ['-', '\u{2212}'];

#[doc = "How one column spells a decimal number, converted to text such as `-1234.56`."]
#[doc = ""]
#[doc = "It is read only from a JSON object, and fields equal to their defaults are omitted when written."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(remote = "Self", default, deny_unknown_fields)]
pub struct DecimalFormat {
    #[doc = "Exact text required before the digits, such as `$`."]
    #[serde(skip_serializing_if = "String::is_empty")]
    pub prefix: String,
    #[doc = "Exact text required after the digits, such as ` BTC`."]
    #[serde(skip_serializing_if = "String::is_empty")]
    pub suffix: String,
    #[doc = "Thousands separator. When present in a cell, groups are one to three leading digits followed by groups of exactly three."]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_separator: Option<char>,
    #[doc = "Separator between whole and fractional digits."]
    #[serde(skip_serializing_if = "is_default_decimal_separator")]
    pub decimal_separator: char,
    #[doc = "Character every minus notation uses, such as `-` or `\u{2212}`."]
    #[serde(skip_serializing_if = "is_default_minus_sign")]
    pub minus_sign: char,
    #[doc = "Accepted spellings of a positive number. A declared list replaces the default."]
    #[serde(skip_serializing_if = "is_default_positive")]
    pub positive: BTreeSet<PositiveNotation>,
    #[doc = "Accepted spellings of a negative number. A declared list replaces the default."]
    #[serde(skip_serializing_if = "is_default_negative")]
    pub negative: BTreeSet<NegativeNotation>,
}

impl Serialize for DecimalFormat {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Self::serialize(self, serializer)
    }
}

impl<'de> Deserialize<'de> for DecimalFormat {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(ObjectOnly)
    }
}

struct ObjectOnly;

impl<'de> Visitor<'de> for ObjectOnly {
    type Value = DecimalFormat;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a decimal format object")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<DecimalFormat, A::Error> {
        DecimalFormat::deserialize(MapAccessDeserializer::new(map))
    }
}

fn is_default_decimal_separator(value: &impl PartialEq<char>) -> bool {
    value.eq(&DecimalFormat::default().decimal_separator)
}

fn is_default_minus_sign(value: &impl PartialEq<char>) -> bool {
    value.eq(&DecimalFormat::default().minus_sign)
}

fn is_default_positive(value: &BTreeSet<PositiveNotation>) -> bool {
    *value == DecimalFormat::default().positive
}

fn is_default_negative(value: &BTreeSet<NegativeNotation>) -> bool {
    *value == DecimalFormat::default().negative
}

#[doc = "One accepted spelling of a positive decimal."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PositiveNotation {
    #[doc = "No sign, as in `$12.20`."]
    Unmarked,
    #[doc = "A plus before the prefix, as in `+$12.20`."]
    Plus,
    #[doc = "A plus after the prefix, as in `$+12.20`."]
    PlusAfterPrefix,
}

#[doc = "One accepted spelling of a negative decimal."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NegativeNotation {
    #[doc = "A minus before the prefix, as in `-$12.20`."]
    Minus,
    #[doc = "A minus after the prefix, as in `$-12.20`."]
    MinusAfterPrefix,
    #[doc = "A minus at the end of the cell, after any suffix, as in `12.20-`."]
    TrailingMinus,
    #[doc = "Accounting brackets around the whole cell, as in `($12.20)` or `(0.42 BTC)`."]
    Brackets,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sign {
    Positive,
    Negative,
}

impl Default for DecimalFormat {
    fn default() -> Self {
        Self {
            prefix: String::new(),
            suffix: String::new(),
            group_separator: None,
            decimal_separator: '.',
            minus_sign: '-',
            positive: BTreeSet::from([PositiveNotation::Unmarked]),
            negative: BTreeSet::from([NegativeNotation::Minus]),
        }
    }
}

impl DecimalFormat {
    pub(super) fn validate(&self) -> Result<(), CustomMappingError> {
        if self.positive.is_empty() && self.negative.is_empty() {
            return Err(CustomMappingError::Invalid(
                "decimal format needs at least one positive or negative notation",
            ));
        }
        if self.minus_sign.is_ascii_digit()
            || self.minus_sign.is_control()
            || matches!(self.minus_sign, '+' | '(' | ')')
        {
            return Err(CustomMappingError::Invalid(
                "decimal minus_sign must not be a digit, plus, bracket or control character",
            ));
        }
        self.validate_separators()?;
        if self.prefix.ends_with(self.decimal_separator)
            || self.suffix.starts_with(self.decimal_separator)
        {
            return Err(CustomMappingError::Invalid(
                "decimal prefix must not end, and suffix must not start, with the decimal_separator",
            ));
        }
        for affix in [&self.prefix, &self.suffix] {
            if affix.len() > MAX_CUSTOM_FIELD_BYTES {
                return Err(CustomMappingError::Invalid(
                    "decimal prefix or suffix length",
                ));
            }
            if affix.chars().any(|character| self.reserved(character)) {
                return Err(CustomMappingError::Invalid(
                    "decimal prefix and suffix must not contain digits, signs, brackets or control characters",
                ));
            }
        }
        Ok(())
    }

    fn validate_separators(&self) -> Result<(), CustomMappingError> {
        let separators = std::iter::once(self.decimal_separator).chain(self.group_separator);
        for separator in separators {
            if self.reserved(separator) {
                return Err(CustomMappingError::Invalid(
                    "decimal separators must not be digits, signs, brackets or control characters",
                ));
            }
        }
        if self.group_separator == Some(self.decimal_separator) {
            return Err(CustomMappingError::Invalid(
                "decimal group_separator must differ from decimal_separator",
            ));
        }
        Ok(())
    }

    fn reserved(&self, character: char) -> bool {
        character.is_ascii_digit()
            || character.is_control()
            || character == self.minus_sign
            || MINUS_SIGNS.contains(&character)
            || matches!(character, '+' | '(' | ')')
    }

    #[doc = "Converts a cell spelled in this format to canonical decimal text, or `None` when it does not match."]
    pub(crate) fn canonical(&self, input: &str) -> Option<String> {
        let (outer, body) = self.outer_sign(input);
        let after_prefix = body.strip_prefix(self.prefix.as_str())?;
        let (sign, unsigned) = match outer {
            Some(sign) => (sign, after_prefix),
            None => self.inner_sign(after_prefix)?,
        };
        let number = self.number(unsigned.strip_suffix(self.suffix.as_str())?)?;
        Some(match sign {
            Sign::Negative => format!("-{number}"),
            Sign::Positive => number,
        })
    }

    fn outer_sign<'text>(&self, input: &'text str) -> (Option<Sign>, &'text str) {
        let negative = |notation| self.negative.contains(&notation);
        if negative(NegativeNotation::Brackets)
            && let Some(inner) = input
                .strip_prefix('(')
                .and_then(|rest| rest.strip_suffix(')'))
        {
            return (Some(Sign::Negative), inner);
        }
        if negative(NegativeNotation::TrailingMinus)
            && let Some(inner) = input.strip_suffix(self.minus_sign)
        {
            return (Some(Sign::Negative), inner);
        }
        if negative(NegativeNotation::Minus)
            && let Some(inner) = input.strip_prefix(self.minus_sign)
        {
            return (Some(Sign::Negative), inner);
        }
        if self.positive.contains(&PositiveNotation::Plus)
            && let Some(inner) = input.strip_prefix('+')
        {
            return (Some(Sign::Positive), inner);
        }
        (None, input)
    }

    fn inner_sign<'text>(&self, text: &'text str) -> Option<(Sign, &'text str)> {
        if self.negative.contains(&NegativeNotation::MinusAfterPrefix)
            && let Some(rest) = text.strip_prefix(self.minus_sign)
        {
            return Some((Sign::Negative, rest));
        }
        if self.positive.contains(&PositiveNotation::PlusAfterPrefix)
            && let Some(rest) = text.strip_prefix('+')
        {
            return Some((Sign::Positive, rest));
        }
        self.positive
            .contains(&PositiveNotation::Unmarked)
            .then_some((Sign::Positive, text))
    }

    fn number(&self, text: &str) -> Option<String> {
        let (whole, fraction) = match text.split_once(self.decimal_separator) {
            Some((whole, fraction)) if digits(fraction) => (whole, Some(fraction)),
            Some(_) => return None,
            None => (text, None),
        };
        let mut output = self.whole(whole)?;
        if let Some(fraction) = fraction {
            output.push('.');
            output.push_str(fraction);
        }
        Some(output)
    }

    fn whole(&self, whole: &str) -> Option<String> {
        let Some(separator) = self.group_separator else {
            return digits(whole).then(|| whole.to_owned());
        };
        let mut groups = whole.split(separator);
        let first = groups.next()?;
        let rest: Vec<&str> = groups.collect();
        let valid = digits(first)
            && (rest.is_empty()
                || (first.len() <= 3
                    && rest.iter().all(|group| group.len() == 3 && digits(group))));
        valid.then(|| whole.replace(separator, ""))
    }
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}
