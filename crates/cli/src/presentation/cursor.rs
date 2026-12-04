#![doc = "Opaque URL-safe base64 pagination cursors and next-page hints."]

use serde::{Serialize, de::DeserializeOwned};

use crate::storage::CliResult;

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

#[doc = "Encodes a typed pagination cursor as an opaque URL-safe base64 string."]
pub(crate) fn encode<T: Serialize>(value: &T) -> CliResult<String> {
    let bytes = serde_json::to_vec(value)?;
    Ok(encode_url_safe(&bytes))
}

#[doc = "Encodes an optional pagination cursor into an optional opaque string."]
pub(crate) fn encode_optional<T: Serialize>(value: Option<&T>) -> CliResult<Option<String>> {
    value.map(encode).transpose()
}

#[doc = "Decodes an opaque URL-safe base64 pagination cursor."]
pub(crate) fn decode<T: DeserializeOwned>(encoded: &str, label: &str) -> CliResult<T> {
    let bytes = decode_url_safe(encoded).ok_or_else(|| {
        format!("invalid {label} cursor; pass the exact next cursor from the previous page")
    })?;
    serde_json::from_slice(&bytes).map_err(crate::failure::context(format!(
        "invalid {label} cursor; pass the exact next cursor from the previous page"
    )))
}

#[doc = "Decodes an optional opaque pagination cursor."]
pub(crate) fn decode_optional<T: DeserializeOwned>(
    encoded: Option<&str>,
    label: &str,
) -> CliResult<Option<T>> {
    encoded.map(|raw| decode(raw, label)).transpose()
}

#[doc = "Appends the next-page hint for `argument`, the exact `--cursor` token."]
pub(crate) fn push_continuation(message: &mut String, argument: &str) {
    if super::plain() {
        return;
    }
    let quoted = argument.replace('\'', "'\\''");
    message.push_str("\n\nMore results remain. Continue with --cursor '");
    message.push_str(&quoted);
    message.push_str("' and the same selection.");
}

fn encode_url_safe(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3).saturating_mul(4));
    let (chunks, remainder) = bytes.as_chunks::<3>();
    for &[first, second, third] in chunks {
        let bits = (u32::from(first) << 16) | (u32::from(second) << 8) | u32::from(third);
        push_sextet(&mut out, (bits >> 18) & 0x3f);
        push_sextet(&mut out, (bits >> 12) & 0x3f);
        push_sextet(&mut out, (bits >> 6) & 0x3f);
        push_sextet(&mut out, bits & 0x3f);
    }
    match remainder {
        [first] => {
            let bits = u32::from(*first) << 16;
            push_sextet(&mut out, (bits >> 18) & 0x3f);
            push_sextet(&mut out, (bits >> 12) & 0x3f);
        }
        [first, second] => {
            let bits = (u32::from(*first) << 16) | (u32::from(*second) << 8);
            push_sextet(&mut out, (bits >> 18) & 0x3f);
            push_sextet(&mut out, (bits >> 12) & 0x3f);
            push_sextet(&mut out, (bits >> 6) & 0x3f);
        }
        _ => {}
    }
    out
}

fn push_sextet(out: &mut String, index: u32) {
    if let Ok(position) = usize::try_from(index)
        && let Some(&byte) = ALPHABET.get(position)
    {
        out.push(char::from(byte));
    }
}

fn decode_url_safe(encoded: &str) -> Option<Vec<u8>> {
    if encoded.is_empty() || encoded.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(encoded.len().saturating_mul(3) / 4);
    let (chunks, remainder) = encoded.as_bytes().as_chunks::<4>();
    for &[a, b, c, d] in chunks {
        let bits = (u32::from(sextet(a)?) << 18)
            | (u32::from(sextet(b)?) << 12)
            | (u32::from(sextet(c)?) << 6)
            | u32::from(sextet(d)?);
        let [_, b1, b2, b3] = bits.to_be_bytes();
        out.extend_from_slice(&[b1, b2, b3]);
    }
    match remainder {
        [] => Some(out),
        [a, b] => {
            let low = sextet(*b)?;
            if low & 0x0f != 0 {
                return None;
            }
            let bits = (u32::from(sextet(*a)?) << 18) | (u32::from(low) << 12);
            let [_, b1, _, _] = bits.to_be_bytes();
            out.push(b1);
            Some(out)
        }
        [a, b, c] => {
            let low = sextet(*c)?;
            if low & 0x03 != 0 {
                return None;
            }
            let bits = (u32::from(sextet(*a)?) << 18)
                | (u32::from(sextet(*b)?) << 12)
                | (u32::from(low) << 6);
            let [_, b1, b2, _] = bits.to_be_bytes();
            out.extend_from_slice(&[b1, b2]);
            Some(out)
        }
        _ => None,
    }
}

const fn sextet(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte.saturating_sub(b'A')),
        b'a'..=b'z' => Some(byte.saturating_sub(b'a').saturating_add(26)),
        b'0'..=b'9' => Some(byte.saturating_sub(b'0').saturating_add(52)),
        b'-' => Some(62),
        b'_' => Some(63),
        _ => None,
    }
}
