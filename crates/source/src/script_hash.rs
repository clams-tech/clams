#![doc = "Canonical SHA-256 script hash."]
use bitcoin::hashes::{Hash as _, sha256};

pub(crate) fn canonical_sha256(script_bytes: &[u8]) -> [u8; 32] {
    sha256::Hash::hash(script_bytes).to_byte_array()
}
