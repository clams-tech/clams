#![doc = r" Exact decimal text scanning and normalisation."]

use super::AmountError;

struct DecimalLexeme {
    body_start: usize,
    decimal_point: Option<usize>,
}

pub(super) fn exact_decimal_text(encoded: &str, precision: u8) -> Result<&str, AmountError> {
    let lexeme = scan_decimal_lexeme(encoded)?;
    match lexeme.decimal_point {
        Some(point) => normalize_fraction(encoded, lexeme.body_start, point, precision),
        None => Ok(encoded),
    }
}

fn scan_decimal_lexeme(encoded: &str) -> Result<DecimalLexeme, AmountError> {
    let bytes = encoded.as_bytes();
    let body_start = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let body = bytes
        .get(body_start..)
        .ok_or_else(|| parse_error("empty input"))?;
    if body.is_empty() {
        return Err(parse_error("a sign must be followed by digits"));
    }

    let mut decimal_point = None;
    let mut saw_digit = false;
    for (index, byte) in bytes.iter().copied().enumerate().skip(body_start) {
        match byte {
            b'0'..=b'9' => saw_digit = true,
            b'.' if decimal_point.is_none() => decimal_point = Some(index),
            b'.' => return Err(parse_error("more than one decimal point")),
            _ => return Err(parse_error("expected only decimal digits and one point")),
        }
    }
    if !saw_digit {
        return Err(parse_error("at least one digit is required"));
    }

    Ok(DecimalLexeme {
        body_start,
        decimal_point,
    })
}

fn normalize_fraction(
    encoded: &str,
    body_start: usize,
    point: usize,
    precision: u8,
) -> Result<&str, AmountError> {
    let bytes = encoded.as_bytes();
    let fractional = bytes
        .get(point..)
        .and_then(<[u8]>::split_first)
        .map(|(_, digits)| digits)
        .ok_or_else(|| parse_error("missing fractional digits"))?;
    let required_scale = fractional
        .iter()
        .rev()
        .skip_while(|digit| **digit == b'0')
        .count();
    if required_scale > usize::from(precision) {
        return Err(AmountError::ScaleExceeded {
            scale: u32::try_from(fractional.len()).unwrap_or(u32::MAX),
            precision,
        });
    }

    if required_scale == 0 {
        let (start, end) = if point > body_start {
            (0, point)
        } else {
            (bytes.len().saturating_sub(1), bytes.len())
        };
        return encoded
            .get(start..end)
            .ok_or_else(|| parse_error("missing integer digits"));
    }

    let end = point
        .checked_add(1)
        .and_then(|after_point| after_point.checked_add(required_scale))
        .ok_or_else(|| parse_error("amount text is too long"))?;
    encoded
        .get(..end)
        .ok_or_else(|| parse_error("missing fractional digits"))
}

pub(super) fn parse_error(message: &str) -> AmountError {
    AmountError::Parse {
        message: message.to_owned(),
    }
}
