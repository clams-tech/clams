#![doc = r" Shared catalogue text, revision and encoded-size validation."]

use super::{MAX_CATALOGUE_BYTES, Revision, StorageError};

pub(crate) fn invalid(value: impl Into<String>) -> StorageError {
    StorageError::InvalidInput(value.into())
}
#[doc = r" Rejects catalogue text that is empty, oversized, untrimmed, or control-bearing,"]
#[doc = r" naming `field` and the first broken rule but never repeating the value."]
pub(crate) fn text(field: &'static str, value: &str, max: usize) -> Result<(), StorageError> {
    let rule = if value.is_empty() {
        "must not be empty".to_owned()
    } else if value.len() > max {
        format!("must be at most {max} bytes")
    } else if value.trim() != value {
        "must not have leading or trailing whitespace".to_owned()
    } else if value.chars().any(char::is_control) {
        "must not contain control characters".to_owned()
    } else {
        return Ok(());
    };
    Err(invalid(format!("{field} {rule}")))
}
pub(super) fn canonical_code(value: &str) -> Result<(), StorageError> {
    text("asset code", value, 64)?;
    if !value
        .bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        return Err(invalid("asset code must be canonical uppercase ASCII"));
    }
    Ok(())
}
pub(super) fn revision(value: Revision) -> Result<(), StorageError> {
    if value.0 == 0 || value.0 > clams_ledger::MAX_DURABLE_COUNTER {
        return Err(invalid("catalogue revision out of range"));
    }
    Ok(())
}

pub(super) struct BoundedEncoding {
    pub(super) bytes: usize,
}
impl std::io::Write for BoundedEncoding {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.bytes = self.bytes.saturating_add(bytes.len());
        if self.bytes > MAX_CATALOGUE_BYTES {
            return Err(std::io::Error::other("catalogue byte bound exceeded"));
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
