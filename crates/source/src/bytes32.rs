#![doc = "Hex encoding and decoding of 32-byte values."]
use crate::Cause;
use base64::{Engine as _, engine::general_purpose::STANDARD};

#[doc = r" Value of one ASCII hexadecimal digit of either case."]
pub(crate) const fn hex_nibble(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => value.checked_sub(b'0'),
        b'a'..=b'f' => value.checked_sub(b'a' - 10),
        b'A'..=b'F' => value.checked_sub(b'A' - 10),
        _ => None,
    }
}

#[doc = r" Encodes bytes as lowercase hexadecimal digits."]
pub(crate) fn encode_hex_slice(value: &[u8]) -> String {
    value
        .iter()
        .flat_map(|byte| [byte >> 4, byte & 0x0f])
        .filter_map(|nibble| char::from_digit(u32::from(nibble), 16))
        .collect()
}

#[doc = r" Encodes 32 bytes as 64 lowercase hexadecimal digits."]
pub(crate) fn encode_hex(value: &[u8; 32]) -> String {
    encode_hex_slice(value)
}

#[doc = r" Decodes an even number of hexadecimal digits of either case."]
pub(crate) fn decode_hex_vec(text: &str) -> Option<Vec<u8>> {
    let (pairs, remainder) = text.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    let mut bytes = Vec::with_capacity(pairs.len());
    for &[high, low] in pairs {
        bytes.push((hex_nibble(high)? << 4) | hex_nibble(low)?);
    }
    Some(bytes)
}

#[doc = r" Decodes exactly 64 hexadecimal digits of either case into 32 bytes."]
pub(crate) fn decode_hex(text: &str) -> Option<[u8; 32]> {
    decode_hex_bytes(text.as_bytes())
}

#[doc = r" Decodes exactly 64 ASCII hexadecimal digits of either case into 32 bytes."]
pub(crate) fn decode_hex_bytes(digits: &[u8]) -> Option<[u8; 32]> {
    if digits.len() != 64 {
        return None;
    }
    let mut bytes = [0_u8; 32];
    for (target, pair) in bytes.iter_mut().zip(digits.as_chunks::<2>().0) {
        let [high, low] = *pair;
        *target = (hex_nibble(high)? << 4) | hex_nibble(low)?;
    }
    Some(bytes)
}

#[doc = r" Decodes standard padded base64 that holds exactly 32 bytes."]
pub(crate) fn decode_base64(text: &str) -> Result<[u8; 32], Cause> {
    Ok(STANDARD.decode(text)?.try_into()?)
}
