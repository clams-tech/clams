#![doc = "Duplicate-key-rejecting JSON parsing of native node responses."]
use crate::Cause;
use serde::de::{Deserialize, DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::fmt;

pub(crate) struct Unique(pub(crate) Value);
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Seed { exact: false }.deserialize(deserializer)
    }
}

#[doc = " What the arbitrary-precision parser calls the single key of the object it shows a decimal as."]
const NUMBER_KEY: &str = "$serde_json::private::Number";

#[derive(Clone, Copy)]
struct Seed {
    exact: bool,
}
impl<'de> DeserializeSeed<'de> for Seed {
    type Value = Unique;
    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Unique, D::Error> {
        deserializer.deserialize_any(UniqueVisitor { exact: self.exact })
    }
}
struct UniqueVisitor {
    exact: bool,
}
impl<'de> Visitor<'de> for UniqueVisitor {
    type Value = Unique;
    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("JSON without duplicate object keys")
    }
    fn visit_bool<E>(self, value: bool) -> Result<Unique, E> {
        Ok(Unique(value.into()))
    }
    fn visit_i64<E>(self, value: i64) -> Result<Unique, E> {
        Ok(Unique(value.into()))
    }
    fn visit_u64<E>(self, value: u64) -> Result<Unique, E> {
        Ok(Unique(value.into()))
    }
    fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Unique, E> {
        serde_json::Number::from_f64(value)
            .map(|v| Unique(Value::Number(v)))
            .ok_or_else(|| E::custom("non-finite number"))
    }
    fn visit_str<E>(self, value: &str) -> Result<Unique, E> {
        Ok(Unique(value.into()))
    }
    fn visit_unit<E>(self) -> Result<Unique, E> {
        Ok(Unique(Value::Null))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Unique, A::Error> {
        let mut values = Vec::new();
        while let Some(Unique(value)) = seq.next_element_seed(Seed { exact: self.exact })? {
            values.push(value);
        }
        Ok(Unique(Value::Array(values)))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Unique, A::Error> {
        let mut values = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if self.exact && values.is_empty() && key == NUMBER_KEY {
                let text: String = map.next_value()?;
                let number = serde_json::from_str(&text).map_err(serde::de::Error::custom)?;
                if map.next_key::<String>()?.is_some() {
                    return Err(serde::de::Error::custom("number with extra keys"));
                }
                return Ok(Unique(number));
            }
            let serde_json::map::Entry::Vacant(slot) = values.entry(key) else {
                return Err(serde::de::Error::custom("duplicate key"));
            };
            let Unique(value) = map.next_value_seed(Seed { exact: self.exact })?;
            slot.insert(value);
        }
        Ok(Unique(Value::Object(values)))
    }
}
pub(crate) fn object(bytes: &[u8]) -> Result<Map<String, Value>, Cause> {
    match serde_json::from_slice::<Unique>(bytes)?.0 {
        Value::Object(value) => Ok(value),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Err(Cause::Rejected)
        }
    }
}

#[doc = " Parses duplicate-free JSON whose decimal numbers keep their exact text, once, into the value"]
#[doc = " `serde_json` itself would build. [`object`] turns a decimal number into an object instead."]
pub(crate) fn exact_value(bytes: &[u8]) -> Result<Value, serde_json::Error> {
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    let value = Seed { exact: true }.deserialize(&mut deserializer)?.0;
    deserializer.end()?;
    Ok(value)
}

#[doc = " Parses a duplicate-free JSON object whose decimal numbers keep their exact text."]
pub(crate) fn exact_object(bytes: &[u8]) -> Result<Map<String, Value>, Cause> {
    match exact_value(bytes)? {
        Value::Object(value) => Ok(value),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Err(Cause::Rejected)
        }
    }
}

#[doc = " Parses normalization's top-level number or plain/suffixed text millisatoshi dialect."]
#[doc = " Text keeps Rust `u64` parsing semantics, including a leading plus sign; object-valued fields"]
#[doc = " remain the caller's separate contract."]
pub(crate) fn parse_msat_scalar(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| {
        let text = value.as_str()?;
        parse_signless_u64(strip_msat_suffix(text))
    })
}

#[doc = " Removes the exact native millisatoshi suffix without deciding the caller's digit dialect."]
pub(crate) fn strip_msat_suffix(text: &str) -> &str {
    text.strip_suffix("msat").unwrap_or(text)
}

