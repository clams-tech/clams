#![doc = "Transparent deflate compression for tagged archive and statement `record BLOB` payloads."]

use std::borrow::Cow;
use std::io::{Read as _, Write as _};

use clams_source::RecordEncoding;
use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};

#[doc = "High bit on the 1-byte framing tag marking a raw-deflate compressed payload."]
const COMPRESSED_FLAG: u8 = 0x80;

#[doc = "Payloads shorter than this byte threshold are stored raw without deflate overhead."]
const MIN_COMPRESS_BYTES: usize = 64;

#[doc = "Safety ceiling when inflating one stored record blob."]
const MAX_DECOMPRESSED_BYTES: u64 = 64 * 1024 * 1024;

#[doc = "Encodes a raw provider payload with its 1-byte encoding tag, deflating when smaller."]
#[must_use]
pub(crate) fn encode_record_blob(encoding: RecordEncoding, payload: &[u8]) -> Vec<u8> {
    if payload.len() >= MIN_COMPRESS_BYTES {
        let mut compressed = Vec::with_capacity(payload.len() / 2);
        compressed.push(encoding.tag() | COMPRESSED_FLAG);
        let mut encoder = DeflateEncoder::new(compressed, Compression::fast());
        if let Ok(()) = encoder.write_all(payload)
            && let Ok(finished) = encoder.finish()
            && finished.len() < payload.len().saturating_add(1)
        {
            return finished;
        }
    }
    encoding.encode_tagged(payload)
}

#[doc = "Decodes a stored tagged `record BLOB` into its encoding and original uncompressed bytes."]
#[must_use]
pub fn decode_record_blob(bytes: &[u8]) -> Option<(RecordEncoding, Cow<'_, [u8]>)> {
    let (&tag, payload) = bytes.split_first()?;
    let encoding = RecordEncoding::from_tag(tag & !COMPRESSED_FLAG)?;
    if tag & COMPRESSED_FLAG == 0 {
        return Some((encoding, Cow::Borrowed(payload)));
    }
    let decoder = DeflateDecoder::new(payload);
    let mut limited = decoder.take(MAX_DECOMPRESSED_BYTES.saturating_add(1));
    let mut inflated = Vec::new();
    let Ok(read) = limited.read_to_end(&mut inflated) else {
        return None;
    };
    let Ok(read_u64) = u64::try_from(read) else {
        return None;
    };
    if read_u64 > MAX_DECOMPRESSED_BYTES {
        return None;
    }
    Some((encoding, Cow::Owned(inflated)))
}
