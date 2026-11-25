#![doc = r" Parses and validates manifest defaults and user-supplied values for every plugin option kind."]

use super::{MAX_OPTION_ITEMS, MAX_OPTION_TEXT_BYTES, OptionKind, OptionValue};

#[doc = r" Maximum choices one `choices` option may declare."]
pub const MAX_OPTION_CHOICES: usize = 32;
#[doc = r" Maximum length of one choice label or decimal value, in bytes."]
pub const MAX_CHOICE_BYTES: usize = 128;

pub(super) fn valid_text(text: &str) -> bool {
    (1..=MAX_OPTION_TEXT_BYTES).contains(&text.len())
}

pub(super) fn valid_decimal(text: &str) -> bool {
    if text.is_empty() || text.len() > 64 {
        return false;
    }
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    let mut parts = unsigned.split('.');
    let Some(whole) = parts.next() else {
        return false;
    };
    let frac = parts.next();
    if parts.next().is_some() || whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    frac.is_none_or(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

fn parse_ascii_digits(bytes: &[u8]) -> Option<u32> {
    let mut value = 0_u32;
    for byte in bytes {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value
            .checked_mul(10)?
            .checked_add(u32::from(byte.wrapping_sub(b'0')))?;
    }
    Some(value)
}

pub(super) fn valid_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return false;
    }
    let Some(year) = bytes.get(0..4).and_then(parse_ascii_digits) else {
        return false;
    };
    let Some(month) = bytes.get(5..7).and_then(parse_ascii_digits) else {
        return false;
    };
    let Some(day) = bytes.get(8..10).and_then(parse_ascii_digits) else {
        return false;
    };
    let leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=max_day).contains(&day)
}

pub(super) fn parse_choices(raw: Vec<String>) -> Option<Vec<String>> {
    if raw.is_empty() || raw.len() > MAX_OPTION_CHOICES {
        return None;
    }
    let mut choices: Vec<String> = Vec::with_capacity(raw.len());
    for choice in raw {
        let valid = (1..=MAX_CHOICE_BYTES).contains(&choice.len())
            && choice
                .bytes()
                .all(|byte| byte == b' ' || byte.is_ascii_graphic());
        if !valid || choices.contains(&choice) {
            return None;
        }
        choices.push(choice);
    }
    Some(choices)
}

pub(super) fn default_value(
    kind: OptionKind,
    choices: &[String],
    value: &toml::Value,
) -> Option<OptionValue> {
    match kind {
        OptionKind::String => value
            .as_str()
            .filter(|text| valid_text(text))
            .map(|text| OptionValue::Text(text.to_owned())),
        OptionKind::StringList => default_string_list(value),
        OptionKind::Bool => value.as_bool().map(OptionValue::Flag),
        OptionKind::Choices => value
            .as_str()
            .filter(|text| choices.iter().any(|choice| choice == text))
            .map(|text| OptionValue::Text(text.to_owned())),
        OptionKind::Integer => value.as_integer().map(OptionValue::Integer),
        OptionKind::Decimal => value
            .as_str()
            .filter(|text| valid_decimal(text))
            .map(|text| OptionValue::Decimal(text.to_owned())),
        OptionKind::Date => value
            .as_str()
            .filter(|text| valid_date(text))
            .map(|text| OptionValue::Date(text.to_owned())),
    }
}

fn default_string_list(value: &toml::Value) -> Option<OptionValue> {
    let items = value.as_array()?;
    if items.len() > MAX_OPTION_ITEMS {
        return None;
    }
    items
        .iter()
        .map(|item| {
            item.as_str()
                .filter(|text| valid_text(text) && !text.contains(','))
                .map(str::to_owned)
        })
        .collect::<Option<Vec<_>>>()
        .map(OptionValue::TextList)
}

fn parse_bool(text: &str) -> Result<OptionValue, &'static str> {
    match text {
        "true" => Ok(OptionValue::Flag(true)),
        "false" => Ok(OptionValue::Flag(false)),
        _ => Err("true or false"),
    }
}

fn parse_choice(choices: &[String], text: &str) -> Result<OptionValue, &'static str> {
    if choices.iter().any(|choice| choice == text) {
        Ok(OptionValue::Text(text.to_owned()))
    } else {
        Err("one of the option's declared choices")
    }
}

fn parse_text(text: &str) -> Result<OptionValue, &'static str> {
    if valid_text(text) {
        Ok(OptionValue::Text(text.to_owned()))
    } else {
        Err("a string of 1 to 1024 bytes")
    }
}

fn parse_decimal(text: &str) -> Result<OptionValue, &'static str> {
    if valid_decimal(text) {
        Ok(OptionValue::Decimal(text.to_owned()))
    } else {
        Err("a decimal number such as 12.50 or -0.05")
    }
}

fn parse_date(text: &str) -> Result<OptionValue, &'static str> {
    if valid_date(text) {
        Ok(OptionValue::Date(text.to_owned()))
    } else {
        Err("a calendar date in YYYY-MM-DD format")
    }
}

pub(super) fn parse_runtime(
    kind: OptionKind,
    choices: &[String],
    text: &str,
) -> Result<OptionValue, &'static str> {
    match kind {
        OptionKind::String => parse_text(text),
        OptionKind::StringList => parse_runtime_list(text),
        OptionKind::Bool => parse_bool(text),
        OptionKind::Choices => parse_choice(choices, text),
        OptionKind::Integer => text
            .parse::<i64>()
            .map(OptionValue::Integer)
            .or(Err("a signed 64-bit integer")),
        OptionKind::Decimal => parse_decimal(text),
        OptionKind::Date => parse_date(text),
    }
}

fn parse_runtime_list(text: &str) -> Result<OptionValue, &'static str> {
    if text.is_empty() {
        return Ok(OptionValue::TextList(Vec::new()));
    }
    let items: Vec<String> = text.split(',').map(str::to_owned).collect();
    if items.len() > MAX_OPTION_ITEMS || !items.iter().all(|item| valid_text(item)) {
        return Err("up to 256 comma-separated items of 1 to 1024 bytes each");
    }
    Ok(OptionValue::TextList(items))
}

pub(super) fn value_text(value: &OptionValue) -> String {
    if matches!(value, OptionValue::TextList(items) if items.is_empty()) {
        return "none".to_owned();
    }
    input_text(value)
}

pub(super) fn input_text(value: &OptionValue) -> String {
    match value {
        OptionValue::Text(text) | OptionValue::Decimal(text) | OptionValue::Date(text) => {
            text.clone()
        }
        OptionValue::TextList(items) => items.join(","),
        OptionValue::Flag(flag) => flag.to_string(),
        OptionValue::Integer(number) => number.to_string(),
    }
}