fn fold_digits<T: Copy>(digits: &str, zero: T, step: impl Fn(T, u32) -> Option<T>) -> Option<T> {
    if digits.is_empty() {
        return None;
    }
    digits.bytes().try_fold(zero, |total, byte| {
        step(total, char::from(byte).to_digit(10)?)
    })
}

#[doc = " Parses nonempty ASCII decimal digits while rejecting signs and other spellings."]
pub(crate) fn parse_ascii_u64(digits: &str) -> Option<u64> {
    fold_digits(digits, 0_u64, |total, digit| {
        total.checked_mul(10)?.checked_add(u64::from(digit))
    })
}

#[doc = " Parses nonempty ASCII decimal digits that fit `u32`."]
pub(crate) fn parse_ascii_u32(digits: &str) -> Option<u32> {
    fold_digits(digits, 0_u32, |total, digit| {
        total.checked_mul(10)?.checked_add(digit)
    })
}

#[doc = " Parses ASCII decimal digits without a leading zero, except the single digit `0`."]
pub(crate) fn parse_canonical_u64(digits: &str) -> Option<u64> {
    if digits.len() > 1 && digits.starts_with('0') {
        return None;
    }
    parse_ascii_u64(digits)
}

#[doc = " Parses Rust `u64` text: ASCII digits with one optional leading plus sign."]
pub(crate) fn parse_signless_u64(text: &str) -> Option<u64> {
    parse_ascii_u64(text.strip_prefix('+').unwrap_or(text))
}

#[doc = " Parses an optionally `-` prefixed nonempty ASCII decimal integer; `+` and other spellings are rejected."]
pub(crate) fn parse_ascii_i64(text: &str) -> Option<i64> {
    let (negative, digits) = text
        .strip_prefix('-')
        .map_or((false, text), |rest| (true, rest));
    fold_digits(digits, 0_i64, |total, digit| {
        let scaled = total.checked_mul(10)?;
        if negative {
            scaled.checked_sub(i64::from(digit))
        } else {
            scaled.checked_add(i64::from(digit))
        }
    })
}

#[doc = " Parses nonnegative ASCII decimal text such as `12` or `12.5` into units of `10^-precision`."]
#[doc = " A fraction needs at least one digit and at most `precision` digits; signs and exponents are rejected."]
pub(crate) fn parse_ascii_decimal(text: &str, precision: u32) -> Option<u64> {
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) if !fraction.is_empty() => (whole, fraction),
        Some(_) => return None,
        None => (text, ""),
    };
    let mut total = parse_ascii_u64(whole)?;
    let mut digits = fraction.bytes();
    for _ in 0..precision {
        let digit = match digits.next() {
            Some(byte) => u64::from(char::from(byte).to_digit(10)?),
            None => 0,
        };
        total = total.checked_mul(10)?.checked_add(digit)?;
    }
    digits.next().is_none().then_some(total)
}

#[doc = " Reads an optional field handle that must be an unsigned JSON number fitting `u32`."]
pub(crate) fn u32_value(value: Option<&Value>) -> Result<u32, Cause> {
    let number = value.and_then(Value::as_u64).ok_or(Cause::Rejected)?;
    Ok(u32::try_from(number)?)
}

#[doc = " A decimal `u64` serialized as canonical JSON text, as LND emits int64 fields."]
pub(crate) struct NativeU64(pub(crate) u64);

impl<'de> Deserialize<'de> for NativeU64 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        parse_canonical_u64(&text)
            .map(Self)
            .ok_or_else(|| serde::de::Error::custom("invalid native u64"))
    }
}

#[doc = " How a native integer field encodes its unit."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NativeAmountText {
    #[doc = " Canonical digits with no unit suffix."]
    Plain,
    #[doc = " Canonical digits with an optional `msat` suffix."]
    Msat,
}

#[doc = " Reads a native unsigned integer given as a JSON number or ASCII digit text."]
pub(crate) fn native_integer(value: &Value, unit: NativeAmountText) -> Option<u64> {
    match value {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => parse_ascii_u64(match unit {
            NativeAmountText::Msat => strip_msat_suffix(text),
            NativeAmountText::Plain => text,
        }),
        Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => None,
    }
}
