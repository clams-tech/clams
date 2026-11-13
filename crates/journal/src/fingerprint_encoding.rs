#![doc = r" Stable byte encodings shared by source fingerprints."]

#[doc = r" Encodes a `usize` length using the exact eight-byte fingerprint field format."]
pub(crate) fn fingerprint_len_bytes(value: usize) -> [u8; 8] {
    let mut encoded = [0_u8; 8];
    for (slot, byte) in encoded.iter_mut().rev().zip(value.to_le_bytes()) {
        *slot = byte;
    }
    encoded
}
